//! Browser adapters share URL validation, title fallback, and bounded snapshot reads.

use super::{Found, Scan};
use crate::i18n::tr;
use crate::launch::validate_target;
use crate::store::Kind;
use std::fs::File;
use std::io::{self, Read};
use std::path::Path;
#[cfg(target_os = "linux")]
use std::path::PathBuf;

mod chromium;
#[cfg(target_os = "linux")]
mod firefox;
#[cfg(target_os = "macos")]
mod macos;
#[cfg(windows)]
mod windows;

const MAX_SNAPSHOT_BYTES: usize = 64 * 1024 * 1024;

pub(super) fn capture(scan: &mut Scan, all_tabs: bool) {
    scan.found
        .extend(chromium::capture(all_tabs || !cfg!(windows)));
    #[cfg(target_os = "linux")]
    {
        let (tabs, failed) = firefox::capture();
        scan.found.extend(tabs);
        if failed {
            scan.notes.push(tr!("Could not read Firefox’s saved tabs."));
        }
    }
    #[cfg(windows)]
    match windows::scan(all_tabs, true) {
        Ok(tabs) => {
            scan.found.extend(tabs.links);
            if tabs.incomplete {
                scan.notes
                    .push(tr!("Some browser tabs could not be read consistently."));
            }
        }
        Err(error) => scan.notes.push(tr!("Browser tabs: {0}", error)),
    }
    #[cfg(target_os = "macos")]
    match macos::tabs() {
        Ok(tabs) => scan.found.extend(tabs),
        Err(error) => scan.notes.push(tr!("Browser tabs: {0}", error)),
    }
}

#[cfg(any(windows, target_os = "macos"))]
pub(super) fn open_links() -> Vec<String> {
    // Launch checks use live adapters because a snapshot can lag behind the browser.
    #[cfg(windows)]
    let tabs = windows::scan(false, false).map(|scan| scan.links);
    #[cfg(target_os = "macos")]
    let tabs = macos::tabs();
    tabs.unwrap_or_default()
        .into_iter()
        .map(|tab| tab.target)
        .collect()
}

fn link(target: String, title: Option<&str>) -> Option<Found> {
    validate_target(Kind::Link, &target).ok()?;
    let name = title
        .and_then(|title| crate::app::name(title).ok())
        .or_else(|| url::Url::parse(&target).ok()?.host_str().map(str::to_owned))?;
    Some(Found {
        kind: Kind::Link,
        name,
        target,
    })
}

fn read_snapshot_bytes(path: &Path) -> io::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    File::open(path)?
        .take((MAX_SNAPSHOT_BYTES + 1) as u64)
        .read_to_end(&mut bytes)?;
    if bytes.len() > MAX_SNAPSHOT_BYTES {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "Browser session snapshot exceeds size limit",
        ));
    }
    Ok(bytes)
}

#[cfg(target_os = "linux")]
fn linux_config() -> (Option<PathBuf>, Option<PathBuf>) {
    let home = std::env::var_os("HOME").map(PathBuf::from);
    let config = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .or_else(|| home.as_ref().map(|home| home.join(".config")));
    (home, config)
}
