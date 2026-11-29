//! Matches the session's running processes to installed desktop applications.
//!
//! Wayland does not let clients list other windows, so on Linux the capture flow pairs
//! `/proc/<pid>/exe` with the `Exec` command of visible `.desktop` entries.

use std::collections::HashSet;
use std::fs;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};

#[derive(Debug)]
pub struct Entry {
    pub name: String,
    /// Canonical path of the entry's program.
    pub executable: String,
    /// The installed entry used to launch with its desktop settings.
    pub desktop_file: PathBuf,
    /// Set when the program is a launcher script outside `PATH`, such as
    /// `/opt/google/chrome/google-chrome`, whose real binary lives beside it.
    folder: Option<PathBuf>,
    /// The `Icon` key: a theme icon name or an absolute path.
    pub icon: Option<String>,
}

impl Entry {
    /// True when `program` is this application, or its binary beside a launcher.
    fn runs(&self, program: &Path, exact: bool) -> bool {
        if exact {
            Path::new(&self.executable) == program
        } else {
            self.folder.is_some() && self.folder.as_deref() == program.parent()
        }
    }
}

/// The installed application that runs `program`, preferring an exact match.
pub fn find<'a>(entries: &'a [Entry], program: &Path) -> Option<&'a Entry> {
    entries
        .iter()
        .find(|entry| entry.runs(program, true))
        .or_else(|| entries.iter().find(|entry| entry.runs(program, false)))
}

/// Resolves an `Icon` value to a PNG or SVG file in the hicolor theme or pixmaps.
///
/// Only files inside the XDG data directories are returned, so a desktop file cannot
/// point the app at an arbitrary path.
pub fn icon_file(icon: &str) -> Option<PathBuf> {
    let roots: Vec<PathBuf> = data_dirs()
        .into_iter()
        .filter_map(|dir| fs::canonicalize(dir).ok())
        .collect();
    let allowed = |path: &Path| {
        fs::canonicalize(path).ok().filter(|real| {
            real.is_file()
                && roots.iter().any(|root| real.starts_with(root))
                && matches!(
                    real.extension().and_then(|ext| ext.to_str()),
                    Some("png" | "svg")
                )
        })
    };
    if icon.starts_with('/') {
        return allowed(Path::new(icon));
    }
    if icon.contains(['/', '\\']) || icon.starts_with('.') {
        return None;
    }
    const SIZES: &[&str] = &[
        "256x256", "128x128", "scalable", "96x96", "64x64", "48x48", "32x32",
    ];
    for root in &roots {
        for size in SIZES {
            for ext in ["png", "svg"] {
                let candidate = root.join(format!("icons/hicolor/{size}/apps/{icon}.{ext}"));
                if let Some(found) = allowed(&candidate) {
                    return Some(found);
                }
            }
        }
        for ext in ["png", "svg"] {
            if let Some(found) = allowed(&root.join(format!("pixmaps/{icon}.{ext}"))) {
                return Some(found);
            }
        }
    }
    // Some apps ship their icon only in a desktop theme such as Adwaita or Pop.
    for root in &roots {
        let Ok(themes) = fs::read_dir(root.join("icons")) else {
            continue;
        };
        for theme in themes.flatten().map(|theme| theme.path()) {
            for size in SIZES {
                for ext in ["png", "svg"] {
                    let candidate = theme.join(format!("{size}/apps/{icon}.{ext}"));
                    if let Some(found) = allowed(&candidate) {
                        return Some(found);
                    }
                }
            }
        }
    }
    None
}

fn data_dirs() -> Vec<PathBuf> {
    let absolute = |value: std::ffi::OsString| {
        let path = PathBuf::from(value);
        path.is_absolute().then_some(path)
    };
    let home = std::env::var_os("XDG_DATA_HOME")
        .and_then(absolute)
        .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".local/share")));
    let system = std::env::var("XDG_DATA_DIRS")
        .ok()
        .filter(|dirs| !dirs.is_empty())
        .unwrap_or_else(|| "/usr/local/share:/usr/share".into());
    home.into_iter()
        .chain(system.split(':').filter_map(|dir| absolute(dir.into())))
        .collect()
}

fn path_dirs() -> Vec<PathBuf> {
    std::env::var_os("PATH")
        .map(|path| std::env::split_paths(&path).collect())
        .unwrap_or_default()
}

