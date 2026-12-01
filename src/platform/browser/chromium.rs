//! Discover active Chromium profiles and their current session logs.

mod session;

use super::{Found, read_snapshot_bytes};
use std::collections::BTreeMap;
use std::ffi::OsStr;
use std::fs;
use std::path::{Path, PathBuf};

/// Chromium SNSS session commands are append-only and use a separate log per profile.
/// Match the filename's creation time to a running browser before reading it. Last
/// session and recently closed tabs files are deliberately excluded.
pub(super) fn capture(all_tabs: bool) -> Vec<Found> {
    use sysinfo::{ProcessRefreshKind, ProcessesToUpdate, System, UpdateKind, get_current_pid};

    let Ok(mut system) = System::new() else {
        return Vec::new();
    };
    system.refresh_processes_specifics(
        ProcessesToUpdate::All,
        true,
        ProcessRefreshKind::nothing()
            .without_tasks()
            .with_user(UpdateKind::OnlyIfNotSet),
    );
    let Some(user) = get_current_pid()
        .ok()
        .and_then(|pid| system.process(pid))
        .and_then(|process| process.user_id())
    else {
        return Vec::new();
    };
    let browsers: Vec<_> = system
        .processes()
        .values()
        .filter_map(|process| {
            if process.user_id() != Some(user) {
                return None;
            }
            let browser = ChromiumBrowser::from_executable(process.name().to_str()?)?;
            Some((process.pid(), browser))
        })
        .collect();
    let ids: Vec<_> = browsers.iter().map(|(pid, _)| *pid).collect();
    system.refresh_processes_specifics(
        ProcessesToUpdate::Some(&ids),
        true,
        ProcessRefreshKind::nothing()
            .without_tasks()
            .with_cmd(UpdateKind::Always),
    );
    let mut roots = BTreeMap::<PathBuf, u64>::new();
    for (pid, browser) in browsers {
        let Some(process) = system.process(pid) else {
            continue;
        };
        // Chromium can rewrite argv into one process-title string on Linux.
        let args: Vec<&OsStr> = match process.cmd() {
            [title]
                if cfg!(target_os = "linux")
                    && title.to_str().is_some_and(|title| title.contains(" --")) =>
            {
                title
                    .to_str()
                    .unwrap()
                    .split_ascii_whitespace()
                    .map(OsStr::new)
                    .collect()
            }
            args => args.iter().map(|arg| arg.as_os_str()).collect(),
        };
        if args.is_empty() {
            continue;
        }
        if args
            .iter()
            .any(|arg| arg.to_str().is_some_and(|arg| arg.starts_with("--type=")))
        {
            continue;
        }
        let start = process.start_time();
        if start == 0 {
            continue;
        }
        let custom = args.iter().enumerate().find_map(|(index, arg)| {
            let arg = arg.to_str()?;
            if arg == "--user-data-dir" {
                args.get(index + 1).map(PathBuf::from)
            } else {
                arg.strip_prefix("--user-data-dir=").map(PathBuf::from)
            }
        });
        let candidates = if let Some(custom) = custom {
            vec![custom]
        } else {
            browser.data_roots()
        };
        for root in candidates.into_iter().filter(|root| root.is_absolute()) {
            roots
                .entry(root)
                .and_modify(|time| *time = (*time).max(start))
                .or_insert(start);
        }
    }
    roots
        .into_iter()
        .flat_map(|(root, start)| {
            fs::read_dir(root)
                .into_iter()
                .flatten()
                .flatten()
                .filter_map(move |profile| current_session(&profile.path().join("Sessions"), start))
                .filter_map(move |path| {
                    session::decode(&read_snapshot_bytes(&path).ok()?, all_tabs)
                })
                .flatten()
        })
        .collect()
}

#[derive(Clone, Copy)]
pub(super) enum ChromiumBrowser {
    Chrome,
    Chromium,
    Edge,
    Brave,
    Vivaldi,
}

