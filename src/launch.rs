use crate::i18n::tr;
use crate::store::{Item, Kind, Launch, Result};
use std::path::Path;
use std::process::{Command, Stdio};
use url::Url;

const SHELL_EXTENSIONS: &[&str] = &[
    "exe",
    "com",
    "scr",
    "pif",
    "bat",
    "cmd",
    "msi",
    "msp",
    "msc",
    "cpl",
    "ps1",
    "psm1",
    "ps1xml",
    "vbs",
    "vbe",
    "js",
    "jse",
    "wsf",
    "wsh",
    "hta",
    "lnk",
    "url",
    "reg",
    "inf",
    "scf",
    "jar",
    "application",
    "appref-ms",
    "gadget",
    "xbap",
    "cer",
    "settingcontent-ms",
    "library-ms",
    "search-ms",
    "appx",
    "msix",
    "diagcab",
    "desktop",
    "sh",
];

const INTERPRETERS: &[&str] = &[
    "cmd",
    "powershell",
    "pwsh",
    "wscript",
    "cscript",
    "mshta",
    "rundll32",
    "regsvr32",
    "msiexec",
    "bash",
    "sh",
    "wsl",
    "python",
    "pythonw",
    "node",
    "java",
    "javaw",
    "msbuild",
    "installutil",
    "regasm",
    "forfiles",
    "schtasks",
    "at",
    "explorer",
];

