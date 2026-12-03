use crate::app::{
    AppState, Session, Tone, background, model, name, optional_description, selected,
};
use crate::i18n::{tr, trn};
use crate::store::{Kind, Store, Workspace};
use crate::{CaptureRow, MainWindow, launch};
use crate::{icons, platform};
use slint::{ComponentHandle, Image, Model, ModelRc, SharedString};
use std::{cell::RefCell, collections::HashSet, rc::Rc};

fn target_key(row: &CaptureRow) -> (i32, SharedString) {
    (row.kind_index, row.target.clone())
}

fn refresh_found(ui: &MainWindow) {
    let app = ui.app();
    let staged: HashSet<_> = app
        .get_staged_capture()
        .iter()
        .map(|row| target_key(&row))
        .collect();
    let found = app.get_capture_rows();
    let mut staged_count = 0;
    for index in 0..found.row_count() {
        let Some(mut row) = found.row_data(index) else {
            continue;
        };
        let added = staged.contains(&target_key(&row));
        staged_count += i32::from(added);
        if row.staged != added {
            row.staged = added;
            found.set_row_data(index, row);
        }
    }
    app.set_capture_found_staged_count(staged_count);
}

fn stage_items(
    ui: &MainWindow,
    session: &RefCell<Session>,
    items: impl IntoIterator<Item = CaptureRow>,
) {
    let app = ui.app();
    if app.get_busy() {
        return;
    }
    let mut staged: Vec<_> = app.get_staged_capture().iter().collect();
    let previous_count = staged.len();
    let mut targets: HashSet<_> = staged.iter().map(target_key).collect();
    staged.extend(
        items
            .into_iter()
            .filter(|item| targets.insert(target_key(item))),
    );
    if staged.len() == previous_count {
        return;
    }
    app.set_staged_capture(model(staged));
    let state = session.borrow();
    refresh_duplicates(
        ui,
        state.selected.map(|index| &state.store.workspaces[index]),
        &state.store,
    );
    refresh_found(ui);
    ui.notify(Tone::Info, "");
}

fn is_duplicate(store: &Store, workspace: &Workspace, row: &CaptureRow) -> bool {
    workspace.items.iter().any(|member| {
        let item = &store.items[&member.item_id];
        item.kind.index() == row.kind_index && item.target == row.target.as_str()
    })
}

pub(crate) fn refresh_duplicates(ui: &MainWindow, workspace: Option<&Workspace>, store: &Store) {
    let app = ui.app();
    let staged = app.get_staged_capture();
    let mut new_count = 0;
    for index in 0..staged.row_count() {
        let Some(mut row) = staged.row_data(index) else {
            continue;
        };
        let duplicate = workspace.is_some_and(|workspace| is_duplicate(store, workspace, &row));
        new_count += i32::from(!duplicate);
        if row.duplicate != duplicate {
            row.duplicate = duplicate;
            staged.set_row_data(index, row);
        }
    }
    app.set_capture_new_count(new_count);
}

