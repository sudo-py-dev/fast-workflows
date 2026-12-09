//! Desktop shortcuts that open a workspace without showing the main window.
//!
//! A shortcut starts this program with `--launch <workspace id>`. That mode reads the saved
//! workspaces, sends the open requests, and exits. It does not take the store lock, so it
//! works while the app is open, and it does not record the launch time.

use crate::launch;
use crate::store::{Result, Store};
#[cfg(any(test, target_os = "linux", windows))]
use std::io::{self, Write};
use std::path::{Path, PathBuf};

/// The icon name the Linux package installs in the `hicolor` theme. Shortcuts use it so the
/// desktop shows the app icon instead of a generic file icon.
#[cfg_attr(not(any(test, target_os = "linux")), allow(dead_code))]
const APP_ICON: &str = "fast-workflows";

/// The icon file inside the macOS app bundle, next to the `MacOS` folder of the program.
#[cfg_attr(not(any(test, target_os = "macos")), allow(dead_code))]
const MAC_ICON_FILE: &str = "fast-workflows.icns";

/// The command-line flag the shortcuts pass.
pub const LAUNCH_FLAG: &str = "--launch";

/// Runs the headless launch when the program was started by a shortcut. Returns the exit
/// code, or `None` for a normal start.
pub fn run_from_args(args: &[String]) -> Option<i32> {
    let position = args.iter().position(|arg| arg == LAUNCH_FLAG)?;
    let Some(id) = args.get(position + 1) else {
        eprintln!("{LAUNCH_FLAG} needs a workspace id.");
        return Some(2);
    };
    let result = crate::store_paths()
        .and_then(|(path, _)| Store::load(&path))
        .and_then(|store| open_workspace(&store, id));
    Some(match result {
        Ok(0) => 0,
        Ok(failed) => {
            eprintln!("{failed} item(s) could not be opened.");
            1
        }
        Err(error) => {
            eprintln!("{error}");
            2
        }
    })
}

/// Sends the open request for every item in the workspace and returns how many failed.
fn open_workspace(store: &Store, id: &str) -> Result<usize> {
    let workspace = store
        .workspaces
        .iter()
        .find(|workspace| workspace.id == id)
        .ok_or_else(|| format!("No workspace has the id {id}."))?;
    let mut failed = 0;
    for member in &workspace.items {
        let Some(item) = store.items.get(&member.item_id) else {
            failed += 1;
            continue;
        };
        if let Err(error) = launch::launch(item, member.launch.as_ref()) {
            eprintln!("{}: {error}", item.name);
            failed += 1;
        }
    }
    Ok(failed)
}

/// Creates a desktop shortcut without replacing an existing desktop item.
pub fn create(id: &str, name: &str) -> Result<PathBuf> {
    if id.is_empty()
        || !id
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
    {
        return Err(
            crate::i18n::tr!("This workspace ID cannot be used in a desktop shortcut.").into(),
        );
    }
    let exe = std::env::current_exe()?;
    let title = file_stem(name);
    create_for_platform(&exe, id, name, &title)
}

#[cfg(any(test, target_os = "linux", windows))]
fn save_shortcut(
    directory: &Path,
    title: &str,
    extension: &str,
    bytes: &[u8],
    executable: bool,
) -> io::Result<PathBuf> {
    let mut file = tempfile::Builder::new()
        .prefix(&format!("{title} - "))
        .suffix(extension)
        .tempfile_in(directory)?;
    file.write_all(bytes)?;
    #[cfg(unix)]
    if executable {
        use std::os::unix::fs::PermissionsExt;
        file.as_file()
            .set_permissions(std::fs::Permissions::from_mode(0o700))?;
    }
    #[cfg(not(unix))]
    let _ = executable;
    file.as_file().sync_all()?;
    let (_, path) = file.keep()?;
    Ok(path)
}

/// A file name for the shortcut: letters, digits, spaces, dots, dashes, and underscores.
#[cfg_attr(not(any(test, unix, windows)), allow(dead_code))]
fn file_stem(name: &str) -> String {
    let cleaned: String = name
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || matches!(c, ' ' | '-' | '_' | '.') {
                c
            } else {
                '_'
            }
        })
        .collect();
    let trimmed = cleaned.trim().trim_matches('.');
    if trimmed.is_empty() {
        "Workspace".to_owned()
    } else {
        let mut name: String = trimmed.chars().take(60).collect();
        name.truncate(name.floor_char_boundary(220));
        name
    }
}

#[cfg(target_os = "linux")]
fn create_for_platform(exe: &Path, id: &str, name: &str, title: &str) -> Result<PathBuf> {
    let directory = linux_desktop_dir()?;
    let path = save_shortcut(
        &directory,
        title,
        ".desktop",
        desktop_entry(exe, id, name).as_bytes(),
        true,
    )?;
    // GNOME shows an untrusted launcher as a plain file until it is allowed to launch.
    let _ = std::process::Command::new("gio")
        .args(["set"])
        .arg(&path)
        .arg("metadata::trusted")
        .arg("true")
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status();
    Ok(path)
}

