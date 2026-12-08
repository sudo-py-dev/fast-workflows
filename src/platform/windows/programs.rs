use std::collections::HashSet;
use std::io;
use std::path::Path;
use std::ptr;
use windows_sys::Win32::Foundation::{CloseHandle, HANDLE, HWND, LPARAM};
use windows_sys::Win32::System::Threading::{
    OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GW_OWNER, GetWindow, GetWindowTextLengthW, GetWindowThreadProcessId,
    IsWindowVisible,
};
use windows_sys::core::BOOL;

#[derive(Default)]
struct Scan {
    processes: HashSet<u32>,
    paths: HashSet<String>,
    programs: Vec<(String, String)>,
}

struct Process(HANDLE);

impl Drop for Process {
    fn drop(&mut self) {
        // The handle came from OpenProcess and is exclusively owned by this guard.
        unsafe { CloseHandle(self.0) };
    }
}

const SHELL_PROGRAMS: &[&str] = &[
    "explorer",
    "applicationframehost",
    "textinputhost",
    "searchhost",
    "shellexperiencehost",
    "startmenuexperiencehost",
    "lockapp",
    "systemsettings",
    "startapp.app",
    "dwm",
    "csrss",
    "runtimebroker",
];

pub(crate) fn image_path(pid: u32) -> Option<String> {
    // Only request the right to read a process image path.
    let handle = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
    if handle.is_null() {
        return None;
    }
    let process = Process(handle);
    let mut buffer = vec![0u16; 32_768];
    let mut length = buffer.len() as u32;
    // Both output pointers refer to initialized writable storage for this call.
    let found =
        unsafe { QueryFullProcessImageNameW(process.0, 0, buffer.as_mut_ptr(), &mut length) };
    if found == 0 {
        return None;
    }
    String::from_utf16(buffer.get(..length as usize)?).ok()
}

unsafe extern "system" fn collect_window(window: HWND, context: LPARAM) -> BOOL {
    // EnumWindows calls synchronously on the enumerating thread and passes the exclusive Scan pointer back.
    let scan = unsafe { &mut *(context as *mut Scan) };
    let mut pid = 0;
    // HWND is supplied by EnumWindows. A window may disappear during enumeration.
    unsafe {
        if IsWindowVisible(window) == 0
            || !GetWindow(window, GW_OWNER).is_null()
            || GetWindowTextLengthW(window) <= 0
            || GetWindowThreadProcessId(window, &mut pid) == 0
        {
            return 1;
        }
    }
    if pid == 0 || pid == std::process::id() || !scan.processes.insert(pid) {
        return 1;
    }
    let Some(target) = image_path(pid) else {
        return 1;
    };
    let Some(name) = Path::new(&target)
        .file_stem()
        .and_then(|part| part.to_str())
    else {
        return 1;
    };
    if !SHELL_PROGRAMS.contains(&name.to_ascii_lowercase().as_str())
        && scan.paths.insert(target.to_lowercase())
    {
        scan.programs.push((name.to_owned(), target));
    }
    1
}

pub fn visible_programs() -> io::Result<Vec<(String, String)>> {
    let mut scan = Scan::default();
    // The pointer remains valid until EnumWindows returns. The callback does not retain it.
    let completed =
        unsafe { EnumWindows(Some(collect_window), ptr::from_mut(&mut scan) as LPARAM) };
    if completed == 0 {
        return Err(io::Error::last_os_error());
    }
    scan.programs
        .sort_by_cached_key(|(name, target)| (name.to_lowercase(), target.to_lowercase()));
    Ok(scan.programs)
}