fn desktop_files(dir: &Path, depth: u8, files: &mut Vec<(String, PathBuf)>, prefix: &str) {
    let Ok(listing) = fs::read_dir(dir) else {
        return;
    };
    for entry in listing.flatten() {
        let path = entry.path();
        let Some(leaf) = path.file_name().and_then(|leaf| leaf.to_str()) else {
            continue;
        };
        let id = format!("{prefix}{leaf}");
        if path.is_dir() && depth > 0 {
            desktop_files(&path, depth - 1, files, &format!("{id}-"));
        } else if leaf.ends_with(".desktop") && path.is_file() {
            files.push((id, path));
        }
    }
}

/// Lists the launchable applications installed for this user, earlier data directories first.
pub fn entries() -> Vec<Entry> {
    let paths = path_dirs();
    let mut ids = HashSet::new();
    let mut entries = Vec::new();
    for dir in data_dirs() {
        let mut files = Vec::new();
        desktop_files(&dir.join("applications"), 2, &mut files, "");
        files.sort_unstable();
        for (id, file) in files {
            // A desktop file ID in an earlier directory overrides later ones.
            if ids.insert(id)
                && let Some(entry) = fs::read_to_string(&file)
                    .ok()
                    .and_then(|text| parse(&text, &paths, file))
            {
                entries.push(entry);
            }
        }
    }
    entries
}

fn parse(text: &str, paths: &[PathBuf], desktop_file: PathBuf) -> Option<Entry> {
    let mut in_entry = false;
    let (mut kind, mut name, mut exec, mut icon) = (None, None, None, None);
    for line in text.lines().map(str::trim) {
        if line.starts_with('[') {
            in_entry = line == "[Desktop Entry]";
            continue;
        }
        let Some((key, value)) = line.split_once('=').filter(|_| in_entry) else {
            continue;
        };
        let value = value.trim();
        match key.trim() {
            "Type" => kind = Some(value),
            "Name" => name = Some(value),
            "Exec" => exec = Some(value),
            "Icon" => icon = Some(value),
            "NoDisplay" | "Hidden" | "Terminal" if value == "true" => return None,
            _ => (),
        }
    }
    if kind != Some("Application") {
        return None;
    }
    let program = resolve(&first_program(exec?)?, paths)?;
    let canonical = fs::canonicalize(program).ok()?;
    if !canonical.is_file() {
        return None;
    }
    let folder = canonical
        .parent()
        .filter(|parent| private_folder(parent, paths));
    Some(Entry {
        name: name?.to_owned(),
        folder: folder.map(Path::to_path_buf),
        executable: canonical.to_str()?.to_owned(),
        desktop_file,
        icon: icon.filter(|icon| !icon.is_empty()).map(str::to_owned),
    })
}

/// True for an application's own install folder, where its launcher may start a sibling binary.
fn private_folder(folder: &Path, paths: &[PathBuf]) -> bool {
    const SHARED: &[&str] = &[
        "/",
        "/bin",
        "/sbin",
        "/usr/lib",
        "/usr/lib32",
        "/usr/lib64",
        "/usr/libexec",
        "/usr/local/lib",
        "/usr/local/libexec",
    ];
    let shared = SHARED.iter().any(|dir| folder == Path::new(dir))
        || folder
            .to_str()
            .is_none_or(|dir| dir.ends_with("-linux-gnu"))
        || paths
            .iter()
            .any(|dir| fs::canonicalize(dir).is_ok_and(|dir| dir == folder));
    !shared
}

/// Returns the program an `Exec` line starts, skipping an `env VAR=value` prefix.
fn first_program(exec: &str) -> Option<String> {
    let mut tokens = Vec::new();
    let mut current = String::new();
    let (mut quoted, mut escaped, mut started) = (false, false, false);
    for char in exec.chars() {
        match char {
            _ if escaped => {
                current.push(char);
                escaped = false;
            }
            '\\' if quoted => escaped = true,
            '"' => {
                quoted = !quoted;
                started = true;
            }
            ' ' | '\t' if !quoted => {
                if started || !current.is_empty() {
                    tokens.push(std::mem::take(&mut current));
                }
                started = false;
            }
            _ => current.push(char),
        }
    }
    if started || !current.is_empty() {
        tokens.push(current);
    }
    let mut tokens = tokens.into_iter().peekable();
    if tokens.peek().is_some_and(|token| token == "env") {
        tokens.next();
        while tokens
            .peek()
            .is_some_and(|token| token.starts_with('-') || token.contains('='))
        {
            if tokens
                .next()
                .is_some_and(|token| token == "-u" || token == "--unset")
            {
                tokens.next();
            }
        }
    }
    tokens.next().filter(|token| !token.is_empty())
}