#[cfg(target_os = "linux")]
fn linux_desktop_dir() -> Result<PathBuf> {
    let from_xdg = std::process::Command::new("xdg-user-dir")
        .arg("DESKTOP")
        .stdin(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .output()
        .ok()
        .filter(|output| output.status.success())
        .map(|output| PathBuf::from(String::from_utf8_lossy(&output.stdout).trim()))
        .filter(|path| path.is_absolute() && path.is_dir());
    if let Some(path) = from_xdg {
        return Ok(path);
    }
    let home = std::env::var_os("HOME").ok_or("The home directory is unavailable.")?;
    let path = PathBuf::from(home).join("Desktop");
    if path.is_dir() {
        Ok(path)
    } else {
        Err("The Desktop folder was not found.".into())
    }
}

/// The text of a freedesktop launcher for the workspace.
#[cfg_attr(not(any(test, target_os = "linux")), allow(dead_code))]
fn desktop_entry(exe: &Path, id: &str, name: &str) -> String {
    let single_line: String = name.chars().filter(|c| !c.is_control()).collect();
    format!(
        "[Desktop Entry]\nType=Application\nName={single_line}\nComment=Open this Fast Workflows workspace\nIcon={APP_ICON}\nExec={} {LAUNCH_FLAG} {id}\nTerminal=false\nCategories=Utility;\n",
        exec_quote(&exe.to_string_lossy()),
    )
}

/// Quotes one argument of an `Exec` line as the desktop entry specification requires.
#[cfg_attr(not(any(test, target_os = "linux")), allow(dead_code))]
fn exec_quote(argument: &str) -> String {
    let mut quoted = String::from("\"");
    for c in argument.chars() {
        match c {
            '"' | '`' | '$' | '\\' => {
                quoted.push('\\');
                quoted.push(c);
            }
            '%' => quoted.push_str("%%"),
            _ => quoted.push(c),
        }
    }
    quoted.push('"');
    quoted
}

#[cfg(target_os = "macos")]
fn create_for_platform(exe: &Path, id: &str, name: &str, title: &str) -> Result<PathBuf> {
    use std::os::unix::fs::PermissionsExt;
    let home = std::env::var_os("HOME").ok_or("The home directory is unavailable.")?;
    let bundle = tempfile::Builder::new()
        .prefix(&format!("{title} - "))
        .suffix(".app")
        .tempdir_in(PathBuf::from(home).join("Desktop"))?;
    let path = bundle.path();
    let macos = path.join("Contents/MacOS");
    std::fs::create_dir_all(&macos)?;
    std::fs::write(path.join("Contents/Info.plist"), info_plist(name, id))?;
    let script = macos.join("launch");
    std::fs::write(&script, launcher_script(exe, id))?;
    std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755))?;
    // Reuse the icon of the installed app: `<app>/Contents/MacOS/<exe>` -> `<app>/Contents/Resources`.
    if let Some(icon) = exe
        .parent()
        .and_then(Path::parent)
        .map(|contents| contents.join("Resources").join(MAC_ICON_FILE))
        .filter(|icon| icon.is_file())
    {
        let resources = path.join("Contents/Resources");
        std::fs::create_dir_all(&resources)?;
        std::fs::copy(icon, resources.join(MAC_ICON_FILE))?;
    }
    Ok(bundle.keep())
}

/// The property list of the small app bundle that macOS shortcuts use.
#[cfg_attr(not(any(test, target_os = "macos")), allow(dead_code))]
fn info_plist(name: &str, id: &str) -> String {
    let escaped = name
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;");
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n<plist version=\"1.0\">\n<dict>\n<key>CFBundleName</key><string>{escaped}</string>\n<key>CFBundleExecutable</key><string>launch</string>\n<key>CFBundleIdentifier</key><string>io.github.sudo-py-dev.fast-workflows.{id}</string>\n<key>CFBundlePackageType</key><string>APPL</string>\n<key>CFBundleIconFile</key><string>{MAC_ICON_FILE}</string>\n<key>LSUIElement</key><true/>\n</dict>\n</plist>\n"
    )
}

#[cfg_attr(not(any(test, target_os = "macos")), allow(dead_code))]
fn launcher_script(exe: &Path, id: &str) -> String {
    let quoted = exe.to_string_lossy().replace('\'', "'\\''");
    format!("#!/bin/sh\nexec '{quoted}' {LAUNCH_FLAG} {id}\n")
}

