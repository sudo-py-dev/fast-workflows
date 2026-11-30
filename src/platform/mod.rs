//! Desktop integration behind one interface: what is open now, native file pickers, and
//! icons. Each operating system implements the same functions in its own module, so the
//! rest of the app has no per-platform branches.

use crate::icons::Source;
use crate::store::Kind;

mod browser;

#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "linux")]
use linux as native;
#[cfg(target_os = "linux")]
pub(crate) use linux::validate_desktop_entry;
#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "macos")]
use macos as native;
#[cfg(windows)]
mod windows;
#[cfg(windows)]
use windows as native;

/// An application, folder, or site found open on the desktop.
#[derive(Clone)]
pub struct Found {
    pub kind: Kind,
    pub name: String,
    pub target: String,
}

/// The result of a capture scan. Notes describe sources that could not be read.
#[derive(Default)]
pub struct Scan {
    pub found: Vec<Found>,
    pub notes: Vec<String>,
}

/// Targets that are open right now, for the "already open" check before launching.
#[derive(Default)]
pub struct OpenNow {
    pub programs: Vec<String>,
    pub folders: Vec<String>,
    pub links: Vec<String>,
}

/// Lists open applications, folders, and sites. Runs on a worker thread.
pub fn scan(all_tabs: bool) -> Scan {
    let mut scan = native::scan();
    browser::capture(&mut scan, all_tabs);
    let mut seen = std::collections::HashSet::new();
    scan.found
        .retain(|found| seen.insert((found.kind, found.target.clone())));
    scan
}

/// Reports which of the requested kinds are open now. Runs on a worker thread.
pub fn open_now(kinds: &[Kind]) -> OpenNow {
    native::open_now(kinds)
}

/// Applications installed for this user, sorted by name. Runs on a worker thread.
pub fn installed() -> Vec<Found> {
    let mut apps = native::installed();
    let mut seen = std::collections::HashSet::new();
    apps.retain(|app| {
        crate::launch::validate_target(Kind::Program, &app.target).is_ok()
            && seen.insert(app.target.clone())
    });
    apps.sort_by_cached_key(|app| app.name.to_lowercase());
    apps
}

/// Finds the icon for a saved or found item. Runs on a worker thread and never runs the
/// target: it reads icon resources only after the target passes the launch validation.
pub fn icon(kind: Kind, target: &str) -> Option<Source> {
    crate::launch::validate_target(kind, target).ok()?;
    native::icon(kind, target)
}

/// Shows the native file or folder picker and reports the chosen path to `done`.
pub fn pick_path(
    ui: &crate::MainWindow,
    folder: bool,
    done: impl FnOnce(crate::MainWindow, Result<Option<String>, String>) + Send + 'static,
) {
    native::pick_path(ui, folder, done);
}