pub fn explorer_folders() -> windows::core::Result<Vec<(String, String)>> {
    use windows::Win32::System::Com::{
        CLSCTX_LOCAL_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx,
        CoUninitialize,
    };
    use windows::Win32::System::Variant::VARIANT;
    use windows::Win32::UI::Shell::{IShellWindows, IWebBrowser2, ShellWindows};
    use windows::core::Interface;

    struct Apartment;
    impl Drop for Apartment {
        fn drop(&mut self) {
            // This guard exists only after successful initialization on this thread.
            unsafe { CoUninitialize() };
        }
    }

    // Capture runs on a fresh worker. The apartment outlives each interface retrieved here.
    unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()? };
    let _apartment = Apartment;
    let windows: IShellWindows =
        unsafe { CoCreateInstance(&ShellWindows, None, CLSCTX_LOCAL_SERVER)? };
    let count = unsafe { windows.Count()? };
    let mut folders = Vec::new();
    let mut paths = HashSet::new();
    for index in 0..count {
        // An individual window can disappear or stop exposing an interface during enumeration.
        let folder = (|| {
            let entry = unsafe { windows.Item(&VARIANT::from(index)).ok()? };
            let browser = entry.cast::<IWebBrowser2>().ok()?;
            let executable = unsafe { browser.FullName().ok()? }.display().to_string();
            if !Path::new(&executable)
                .file_name()?
                .to_str()?
                .eq_ignore_ascii_case("explorer.exe")
            {
                return None;
            }
            let location = unsafe { browser.LocationURL().ok()? }.display().to_string();
            let path = url::Url::parse(&location).ok()?.to_file_path().ok()?;
            let target = path.to_str()?.to_owned();
            let name = path
                .file_name()
                .and_then(|leaf| leaf.to_str())
                .unwrap_or(&target)
                .to_owned();
            Some((name, target))
        })();
        if let Some((name, target)) = folder
            && paths.insert(target.to_lowercase())
        {
            folders.push((name, target));
        }
    }
    folders.sort_by_cached_key(|(name, target)| (name.to_lowercase(), target.to_lowercase()));
    Ok(folders)
}

/// Programs on the Start menu, from its shortcuts. Uninstallers are left out.
pub fn installed() -> Vec<super::super::Found> {
    use std::path::PathBuf;
    use windows::Win32::System::Com::{
        CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx,
        CoUninitialize, IPersistFile, STGM_READ,
    };
    use windows::Win32::UI::Shell::{IShellLinkW, ShellLink};
    use windows::core::{HSTRING, Interface};

    struct Apartment(bool);
    impl Drop for Apartment {
        fn drop(&mut self) {
            if self.0 {
                // Balanced with the successful CoInitializeEx on this thread.
                unsafe { CoUninitialize() };
            }
        }
    }

    fn shortcuts(folder: PathBuf, depth: u8, found: &mut Vec<PathBuf>) {
        let Ok(listing) = std::fs::read_dir(folder) else {
            return;
        };
        for entry in listing.flatten() {
            let path = entry.path();
            if path.is_dir() && depth > 0 {
                shortcuts(path, depth - 1, found);
            } else if path
                .extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case("lnk"))
            {
                found.push(path);
            }
        }
    }

    let _apartment = Apartment(unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) }.is_ok());
    let mut links = Vec::new();
    for root in ["ProgramData", "APPDATA"] {
        if let Some(base) = std::env::var_os(root) {
            shortcuts(
                PathBuf::from(base).join(r"Microsoft\Windows\Start Menu\Programs"),
                3,
                &mut links,
            );
        }
    }
    links
        .into_iter()
        .filter_map(|link| {
            let name = link.file_stem()?.to_str()?.to_owned();
            if name.to_lowercase().contains("uninstall") {
                return None;
            }
            // The shell link object only reads the shortcut file.
            let target = unsafe {
                let shell: IShellLinkW =
                    CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).ok()?;
                shell
                    .cast::<IPersistFile>()
                    .ok()?
                    .Load(&HSTRING::from(link.as_os_str()), STGM_READ)
                    .ok()?;
                let mut buffer = [0u16; 1024];
                shell.GetPath(&mut buffer, std::ptr::null_mut(), 0).ok()?;
                let length = buffer.iter().position(|&c| c == 0)?;
                String::from_utf16(&buffer[..length]).ok()?
            };
            let is_program = std::path::Path::new(&target)
                .extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case("exe"));
            let exists = std::path::Path::new(&target).is_file();
            (is_program && exists).then_some(super::super::Found {
                kind: crate::store::Kind::Program,
                name,
                target,
            })
        })
        .collect()
}
