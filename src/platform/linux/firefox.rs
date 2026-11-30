//! Firefox periodically writes open windows and tabs to a recovery snapshot.

use super::Found;
use crate::launch::validate_target;
use crate::store::Kind;
use rustix::process::{Flock, FlockOffsetType, FlockType, fcntl_getlk};
use serde::Deserialize;
use std::collections::HashSet;
use std::fs::{self, File};
use std::io::{self, Read};
use std::path::{Path, PathBuf};

const MAX_SNAPSHOT_BYTES: usize = 64 * 1024 * 1024;

pub(super) fn capture() -> (Vec<Found>, bool) {
    let home = std::env::var_os("HOME").map(PathBuf::from);
    let config = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .or_else(|| home.as_ref().map(|home| home.join(".config")));
    let mut roots = Vec::new();
    if let Some(config) = config {
        roots.push(config.join("mozilla/firefox"));
    }
    if let Some(home) = home {
        roots.extend([
            home.join(".mozilla/firefox"),
            home.join("snap/firefox/common/.config/mozilla/firefox"),
            home.join("snap/firefox/common/.mozilla/firefox"),
            home.join(".var/app/org.mozilla.firefox/config/mozilla/firefox"),
            home.join(".var/app/org.mozilla.firefox/.mozilla/firefox"),
        ]);
    }
    capture_profiles(roots)
}

fn capture_profiles(roots: Vec<PathBuf>) -> (Vec<Found>, bool) {
    let mut seen = HashSet::new();
    let mut found = Vec::new();
    let mut failed = false;
    for root in roots {
        let Ok(ini) = fs::read_to_string(root.join("profiles.ini")) else {
            continue;
        };
        for profile in profile_paths(&root, &ini) {
            if !seen.insert(profile.clone()) || !profile_is_open(&profile) {
                continue;
            }
            match read_snapshot(&profile.join("sessionstore-backups/recovery.jsonlz4")) {
                Ok(tabs) => found.extend(tabs),
                Err(error) if error.kind() == io::ErrorKind::NotFound => {}
                Err(_) => failed = true,
            }
        }
    }
    (found, failed)
}

fn profile_paths<'a>(root: &'a Path, ini: &'a str) -> impl Iterator<Item = PathBuf> + 'a {
    ini.trim_start_matches('\u{feff}')
        .split("\n[")
        .filter_map(move |section| {
            let (name, settings) = section.trim_start_matches('[').split_once(']')?;
            if !name
                .strip_prefix("Profile")
                .is_some_and(|id| id.parse::<u32>().is_ok())
            {
                return None;
            }
            let mut relative = None;
            let mut path = None;
            for (key, value) in settings.lines().filter_map(|line| line.split_once('=')) {
                match key.trim() {
                    "IsRelative" => relative = Some(value.trim()),
                    "Path" => path = Some(Path::new(value.trim())),
                    _ => {}
                }
            }
            let path = path?;
            match relative {
                Some("1") if path.is_relative() && !path.as_os_str().is_empty() => {
                    Some(root.join(path))
                }
                Some("0") if path.is_absolute() => Some(path.to_path_buf()),
                _ => None,
            }
        })
}

fn profile_is_open(profile: &Path) -> bool {
    // Query Firefox's POSIX write lock without creating, modifying, or acquiring it.
    let Ok(file) = File::open(profile.join(".parentlock")) else {
        return false;
    };
    fcntl_getlk(
        file,
        &Flock {
            start: 0,
            length: 0,
            pid: None,
            typ: FlockType::ReadLock,
            offset_type: FlockOffsetType::Set,
        },
    )
    .is_ok_and(|lock| lock.is_some())
}

#[derive(Deserialize)]
struct SessionSnapshot {
    windows: Vec<Window>,
}

#[derive(Deserialize)]
struct Window {
    #[serde(default, rename = "isPrivate")]
    private: bool,
    tabs: Vec<Tab>,
}

#[derive(Deserialize)]
struct Tab {
    #[serde(default, rename = "isPrivate")]
    private: bool,
    index: Option<usize>,
    entries: Vec<Entry>,
}

#[derive(Deserialize)]
struct Entry {
    url: String,
    title: Option<String>,
}

