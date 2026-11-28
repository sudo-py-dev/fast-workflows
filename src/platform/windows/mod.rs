//! Windows: visible top-level windows, Explorer folders, Chromium address bars through UI
//! Automation, shell icons, and the common item dialog.

mod browser;
mod file_picker;
mod icons;
mod programs;

use super::{Found, OpenNow, Scan};
use crate::app::{AppState, Tone};
use crate::i18n::tr;
use crate::store::Kind;

pub use icons::icon;
pub use programs::installed;

pub fn scan(all_tabs: bool) -> Scan {
    let mut scan = Scan::default();
    match programs::visible_programs() {
        Ok(rows) => scan.found.extend(found(Kind::Program, rows)),
        Err(error) => scan.notes.push(tr!("Applications: {0}", error)),
    }
    match programs::explorer_folders() {
        Ok(rows) => scan.found.extend(found(Kind::Folder, rows)),
        Err(error) => scan.notes.push(tr!("Explorer folders: {0}", error)),
    }
    match browser::scan(all_tabs, true) {
        Ok(tabs) => {
            scan.found.extend(found(Kind::Link, tabs.links));
            if tabs.incomplete {
                scan.notes
                    .push(tr!("Some browser tabs could not be read consistently."));
            }
        }
        Err(error) => scan.notes.push(tr!("Browser tabs: {0}", error)),
    }
    scan
}

pub fn open_now(kinds: &[Kind]) -> OpenNow {
    let targets =
        |rows: Vec<(String, String)>| rows.into_iter().map(|(_, target)| target).collect();
    OpenNow {
        programs: if kinds.contains(&Kind::Program) {
            programs::visible_programs()
                .map(targets)
                .unwrap_or_default()
        } else {
            Vec::new()
        },
        folders: if kinds.contains(&Kind::Folder) {
            programs::explorer_folders()
                .map(targets)
                .unwrap_or_default()
        } else {
            Vec::new()
        },
        links: if kinds.contains(&Kind::Link) {
            // Only the active tab of each window, so the check never switches tabs.
            browser::scan(false, false)
                .map(|tabs| targets(tabs.links))
                .unwrap_or_default()
        } else {
            Vec::new()
        },
    }
}

pub fn pick_path(
    ui: &crate::MainWindow,
    folder: bool,
    done: impl FnOnce(crate::MainWindow, Result<Option<String>, String>) + Send + 'static,
) {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use slint::ComponentHandle;

    // The dialog is modal to the app window, which keeps it in front of it.
    let owner = ui
        .window()
        .window_handle()
        .window_handle()
        .ok()
        .and_then(|handle| match handle.as_raw() {
            RawWindowHandle::Win32(handle) => Some(handle.hwnd.get()),
            _ => None,
        })
        .unwrap_or_default();
    let started = crate::app::background(
        ui,
        "file-picker",
        move || file_picker::choose_path(owner, folder).map_err(|error| error.to_string()),
        done,
    );
    if let Err(error) = started {
        ui.notify(
            Tone::Error,
            tr!("Could not start the file picker: {0}", error),
        );
    }
}

fn found(kind: Kind, rows: Vec<(String, String)>) -> impl Iterator<Item = Found> {
    rows.into_iter()
        .map(move |(name, target)| Found { kind, name, target })
}
