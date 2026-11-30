//! The installed-apps picker: search the computer's applications and add several at once.

use crate::app::{AppState, Session, Tone, background, model, selected};
use crate::i18n::{tr, trn};
use crate::platform::{self, Found};
use crate::store::Kind;
use crate::{AppRow, MainWindow, icons};
use slint::{ComponentHandle, Image, Model};
use std::collections::HashSet;
use std::{cell::RefCell, rc::Rc};

/// The full list, read once per run, and the targets the user has checked.
#[derive(Default)]
struct Picker {
    apps: Option<Vec<Found>>,
    checked: HashSet<String>,
    query: String,
}

thread_local! {
    // Lives on the UI thread, where every callback and the scan's result run.
    static PICKER: RefCell<Picker> = RefCell::new(Picker::default());
}

fn with_picker<T>(edit: impl FnOnce(&mut Picker) -> T) -> T {
    PICKER.with(|picker| edit(&mut picker.borrow_mut()))
}

/// The apps that match the current search.
fn matching(picker: &Picker) -> impl Iterator<Item = &Found> {
    let query = picker.query.trim().to_lowercase();
    picker.apps.iter().flatten().filter(move |app| {
        query.is_empty()
            || app.name.to_lowercase().contains(&query)
            || app.target.to_lowercase().contains(&query)
    })
}

/// Shows the apps that match the search, keeping each app's checked state.
fn show(ui: &MainWindow, picker: &Picker) {
    let rows = matching(picker)
        .map(|app| AppRow {
            kind_index: Kind::Program.index(),
            icon: Image::default(),
            name: app.name.as_str().into(),
            target: app.target.as_str().into(),
            checked: picker.checked.contains(&app.target),
        })
        .collect();
    let app = ui.app();
    app.set_installed_rows(model(rows));
    app.set_installed_count(picker.checked.len() as i32);
    icons::fill(ui);
}

/// Fills the picker without a background scan. Previews have no event loop to deliver it.
#[cfg(test)]
pub(crate) fn preload(apps: Vec<Found>) {
    with_picker(|picker| picker.apps = Some(apps));
}

/// Adds the chosen apps to the current workspace, skipping ones already there.
fn add_chosen(ui: &MainWindow, state: &Rc<RefCell<Session>>, chosen: Vec<Found>) -> bool {
    let mut added = 0;
    let saved = state.borrow_mut().change(ui, "", |draft, current| {
        let workspace = selected(current)?;
        for app in &chosen {
            // Apps already in the workspace are skipped rather than added twice.
            let present = draft.workspaces[workspace].items.iter().any(|member| {
                let item = &draft.items[&member.item_id];
                item.kind == Kind::Program && item.target == app.target
            });
            if !present {
                draft.add_item(workspace, Kind::Program, &app.name, &app.target);
                added += 1;
            }
        }
        Ok(current)
    });
    if saved {
        with_picker(|picker| picker.checked.clear());
        if added == 0 {
            ui.notify(Tone::Info, tr!("These apps are already in the workspace."));
        } else {
            ui.notify(
                Tone::Success,
                trn!("Added {n} app.", "Added {n} apps.", added),
            );
        }
    }
    saved
}