pub(crate) fn connect(ui: &MainWindow, state: Rc<RefCell<Session>>) {
    let weak = ui.as_weak();
    let session = state.clone();
    ui.app().on_stage_capture(move |index| {
        let Some(ui) = weak.upgrade() else { return };
        let Ok(index) = usize::try_from(index) else {
            return;
        };
        stage_items(&ui, &session, ui.app().get_capture_rows().row_data(index));
    });

    let weak = ui.as_weak();
    let session = state.clone();
    ui.app().on_stage_all_capture(move || {
        let Some(ui) = weak.upgrade() else { return };
        stage_items(&ui, &session, ui.app().get_capture_rows().iter());
    });

    let weak = ui.as_weak();
    let session = state.clone();
    ui.app().on_unstage_capture(move |index| {
        let Some(ui) = weak.upgrade() else { return };
        ui.app().set_staged_capture(model(
            ui.app()
                .get_staged_capture()
                .iter()
                .enumerate()
                .filter_map(|(position, row)| {
                    (usize::try_from(index) != Ok(position)).then_some(row)
                })
                .collect(),
        ));
        let state = session.borrow();
        refresh_duplicates(
            &ui,
            state.selected.map(|index| &state.store.workspaces[index]),
            &state.store,
        );
        refresh_found(&ui);
    });

    let weak = ui.as_weak();
    ui.app()
        .on_edit_staged_capture(move |index, input, description| {
            let Some(ui) = weak.upgrade() else {
                return false;
            };
            let Ok(index) = usize::try_from(index) else {
                return false;
            };
            let staged = ui.app().get_staged_capture();
            let Some(mut row) = staged.row_data(index) else {
                return false;
            };
            match name(&input).and_then(|name| {
                optional_description(&description).map(|description| (name, description))
            }) {
                Ok((name, description)) => {
                    row.name = name.into();
                    row.description = description.unwrap_or_default().into();
                    staged.set_row_data(index, row);
                    true
                }
                Err(error) => {
                    ui.notify(Tone::Error, error.to_string());
                    false
                }
            }
        });

    let weak = ui.as_weak();
    ui.app().on_valid_capture_name(|input| name(&input).is_ok());
    let session = state.clone();
    ui.app()
        .on_save_capture(move |allow_duplicates, new_workspace| {
            let Some(ui) = weak.upgrade() else {
                return false;
            };
            let staged = ui.app().get_staged_capture();
            let mut state = session.borrow_mut();
            let mut skipped = 0;
            let saved = state.change(&ui, &tr!("Captured items saved."), |draft, current| {
                let workspace = if new_workspace.is_empty() {
                    selected(current)?
                } else {
                    draft.create_workspace(name(&new_workspace)?)
                };
                let mut added = 0;
                for row in staged.iter() {
                    let kind = Kind::from_index(row.kind_index)
                        .ok_or_else(|| tr!("Unknown captured item type."))?;
                    if !allow_duplicates && is_duplicate(draft, &draft.workspaces[workspace], &row)
                    {
                        skipped += 1;
                        continue;
                    }
                    launch::validate_target(kind, &row.target)?;
                    draft
                        .add_item(workspace, kind, &name(&row.name)?, &row.target)
                        .description = optional_description(&row.description)?;
                    added += 1;
                }
                if added == 0 {
                    return Err(tr!(
                        "No new items to save. Choose more items or allow duplicates."
                    )
                    .into());
                }
                Ok(Some(workspace))
            });
            if saved {
                ui.app().set_staged_capture(ModelRc::default());
                ui.app().set_capture_new_count(0);
                refresh_found(&ui);
                if skipped > 0 {
                    ui.notify(
                        Tone::Success,
                        trn!(
                            "Captured items saved. Skipped {n} duplicate.",
                            "Captured items saved. Skipped {n} duplicates.",
                            skipped
                        ),
                    );
                }
            }
            saved
        });

    let app = ui.app();
    app.set_capture_supported(true);
    app.set_file_picker_supported(true);
    app.set_all_tabs_scan_supported(cfg!(windows));

    let weak = ui.as_weak();
    app.on_scan_resources(move |all_tabs| {
        let Some(ui) = weak.upgrade() else { return };
        let app = ui.app();
        if app.get_busy() {
            return;
        }
        app.set_busy(true);
        ui.notify(Tone::Info, tr!("Looking for open items…"));
        let started = background(
            &ui,
            "capture-scan",
            move || platform::scan(all_tabs),
            |ui, scan| {
                let app = ui.app();
                app.set_busy(false);
                app.set_capture_rows(model(
                    scan.found
                        .into_iter()
                        .map(|found| CaptureRow {
                            kind_index: found.kind.index(),
                            name: found.name.into(),
                            target: found.target.into(),
                            description: "".into(),
                            icon: Image::default(),
                            ..Default::default()
                        })
                        .collect(),
                ));
                refresh_found(&ui);
                if scan.notes.is_empty() {
                    ui.notify(Tone::Info, "");
                } else {
                    ui.notify(Tone::Error, scan.notes.join(" · "));
                }
                icons::fill(&ui);
            },
        );
        if let Err(error) = started {
            app.set_busy(false);
            ui.notify(Tone::Error, tr!("Could not start capture: {0}", error));
        }
    });

    let weak = ui.as_weak();
    app.on_pick_path(move |purpose| {
        let Some(ui) = weak.upgrade() else { return };
        if ui.app().get_busy() {
            return;
        }
        ui.app().set_busy(true);
        platform::pick_path(&ui, purpose == 2, move |ui, result| {
            let app = ui.app();
            app.set_busy(false);
            match result {
                Ok(Some(path)) => app.set_draft_target(path.into()),
                Ok(None) => {}
                Err(error) => ui.notify(
                    Tone::Error,
                    tr!("Could not open the file picker: {0}", error),
                ),
            }
        });
    });
}