fn read_snapshot(path: &Path) -> io::Result<Vec<Found>> {
    let mut snapshot = Vec::new();
    File::open(path)?
        .take((MAX_SNAPSHOT_BYTES + 1) as u64)
        .read_to_end(&mut snapshot)?;
    let invalid = || {
        io::Error::new(
            io::ErrorKind::InvalidData,
            "Invalid Firefox session snapshot",
        )
    };
    if snapshot.len() > MAX_SNAPSHOT_BYTES {
        return Err(invalid());
    }
    let bytes = snapshot.strip_prefix(b"mozLz40\0").ok_or_else(invalid)?;
    let size = bytes.first_chunk::<4>().ok_or_else(invalid)?;
    let size = u32::from_le_bytes(*size) as usize;
    if size > MAX_SNAPSHOT_BYTES {
        return Err(invalid());
    }
    let mut json = vec![0; size];
    if lz4_flex::block::decompress_into(&bytes[4..], &mut json).ok() != Some(size) {
        return Err(invalid());
    }
    let snapshot: SessionSnapshot = serde_json::from_slice(&json).map_err(io::Error::other)?;
    Ok(snapshot
        .windows
        .into_iter()
        .filter(|window| !window.private)
        .flat_map(|window| window.tabs)
        .filter(|tab| !tab.private)
        .filter_map(|mut tab| {
            // Firefox stores a one-based index into the tab's navigation history.
            let index = tab.index.unwrap_or(tab.entries.len()).checked_sub(1)?;
            if index >= tab.entries.len() {
                return None;
            }
            let entry = tab.entries.swap_remove(index);
            validate_target(Kind::Link, &entry.url).ok()?;
            let name = entry
                .title
                .and_then(|title| crate::app::name(&title).ok())
                .or_else(|| {
                    url::Url::parse(&entry.url)
                        .ok()?
                        .host_str()
                        .map(str::to_owned)
                })?;
            Some(Found {
                kind: Kind::Link,
                name,
                target: entry.url,
            })
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extracts_only_current_public_web_pages_from_recovery() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("recovery.jsonlz4");
        let json = br#"{
            "windows": [
                {"tabs": [
                    {"index": 2, "entries": [
                        {"url": "https://example.com/previous"},
                        {"url": "https://example.com/current", "title": "Current tab"},
                        {"url": "https://example.com/forward"}
                    ]},
                    {"index": 1, "entries": [{"url": "https://example.org"}]},
                    {"index": 1, "entries": [{"url": "about:config"}]},
                    {"index": 1, "isPrivate": true, "entries": [{"url": "https://example.com/private-tab"}]},
                    {"index": 1, "entries": []}
                ]},
                {"isPrivate": true, "tabs": [
                    {"index": 1, "entries": [{"url": "https://example.com/private-window"}]}
                ]}
            ],
            "_closedWindows": [
                {"tabs": [{"index": 1, "entries": [{"url": "https://example.com/closed"}]}]}
            ]
        }"#;
        let mut bytes = b"mozLz40\0".to_vec();
        bytes.extend(lz4_flex::block::compress_prepend_size(json));
        fs::write(&path, bytes).unwrap();
        let tabs = read_snapshot(&path).unwrap();
        assert_eq!(tabs.len(), 2);
        assert_eq!(tabs[0].target, "https://example.com/current");
        assert_eq!(tabs[0].name, "Current tab");
        assert_eq!(tabs[1].name, "example.org");

        fs::write(&path, b"mozLz40\0\xff\xff\xff\xff").unwrap();
        assert_eq!(
            read_snapshot(&path).err().unwrap().kind(),
            io::ErrorKind::InvalidData
        );
    }

    #[test]
    fn finds_registered_profiles_and_ignores_unlocked_profiles() {
        let root = tempfile::tempdir().unwrap();
        let profile = root.path().join("work.default");
        let ini = "[Profile0]\r\nIsRelative=1\r\nPath=work.default\r\n\r\n[InstallAB]\r\nDefault=ignored\r\n[Profile1]\r\nIsRelative=0\r\nPath=/custom/firefox\r\n";
        assert_eq!(
            profile_paths(root.path(), ini).collect::<Vec<_>>(),
            [profile.clone(), PathBuf::from("/custom/firefox")]
        );
        fs::create_dir(&profile).unwrap();
        File::create(profile.join(".parentlock")).unwrap();
        assert!(!profile_is_open(&profile));
    }
}
