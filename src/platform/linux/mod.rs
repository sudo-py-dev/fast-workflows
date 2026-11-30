//! Linux: visible X11 windows, running applications on Wayland, desktop-entry icons, and
//! Firefox tabs, and the XDG desktop portal file picker.

mod apps;
mod firefox;

use super::{Found, OpenNow, Scan};
use crate::app::{AppState, Tone};
use crate::i18n::tr;
use crate::icons::{self, Source};
use crate::store::{Kind, Result};
use std::collections::HashSet;
use std::path::Path;
use std::sync::OnceLock;

pub fn scan(_all_tabs: bool) -> Scan {
    let mut scan = match programs() {
        Ok(rows) => Scan {
            found: rows
                .into_iter()
                .map(|(name, target)| Found {
                    kind: Kind::Program,
                    name,
                    target,
                })
                .collect(),
            notes: Vec::new(),
        },
        Err(error) => Scan {
            found: Vec::new(),
            notes: vec![tr!("Applications: {0}", error)],
        },
    };
    let (tabs, failed) = firefox::capture();
    scan.found.extend(tabs);
    if failed {
        scan.notes.push(tr!("Could not read Firefox’s saved tabs."));
    }
    scan
}

pub fn open_now(kinds: &[Kind]) -> OpenNow {
    OpenNow {
        programs: if kinds.contains(&Kind::Program) {
            programs()
                .unwrap_or_default()
                .into_iter()
                .map(|(_, target)| target)
                .collect()
        } else {
            Vec::new()
        },
        ..OpenNow::default()
    }
}

pub fn installed() -> Vec<Found> {
    apps::entries()
        .into_iter()
        .filter_map(|entry| {
            Some(Found {
                kind: Kind::Program,
                name: entry.name,
                target: entry.desktop_file.to_str()?.to_owned(),
            })
        })
        .collect()
}

pub(crate) fn validate_desktop_entry(path: &Path) -> Result<()> {
    if apps::entries()
        .iter()
        .any(|entry| entry.desktop_file == path)
    {
        Ok(())
    } else {
        Err(std::io::Error::new(
            std::io::ErrorKind::NotFound,
            "The saved desktop entry is no longer available.",
        )
        .into())
    }
}

/// Installed applications, read once per run.
fn desktop_entries() -> &'static [apps::Entry] {
    static ENTRIES: OnceLock<Vec<apps::Entry>> = OnceLock::new();
    ENTRIES.get_or_init(apps::entries)
}

pub fn icon(kind: Kind, target: &str) -> Option<Source> {
    if kind != Kind::Program {
        return None;
    }
    let path = Path::new(target);
    let entries = desktop_entries();
    let entry = entries
        .iter()
        .find(|entry| entry.desktop_file == path)
        .or_else(|| apps::find(entries, path))?;
    icons::read_file(&apps::icon_file(entry.icon.as_deref()?)?)
}

pub fn pick_path(
    ui: &crate::MainWindow,
    folder: bool,
    done: impl FnOnce(crate::MainWindow, std::result::Result<Option<String>, String>) + Send + 'static,
) {
    // The portal dialog blocks its caller, so it runs on a worker thread.
    let started = crate::app::background(
        ui,
        "file-picker",
        move || {
            let dialog = rfd::FileDialog::new();
            let path = if folder {
                dialog.pick_folder()
            } else {
                dialog.pick_file()
            };
            path.map(|path| {
                path.into_os_string()
                    .into_string()
                    .map_err(|_| tr!("The selected path is not valid Unicode."))
            })
            .transpose()
        },
        done,
    );
    if let Err(error) = started {
        ui.notify(
            Tone::Error,
            tr!("Could not start the file picker: {0}", error),
        );
    }
}

/// Visible X11 windows, plus running installed applications on Wayland, as
/// (name, program path) pairs.
fn programs() -> Result<Vec<(String, String)>> {
    let wayland = std::env::var_os("WAYLAND_DISPLAY").is_some_and(|value| !value.is_empty());
    let x11 = std::env::var_os("DISPLAY")
        .is_some_and(|value| !value.is_empty())
        .then(x11_programs);
    let has_x11 = x11.is_some();
    let entries = desktop_entries();
    let mut rows = match x11 {
        Some(Ok(rows)) => rows,
        // Without Wayland, an X11 failure means there is no other source to fall back to.
        Some(Err(error)) if !wayland => return Err(error),
        _ => Vec::new(),
    };
    for (name, target) in &mut rows {
        if let Some(entry) = apps::find(entries, Path::new(target)) {
            name.clone_from(&entry.name);
        }
    }
    // Native Wayland clients are invisible to X11, so match the session's processes to
    // installed applications instead.
    if wayland || !has_x11 {
        rows.extend(
            apps::running(entries, &apps::user_processes())
                .into_iter()
                .map(|(entry, target)| (entry.name.clone(), target)),
        );
    }
    let mut seen = HashSet::new();
    rows.retain(|(_, target)| seen.insert(target.clone()));
    rows.sort_unstable();
    Ok(rows)
}

fn x11_programs() -> Result<Vec<(String, String)>> {
    use x11rb::connection::Connection;
    use x11rb::protocol::xproto::{AtomEnum, ConnectionExt, MapState};

    let (connection, screen) = x11rb::connect(None)?;
    let root = connection.setup().roots[screen].root;
    let client_list = connection
        .intern_atom(true, b"_NET_CLIENT_LIST")?
        .reply()?
        .atom;
    let process_id = connection.intern_atom(true, b"_NET_WM_PID")?.reply()?.atom;
    if client_list == 0 || process_id == 0 {
        return Err(tr!("The X11 window manager does not expose its application list.").into());
    }
    let clients = connection
        .get_property(false, root, client_list, AtomEnum::WINDOW, 0, 4096)?
        .reply()?;
    let clients = clients
        .value32()
        .ok_or_else(|| tr!("The X11 application list is unavailable."))?;
    let mut seen = HashSet::new();
    let mut rows = Vec::new();
    for window in clients {
        let entry = (|| {
            let attrs = connection
                .get_window_attributes(window)
                .ok()?
                .reply()
                .ok()?;
            if attrs.map_state != MapState::VIEWABLE {
                return None;
            }
            let property = connection
                .get_property(false, window, process_id, AtomEnum::CARDINAL, 0, 1)
                .ok()?
                .reply()
                .ok()?;
            let pid = property.value32()?.next()?;
            if pid == 0 || pid == std::process::id() {
                return None;
            }
            let path = std::fs::read_link(format!("/proc/{pid}/exe")).ok()?;
            let target = path.to_str()?.to_owned();
            let name = path.file_name()?.to_str()?.to_owned();
            path.is_file().then_some((name, target))
        })();
        if let Some((name, target)) = entry
            && seen.insert(target.clone())
        {
            rows.push((name, target));
        }
    }
    rows.sort_unstable();
    Ok(rows)
}