impl ChromiumBrowser {
    pub(super) fn from_executable(name: &str) -> Option<Self> {
        let name = name.to_ascii_lowercase();
        match name.strip_suffix(".exe").unwrap_or(&name) {
            "chrome" | "google-chrome" | "google chrome" => Some(Self::Chrome),
            "chromium" | "chromium-browser" => Some(Self::Chromium),
            "msedge" | "microsoft-edge" | "microsoft edge" => Some(Self::Edge),
            "brave" | "brave-browser" | "brave browser" => Some(Self::Brave),
            "vivaldi" | "vivaldi-bin" => Some(Self::Vivaldi),
            _ => None,
        }
    }

    fn data_roots(self) -> Vec<PathBuf> {
        #[cfg(windows)]
        return std::env::var_os("LOCALAPPDATA")
            .map(PathBuf::from)
            .into_iter()
            .map(|base| {
                base.join(match self {
                    Self::Chrome => "Google/Chrome/User Data",
                    Self::Chromium => "Chromium/User Data",
                    Self::Edge => "Microsoft/Edge/User Data",
                    Self::Brave => "BraveSoftware/Brave-Browser/User Data",
                    Self::Vivaldi => "Vivaldi/User Data",
                })
            })
            .collect();
        #[cfg(target_os = "macos")]
        return std::env::var_os("HOME")
            .map(PathBuf::from)
            .into_iter()
            .map(|home| {
                home.join("Library/Application Support").join(match self {
                    Self::Chrome => "Google/Chrome",
                    Self::Chromium => "Chromium",
                    Self::Edge => "Microsoft Edge",
                    Self::Brave => "BraveSoftware/Brave-Browser",
                    Self::Vivaldi => "Vivaldi",
                })
            })
            .collect();
        #[cfg(target_os = "linux")]
        {
            let (home, config) = super::linux_config();
            let (dir, flatpak, snap) = match self {
                Self::Chrome => ("google-chrome", "com.google.Chrome", None),
                Self::Chromium => ("chromium", "org.chromium.Chromium", Some("chromium")),
                Self::Edge => ("microsoft-edge", "com.microsoft.Edge", None),
                Self::Brave => (
                    "BraveSoftware/Brave-Browser",
                    "com.brave.Browser",
                    Some("brave"),
                ),
                Self::Vivaldi => ("vivaldi", "com.vivaldi.Vivaldi", None),
            };
            let mut roots: Vec<_> = config.into_iter().map(|root| root.join(dir)).collect();
            if let Some(home) = home {
                roots.push(home.join(".var/app").join(flatpak).join("config").join(dir));
                if let Some(snap) = snap {
                    roots.push(home.join("snap").join(snap).join("common").join(dir));
                    roots.push(
                        home.join("snap")
                            .join(snap)
                            .join("current/.config")
                            .join(dir),
                    );
                }
            }
            roots
        }
    }
}

fn current_session(directory: &Path, process_start: u64) -> Option<PathBuf> {
    const WINDOWS_EPOCH_OFFSET: u64 = 11_644_473_600;
    let minimum = process_start
        .checked_add(WINDOWS_EPOCH_OFFSET)?
        .checked_mul(1_000_000)?;
    fs::read_dir(directory)
        .ok()?
        .filter_map(|entry| {
            let entry = entry.ok()?;
            if !entry.file_type().ok()?.is_file() {
                return None;
            }
            let time = entry
                .file_name()
                .to_str()?
                .strip_prefix("Session_")?
                .parse::<u64>()
                .ok()?;
            (time >= minimum).then(|| (time, entry.path()))
        })
        .max_by_key(|(time, _)| *time)
        .map(|(_, path)| path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn profile_session_must_be_from_the_running_browser() {
        let dir = tempfile::tempdir().unwrap();
        let start = 1_700_000_000;
        let timestamp = (start + 11_644_473_600u64) * 1_000_000;
        fs::write(dir.path().join(format!("Session_{}", timestamp - 1)), []).unwrap();
        fs::write(dir.path().join(format!("Tabs_{}", timestamp + 2)), []).unwrap();
        assert!(current_session(dir.path(), start).is_none());
        let latest = dir.path().join(format!("Session_{}", timestamp + 1));
        fs::write(&latest, []).unwrap();
        assert_eq!(current_session(dir.path(), start), Some(latest));
    }
}