#[cfg(windows)]
fn create_for_platform(exe: &Path, id: &str, _name: &str, title: &str) -> Result<PathBuf> {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    // The values travel in the environment, so no name or path is parsed as script text.
    let staging = tempfile::tempdir()?;
    let shortcut = staging.path().join("workspace.lnk");
    let script = "$ErrorActionPreference='Stop'; $d=[Environment]::GetFolderPath('Desktop'); \
        if (-not $d) { throw 'The Desktop folder was not found.' }; \
        $s=(New-Object -ComObject WScript.Shell).CreateShortcut($env:FW_SHORTCUT); \
        $s.TargetPath=$env:FW_EXE; $s.Arguments='--launch '+$env:FW_ID; \
        $s.IconLocation=$env:FW_EXE+',0'; $s.Description='Open this Fast Workflows workspace'; \
        $s.Save(); [Console]::OutputEncoding=[Text.Encoding]::UTF8; [Console]::Out.Write($d)";
    let output = std::process::Command::new("powershell.exe")
        .args(["-NoProfile", "-NonInteractive", "-Command", script])
        .env("FW_EXE", exe)
        .env("FW_ID", id)
        .env("FW_SHORTCUT", &shortcut)
        .creation_flags(CREATE_NO_WINDOW)
        .output()?;
    if !output.status.success() {
        return Err(String::from_utf8_lossy(&output.stderr)
            .trim()
            .to_owned()
            .into());
    }
    let desktop = PathBuf::from(String::from_utf8(output.stdout)?);
    Ok(save_shortcut(
        &desktop,
        title,
        ".lnk",
        &std::fs::read(shortcut)?,
        false,
    )?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn desktop_shortcuts_with_the_same_title_keep_both_targets() {
        let directory = tempfile::tempdir().unwrap();
        let first = save_shortcut(directory.path(), "Work", ".desktop", b"first", false).unwrap();
        let second = save_shortcut(directory.path(), "Work", ".desktop", b"second", false).unwrap();
        assert_ne!(first, second);
        assert_eq!(std::fs::read(first).unwrap(), b"first");
        assert_eq!(std::fs::read(second).unwrap(), b"second");
    }

    fn store_with(items: &str) -> Store {
        let json = format!(
            r#"{{"schemaVersion":4,"items":{{"a":{{"id":"a","type":"link","name":"Site","target":"https://example.com","description":null}}}},"workspaces":[{{"id":"w1","name":"Work","items":[{items}]}}]}}"#
        );
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("store.json");
        std::fs::write(&path, json).unwrap();
        Store::load(&path).unwrap()
    }

    #[test]
    fn file_stem_keeps_names_safe() {
        assert_eq!(file_stem("Client review"), "Client review");
        assert_eq!(file_stem("a/b\\c:d"), "a_b_c_d");
        assert_eq!(file_stem("  .. "), "Workspace");
        assert_eq!(file_stem("עבודה"), "עבודה");
        assert_eq!(file_stem(&"x".repeat(100)).chars().count(), 60);
    }

    #[test]
    fn desktop_entry_quotes_the_program_path() {
        let entry = desktop_entry(Path::new("/opt/my apps/fw\"$x"), "w1", "Work\nHacked=1");
        assert!(entry.contains("Name=WorkHacked=1\n"));
        assert!(entry.contains("Exec=\"/opt/my apps/fw\\\"\\$x\" --launch w1\n"));
        assert_eq!(entry.matches('\n').count(), 8);
        assert!(entry.contains("Terminal=false"));
        assert!(entry.contains("Icon=fast-workflows\n"));
    }

    #[test]
    fn launcher_script_and_plist_escape_their_inputs() {
        let script = launcher_script(Path::new("/Apps/it's/fw"), "w1");
        assert_eq!(script, "#!/bin/sh\nexec '/Apps/it'\\''s/fw' --launch w1\n");
        let plist = info_plist("A & <B>", "w1");
        assert!(plist.contains("<string>A &amp; &lt;B&gt;</string>"));
        assert!(plist.contains("fast-workflows.w1"));
        assert!(plist.contains("<key>CFBundleIconFile</key><string>fast-workflows.icns</string>"));
    }

    #[test]
    fn missing_arguments_and_unknown_workspaces_are_errors() {
        assert_eq!(run_from_args(&["fast-workflows".into()]), None);
        assert_eq!(
            run_from_args(&["fast-workflows".into(), LAUNCH_FLAG.into()]),
            Some(2)
        );
        let store = store_with("");
        assert!(open_workspace(&store, "nope").is_err());
        assert_eq!(open_workspace(&store, "w1").unwrap(), 0);
    }

    #[test]
    fn items_that_cannot_open_are_counted() {
        let directory = tempfile::tempdir().unwrap();
        let missing = directory.path().join("missing.txt");
        let json = serde_json::json!({
            "schemaVersion": 4,
            "items": {"f": {"id": "f", "type": "file", "name": "Gone", "target": missing, "description": null}},
            "workspaces": [{"id": "w1", "name": "Work", "items": [{"itemId": "f"}]}],
        });
        let path = directory.path().join("store.json");
        std::fs::write(&path, json.to_string()).unwrap();
        let store = Store::load(&path).unwrap();
        assert_eq!(open_workspace(&store, "w1").unwrap(), 1);
    }
}