fn resolve(program: &str, paths: &[PathBuf]) -> Option<PathBuf> {
    if program.contains('/') {
        let path = PathBuf::from(program);
        return path.is_absolute().then_some(path);
    }
    paths
        .iter()
        .map(|dir| dir.join(program))
        .find(|path| path.is_file())
}

/// Lists this user's processes in PID order with the program each one runs.
pub fn user_processes() -> Vec<PathBuf> {
    let Ok(uid) = fs::metadata("/proc/self").map(|metadata| metadata.uid()) else {
        return Vec::new();
    };
    let own = std::process::id();
    let Ok(listing) = fs::read_dir("/proc") else {
        return Vec::new();
    };
    let mut processes: Vec<_> = listing
        .flatten()
        .filter_map(|entry| {
            let pid: u32 = entry.file_name().to_str()?.parse().ok()?;
            if pid == own || entry.metadata().ok()?.uid() != uid {
                return None;
            }
            // Processes can exit or replace their image while the scan runs.
            let program = fs::read_link(entry.path().join("exe")).ok()?;
            program.is_file().then_some((pid, program))
        })
        .collect();
    processes.sort_unstable_by_key(|(pid, _)| *pid);
    processes.into_iter().map(|(_, program)| program).collect()
}

/// Pairs each application with at most one running program, preferring exact matches.
pub fn running<'a>(entries: &'a [Entry], processes: &[PathBuf]) -> Vec<(&'a Entry, String)> {
    let mut claimed = vec![false; entries.len()];
    let mut rows: Vec<(&Entry, String)> = Vec::new();
    for exact in [true, false] {
        for program in processes {
            let Some(target) = program.to_str() else {
                continue;
            };
            if rows.iter().any(|(_, row)| row == target) {
                continue;
            }
            if let Some(index) = (0..entries.len())
                .find(|&index| !claimed[index] && entries[index].runs(program, exact))
            {
                claimed[index] = true;
                rows.push((&entries[index], target.to_owned()));
            }
        }
    }
    rows
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_program_from_exec_lines() {
        assert_eq!(first_program("firefox %u").as_deref(), Some("firefox"));
        assert_eq!(
            first_program(r#""/opt/My App/app" --flag"#).as_deref(),
            Some("/opt/My App/app")
        );
        assert_eq!(
            first_program("env -u X GDK_BACKEND=x11 /usr/bin/code --new").as_deref(),
            Some("/usr/bin/code")
        );
        assert_eq!(first_program("  "), None);
    }

    #[test]
    fn matches_running_programs_to_visible_applications() {
        let dir = tempfile::tempdir().unwrap();
        let binary = dir.path().join("editor");
        let launcher = dir.path().join("browser-launcher");
        let browser = dir.path().join("browser");
        fs::write(&binary, b"\x7fELF").unwrap();
        fs::write(&launcher, b"#!/bin/sh\nexec browser").unwrap();
        fs::write(&browser, b"\x7fELF").unwrap();
        let editor = format!(
            "[Desktop Entry]\nType=Application\nName=Editor\nExec={} %F\n[Desktop Action new]\nName=Ignored\n",
            binary.display()
        );
        let hidden = format!(
            "[Desktop Entry]\nType=Application\nName=Hidden\nNoDisplay=true\nExec={}\n",
            binary.display()
        );
        let web = format!(
            "[Desktop Entry]\nType=Application\nName=Browser\nExec={}\n",
            launcher.display()
        );
        let paths = [PathBuf::from("/usr/bin")];
        assert!(parse(&hidden, &paths, PathBuf::new()).is_none());
        let editor_file = dir.path().join("editor.desktop");
        let browser_file = dir.path().join("browser.desktop");
        let entries = [
            parse(&editor, &paths, editor_file.clone()).unwrap(),
            parse(&web, &paths, browser_file.clone()).unwrap(),
        ];
        assert_eq!(entries[0].desktop_file, editor_file);
        assert_eq!(entries[1].desktop_file, browser_file);
        let canonical = |path: &Path| fs::canonicalize(path).unwrap();
        let rows = running(
            &entries,
            &[
                PathBuf::from("/usr/bin/unrelated"),
                canonical(&browser),
                canonical(&browser),
                canonical(&binary),
                canonical(&binary),
            ],
        );
        let names: Vec<_> = rows.iter().map(|(entry, _)| entry.name.as_str()).collect();
        assert_eq!(names, ["Editor", "Browser"]);
        assert_eq!(rows[1].1, canonical(&browser).to_str().unwrap());
    }
}