pub fn validate_target(kind: Kind, target: &str) -> Result<()> {
    if target.is_empty() || target.trim() != target || target.chars().any(char::is_control) {
        return Err(
            tr!("Enter a target without surrounding whitespace or control characters.").into(),
        );
    }
    if kind == Kind::Link {
        let (scheme, rest) = target
            .split_once("://")
            .ok_or_else(|| tr!("Enter a full HTTP or HTTPS link."))?;
        let authority = rest.split(['/', '?', '#']).next().unwrap_or_default();
        let valid_scheme =
            scheme.eq_ignore_ascii_case("http") || scheme.eq_ignore_ascii_case("https");
        if !valid_scheme
            || authority.is_empty()
            || !authority.is_ascii()
            || authority.contains(['@', '%'])
            || target.contains('\\')
            || target.chars().any(char::is_whitespace)
            || !Url::parse(target).is_ok_and(|url| url.has_host())
        {
            return Err(tr!("Enter a full HTTP or HTTPS link with an unambiguous host.").into());
        }
        return Ok(());
    }
    let path = Path::new(target);
    if !path.is_absolute()
        || (cfg!(windows) && target.starts_with(r"\\?\"))
        || (cfg!(windows) && target.starts_with(r"\\.\"))
    {
        return Err(tr!("Enter a full filesystem path.").into());
    }
    if cfg!(windows) {
        let rest = if target.as_bytes().get(1) == Some(&b':') {
            &target[2..]
        } else {
            target
        };
        if rest.contains(':') {
            return Err(tr!("Alternate data streams are unavailable.").into());
        }
    }
    let extension = Path::new(target.trim_end_matches(['.', ' ']))
        .extension()
        .and_then(|value| value.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase();
    if kind == Kind::Program && cfg!(windows) && extension != "exe" {
        return Err(tr!("Select a Windows .exe program.").into());
    }
    if matches!(kind, Kind::File | Kind::Folder) && SHELL_EXTENSIONS.contains(&extension.as_str()) {
        return Err(tr!("This target can run code through its default handler.").into());
    }
    Ok(())
}

fn check_path(target: &str, folder: bool) -> Result<()> {
    let path = Path::new(target);
    for ancestor in path.ancestors() {
        let metadata = ancestor.symlink_metadata()?;
        #[cfg(windows)]
        let redirected = {
            use std::os::windows::fs::MetadataExt;
            metadata.file_attributes() & 0x400 != 0
        };
        #[cfg(not(windows))]
        let redirected = metadata.is_symlink();
        if redirected {
            return Err(tr!("The path crosses a filesystem link or reparse point.").into());
        }
    }
    let metadata = path.metadata()?;
    if (folder && !metadata.is_dir()) || (!folder && !metadata.is_file()) {
        return Err(tr!("The saved target is a different resource type.").into());
    }
    Ok(())
}

fn is_app_bundle(path: &str) -> bool {
    cfg!(target_os = "macos")
        && Path::new(path)
            .extension()
            .and_then(|ext| ext.to_str())
            .is_some_and(|ext| ext.eq_ignore_ascii_case("app"))
}

#[cfg(target_os = "linux")]
fn is_desktop_entry(target: &str) -> bool {
    Path::new(target)
        .extension()
        .is_some_and(|ext| ext == "desktop")
}

pub fn preflight<'a>(item: &Item, preference: Option<&'a Launch>) -> Result<Option<&'a str>> {
    validate_target(item.kind, &item.target)?;
    #[cfg(target_os = "linux")]
    let desktop_entry = item.kind == Kind::Program && is_desktop_entry(&item.target);
    #[cfg(not(target_os = "linux"))]
    let desktop_entry = false;
    if item.kind != Kind::Link && !desktop_entry {
        check_path(
            &item.target,
            item.kind == Kind::Folder
                || (item.kind == Kind::Program && is_app_bundle(&item.target)),
        )?;
    }
    #[cfg(target_os = "linux")]
    if desktop_entry {
        crate::platform::validate_desktop_entry(Path::new(&item.target))?;
    }
    let executable = match (item.kind, preference) {
        (Kind::Link, Some(config)) if config.open_with.is_none() => config.browser.as_deref(),
        (Kind::File | Kind::Folder, Some(config)) if config.browser.is_none() => {
            config.open_with.as_deref()
        }
        (_, None)
        | (
            Kind::Program,
            Some(Launch {
                open_with: None,
                browser: None,
            }),
        ) => None,
        _ => return Err(tr!("The saved launch preference does not match this resource.").into()),
    };
    if let Some(program) = executable {
        validate_handler(program)?;
        check_path(program, is_app_bundle(program))?;
    }
    Ok(executable)
}

pub fn launch(item: &Item, preference: Option<&Launch>) -> Result<()> {
    let executable = preflight(item, preference)?;
    #[cfg(target_os = "linux")]
    if item.kind == Kind::Program && is_desktop_entry(&item.target) {
        let status = Command::new("/usr/bin/gio")
            .arg("launch")
            .arg(&item.target)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()?;
        if !status.success() {
            return Err(std::io::Error::other(format!("Desktop launch failed: {status}")).into());
        }
        return Ok(());
    }
    if let Some(program) = executable {
        if is_app_bundle(program) {
            let result = Command::new("/usr/bin/open")
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .arg("-a")
                .arg(program)
                .arg(&item.target)
                .status()?;
            if !result.success() {
                return Err(
                    "macOS did not accept the request to open with the saved application.".into(),
                );
            }
        } else {
            start(Command::new(program).arg(&item.target))?;
        }
    } else if item.kind == Kind::Program && !is_app_bundle(&item.target) {
        start(&mut Command::new(&item.target))?;
    } else {
        open::that_detached(&item.target)?;
    }
    Ok(())
}

pub fn validate_handler(program: &str) -> Result<()> {
    validate_target(Kind::Program, program)?;
    #[cfg(target_os = "linux")]
    if is_desktop_entry(program) {
        return Err(tr!("The saved launch preference does not match this resource.").into());
    }
    let name = Path::new(program)
        .file_stem()
        .and_then(|value| value.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase();
    if INTERPRETERS.contains(&name.as_str()) {
        return Err(tr!("The saved handler is an interpreter.").into());
    }
    Ok(())
}

/// Starts a program independently of Start-app: its output does not reach this app's
/// terminal, and it keeps running when that terminal closes or is interrupted.
fn start(command: &mut Command) -> Result<()> {
    command
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        // A new process group, so Ctrl+C in the launching terminal does not reach it.
        command.process_group(0);
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NEW_PROCESS_GROUP: u32 = 0x0000_0200;
        command.creation_flags(CREATE_NEW_PROCESS_GROUP);
    }
    #[cfg(unix)]
    {
        let (send, receive) = std::sync::mpsc::channel::<std::process::Child>();
        // Set up cleanup before launching so thread creation failure returns an error.
        std::thread::Builder::new()
            .name("child-reaper".into())
            .spawn(move || {
                if let Ok(mut child) = receive.recv() {
                    let _ = child.wait();
                }
            })?;
        if let Err(mut error) = send.send(command.spawn()?) {
            // Keep ownership of the child if the receiver has gone away.
            error.0.wait()?;
        }
    }
    #[cfg(not(unix))]
    command.spawn()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(target_os = "linux")]
    #[test]
    fn started_programs_do_not_write_to_this_terminal() {
        let dir = tempfile::tempdir().unwrap();
        let report = dir.path().join("fd");
        // The child reports where its output goes and which process group it leads.
        let script = format!(
            "out=$(readlink /proc/$$/fd/1); err=$(readlink /proc/$$/fd/2); \
             leader=$(($$ == $(ps -o pgid= -p $$))); \
             printf '%s\\n%s\\n%s\\n' \"$out\" \"$err\" \"$leader\" > {0}",
            report.display()
        );
        start(Command::new("/bin/sh").args(["-c", &script])).unwrap();
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        let text = loop {
            let text = std::fs::read_to_string(&report).unwrap_or_default();
            if text.lines().count() == 3 || std::time::Instant::now() > deadline {
                break text;
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        };
        assert_eq!(
            text.lines().collect::<Vec<_>>(),
            ["/dev/null", "/dev/null", "1"]
        );
    }

    #[test]
    fn enforces_explicit_urls_and_paths() {
        for target in [
            "file:///tmp/test",
            "https:///example.com",
            "https://user@example.com",
            "https://%65xample.com",
            "https://example.com\\launch",
            "https://example.com/a b",
        ] {
            assert!(validate_target(Kind::Link, target).is_err(), "{target}");
        }
        assert!(validate_target(Kind::Link, "https://example.com/a?b=c").is_ok());
        assert!(validate_target(Kind::Program, "notepad").is_err());
        let path = std::env::temp_dir().join("tool.CmD. ");
        assert!(validate_target(Kind::File, path.to_str().unwrap()).is_err());
    }
}