pub(crate) fn connect(ui: &MainWindow, state: Rc<RefCell<Session>>) {
    let weak = ui.as_weak();
    ui.app().on_open_installed(move || {
        let Some(ui) = weak.upgrade() else { return };
        let loaded = with_picker(|picker| {
            picker.checked.clear();
            picker.query.clear();
            picker.apps.is_some()
        });
        ui.app().set_installed_query("".into());
        ui.app().set_apps(true);
        if loaded {
            with_picker(|picker| show(&ui, picker));
            return;
        }
        ui.app().set_installed_loading(true);
        // Only the scan runs in the background; the picker state stays on the UI thread.
        let started = background(&ui, "installed-apps", platform::installed, |ui, apps| {
            ui.app().set_installed_loading(false);
            with_picker(|picker| {
                picker.apps = Some(apps);
                show(&ui, picker);
            });
        });
        if let Err(error) = started {
            ui.app().set_installed_loading(false);
            ui.notify(
                Tone::Error,
                tr!("Could not list installed apps: {0}", error),
            );
        }
    });

    let weak = ui.as_weak();
    ui.app().on_filter_installed(move |query| {
        let Some(ui) = weak.upgrade() else { return };
        with_picker(|picker| {
            picker.query = query.to_string();
            show(&ui, picker);
        });
    });

    let weak = ui.as_weak();
    ui.app().on_toggle_installed(move |index, checked| {
        let Some(ui) = weak.upgrade() else { return };
        let Ok(index) = usize::try_from(index) else {
            return;
        };
        let rows = ui.app().get_installed_rows();
        let Some(mut row) = rows.row_data(index) else {
            return;
        };
        let count = with_picker(|picker| {
            if checked {
                picker.checked.insert(row.target.to_string());
            } else {
                picker.checked.remove(row.target.as_str());
            }
            picker.checked.len()
        });
        row.checked = checked;
        rows.set_row_data(index, row);
        ui.app().set_installed_count(count as i32);
    });

    let weak = ui.as_weak();
    let add_state = state.clone();
    ui.app().on_add_installed(move || {
        let Some(ui) = weak.upgrade() else {
            return false;
        };
        let chosen: Vec<Found> = with_picker(|picker| {
            picker
                .apps
                .iter()
                .flatten()
                .filter(|app| picker.checked.contains(&app.target))
                .cloned()
                .collect()
        });
        add_chosen(&ui, &add_state, chosen)
    });

    // Capture selection: add every app the search shows, without checking them first.
    let weak = ui.as_weak();
    ui.app().on_add_all_installed(move || {
        let Some(ui) = weak.upgrade() else {
            return false;
        };
        let chosen: Vec<Found> = with_picker(|picker| matching(picker).cloned().collect());
        add_chosen(&ui, &state, chosen)
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::connect;
    use crate::store::Repository;

    #[test]
    fn picks_several_installed_apps_and_skips_ones_already_added() {
        i_slint_backend_testing::init_no_event_loop();
        let directory = tempfile::tempdir().unwrap();
        let (repository, store) =
            Repository::open(directory.path().join("store.json"), None).unwrap();
        let ui = MainWindow::new().unwrap();
        connect(&ui, Rc::new(RefCell::new(Session::new(repository, store))));
        let app = ui.app();
        assert!(app.invoke_create_workspace("Work".into()));

        let found = |name: &str, target: &str| Found {
            kind: Kind::Program,
            name: name.into(),
            target: target.into(),
        };
        with_picker(|picker| {
            picker.apps = Some(vec![
                found("Editor", "/opt/editor/editor"),
                found("Browser", "/opt/browser/browser"),
                found("Terminal", "/opt/terminal/terminal"),
            ]);
        });
        app.invoke_open_installed();
        assert!(app.get_apps());
        assert_eq!(app.get_installed_rows().row_count(), 3);

        // Selection survives searching.
        app.invoke_filter_installed("edit".into());
        assert_eq!(app.get_installed_rows().row_count(), 1);
        app.invoke_toggle_installed(0, true);
        app.invoke_filter_installed("".into());
        let browser = (0..3)
            .find(|&i| app.get_installed_rows().row_data(i).unwrap().name == "Browser")
            .unwrap();
        app.invoke_toggle_installed(browser as i32, true);
        assert_eq!(app.get_installed_count(), 2);

        assert!(app.invoke_add_installed());
        assert_eq!(app.get_resources().row_count(), 2);
        assert_eq!(app.get_status(), "Added 2 apps.");

        // Adding the same app again leaves the workspace unchanged.
        app.invoke_open_installed();
        app.invoke_toggle_installed(0, true);
        assert!(app.invoke_add_installed());
        assert_eq!(app.get_resources().row_count(), 2);
        assert_eq!(app.get_status(), "These apps are already in the workspace.");
    }

    #[test]
    fn capture_selection_adds_every_listed_app() {
        i_slint_backend_testing::init_no_event_loop();
        let directory = tempfile::tempdir().unwrap();
        let (repository, store) =
            Repository::open(directory.path().join("store.json"), None).unwrap();
        let ui = MainWindow::new().unwrap();
        connect(&ui, Rc::new(RefCell::new(Session::new(repository, store))));
        let app = ui.app();
        assert!(app.invoke_create_workspace("Work".into()));

        let found = |name: &str, target: &str| Found {
            kind: Kind::Program,
            name: name.into(),
            target: target.into(),
        };
        with_picker(|picker| {
            picker.apps = Some(vec![
                found("Editor", "/opt/editor/editor"),
                found("Browser", "/opt/browser/browser"),
                found("Terminal", "/opt/terminal/terminal"),
            ]);
        });
        app.invoke_open_installed();

        // A search narrows what the button adds.
        app.invoke_filter_installed("edit".into());
        assert!(app.invoke_add_all_installed());
        assert_eq!(app.get_resources().row_count(), 1);
        assert_eq!(app.get_status(), "Added 1 app.");

        // With no search it adds the rest, skipping what is already there.
        app.invoke_open_installed();
        assert!(app.invoke_add_all_installed());
        assert_eq!(app.get_resources().row_count(), 3);
        assert_eq!(app.get_status(), "Added 2 apps.");

        // Nothing new is left to add.
        app.invoke_open_installed();
        assert!(app.invoke_add_all_installed());
        assert_eq!(app.get_resources().row_count(), 3);
        assert_eq!(app.get_status(), "These apps are already in the workspace.");
    }
}
