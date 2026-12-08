use windows::Win32::Foundation::HWND;
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx,
    CoTaskMemFree, CoUninitialize,
};
use windows::Win32::UI::Shell::{
    FOS_FORCEFILESYSTEM, FOS_PICKFOLDERS, FileOpenDialog, IFileOpenDialog, SIGDN_FILESYSPATH,
};
use windows::core::{HRESULT, PWSTR, Result};

struct Apartment;

impl Drop for Apartment {
    fn drop(&mut self) {
        // This guard is created after COM initialization succeeds on the dialog thread.
        unsafe { CoUninitialize() };
    }
}

struct ShellPath(PWSTR);

impl Drop for ShellPath {
    fn drop(&mut self) {
        // GetDisplayName allocated this string using the COM task allocator.
        unsafe { CoTaskMemFree(Some(self.0.as_ptr().cast())) };
    }
}

pub fn choose_path(owner: isize, folder: bool) -> Result<Option<String>> {
    // All dialog interfaces stay on this freshly initialized apartment until they are released.
    unsafe {
        CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()?;
        let _apartment = Apartment;
        let dialog: IFileOpenDialog =
            CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER)?;
        let mut options = dialog.GetOptions()? | FOS_FORCEFILESYSTEM;
        if folder {
            options |= FOS_PICKFOLDERS;
        }
        dialog.SetOptions(options)?;
        let owner = (owner != 0).then_some(HWND(owner as *mut _));
        if let Err(error) = dialog.Show(owner) {
            if error.code() == HRESULT::from_components(1, 7, 1223) {
                return Ok(None);
            }
            return Err(error);
        }
        let item = dialog.GetResult()?;
        let path = ShellPath(item.GetDisplayName(SIGDN_FILESYSPATH)?);
        Ok(Some(String::from_utf16_lossy(path.0.as_wide())))
    }
}
