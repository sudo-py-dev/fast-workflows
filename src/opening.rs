use crate::app::{AppState, Session, Tone, background, model, selected};
use crate::i18n::tr;
use crate::store::{Item, Kind, Launch};
use crate::{LaunchResultRow, MainWindow, OpenProgramRow, icons, launch, platform};
use slint::{ComponentHandle, Image, Model};
use std::collections::HashSet;
use std::{cell::RefCell, rc::Rc};

pub(crate) fn connect(ui: &MainWindow, state: Rc<RefCell<Session>>) {
    let weak = ui.as_weak();
    ui.app().on_reset_launch_choices(move || {
        let Some(ui) = weak.upgrade() else { return };
        check_all(&ui, true);
    });

    let weak = ui.as_weak();
    ui.app().on_select_all_resources(move |checked| {
        let Some(ui) = weak.upgrade() else { return };
        check_all(&ui, checked);
    });

    let weak = ui.as_weak();
    ui.app().on_toggle_resource(move |index, checked| {
        let Some(ui) = weak.upgrade() else { return };
        let Ok(index) = usize::try_from(index) else {
            return;
        };
        let model = ui.app().get_resources();
        if let Some(mut row) = model.row_data(index) {
            row.checked = checked;
            model.set_row_data(index, row);
        }
        count_checked(&ui);
    });

    let weak = ui.as_weak();
    let session = state.clone();
    ui.app().on_launch_finished(move |status, opened_at| {
        let Some(ui) = weak.upgrade() else { return };
        ui.app().set_busy(false);
        if opened_at.is_empty() {
            ui.notify(Tone::Error, status);
            return;
        }
        let mut state = session.borrow_mut();
        let saved = state.change(&ui, &status, |draft, current| {
            draft.workspaces[selected(current)?].last_opened_at = Some(opened_at.to_string());
            Ok(current)
        });
        if !saved {
            let reason = ui.app().get_status();
            ui.notify(
                Tone::Error,
                tr!("{0} Could not save the launch time: {1}", status, reason),
            );
        }
    });

    let pending = Rc::new(RefCell::new(Vec::<LaunchRequest>::new()));
    let weak = ui.as_weak();
    let staged = pending.clone();
    ui.app().on_review_open_programs(move |rows| {
        let Some(ui) = weak.upgrade() else { return };
        let requests = std::mem::take(&mut *staged.borrow_mut());
        // Unavailable items are reported with the results. Items already open are skipped.
        // Neither case opens a confirmation screen.
        let mut blocked = Vec::new();
        let mut skip = HashSet::new();
        for row in rows.iter() {
            let Ok(index) = usize::try_from(row.index) else {
                continue;
            };
            skip.insert(index);
            if row.blocked {
                blocked.push(LaunchResultRow {
                    ok: false,
                    member_index: requests
                        .get(index)
                        .map_or(-1, |request| request.member_index),
                    name: row.name,
                    target: row.target,
                    message: row.detail,
                });
            }
        }
        let launchable = requests
            .into_iter()
            .enumerate()
            .filter(|(index, _)| !skip.contains(index))
            .map(|(_, request)| request)
            .collect::<Vec<_>>();
        if launchable.is_empty() {
            ui.app().set_busy(false);
            if blocked.is_empty() {
                ui.notify(Tone::Info, tr!("These items are already open."));
                return;
            }
            show_blocked(&ui, blocked);
            return;
        }
        start_launch(&ui, launchable, blocked);
    });

    let weak = ui.as_weak();
    ui.app().on_toggle_open_program(move |index, checked| {
        let Some(ui) = weak.upgrade() else { return };
        let Ok(index) = usize::try_from(index) else {
            return;
        };
        let rows = ui.app().get_open_programs();
        if let Some(mut row) = rows.row_data(index)
            && !row.blocked
        {
            row.checked = checked;
            rows.set_row_data(index, row);
        }
    });

    let weak = ui.as_weak();
    let staged = pending.clone();
    ui.app().on_finish_open_program_review(move |proceed| {
        let Some(ui) = weak.upgrade() else { return };
        if !ui.app().get_open_program_panel() {
            return;
        }
        ui.app().set_open_program_panel(false);
        let requests = std::mem::take(&mut *staged.borrow_mut());
        if proceed {
            let skipped: std::collections::HashSet<_> = ui
                .app()
                .get_open_programs()
                .iter()
                .filter(|row| row.blocked || !row.checked)
                .filter_map(|row| usize::try_from(row.index).ok())
                .collect();
            start_launch(
                &ui,
                requests
                    .into_iter()
                    .enumerate()
                    .filter_map(|(index, request)| (!skipped.contains(&index)).then_some(request))
                    .collect(),
                Vec::new(),
            );
        }
    });

    let weak = ui.as_weak();
    ui.app().on_launch_resources(move |index| {
        let Some(ui) = weak.upgrade() else { return };
        let state = state.borrow();
        if state.selected.is_none() {
            return;
        }
        let requests = launch_requests(&state, index, &ui.app().get_resources());
        if ui.app().get_busy() {
            return;
        }
        if requests.is_empty() {
            ui.notify(Tone::Error, tr!("Select at least one item to launch."));
            return;
        }
        ui.app().set_launch_panel(false);
        ui.app().set_busy(true);
        ui.notify(Tone::Info, tr!("Checking selected items…"));
        *pending.borrow_mut() = requests.clone();
        let check_open_items = state.settings.check_open_items;
        let started = background(
            &ui,
            "workspace-open-check",
            move || {
                let findings = check_launch_requests(&requests, check_open_items);
                (requests, findings)
            },
            |ui, (requests, findings)| {
                let rows = findings
                    .into_iter()
                    .map(|(index, blocked, detail)| {
                        let request = &requests[index as usize];
                        OpenProgramRow {
                            index,
                            kind_index: request.item.kind.index(),
                            icon: Image::default(),
                            name: request.name.as_str().into(),
                            target: request.item.target.as_str().into(),
                            checked: false,
                            blocked,
                            detail: detail.into(),
                        }
                    })
                    .collect();
                ui.app().invoke_review_open_programs(model(rows));
                icons::fill(&ui);
            },
        );
        if let Err(error) = started {
            pending.borrow_mut().clear();
            ui.app().set_busy(false);
            ui.notify(
                Tone::Error,
                tr!("Could not check selected items: {0}", error),
            );
        }
    });
}

fn launch_requests(
    state: &Session,
    index: i32,
    choices: &slint::ModelRc<crate::ResourceRow>,
) -> Vec<LaunchRequest> {
    let Some(workspace) = state
        .selected
        .and_then(|index| state.store.workspaces.get(index))
    else {
        return Vec::new();
    };
    workspace
        .items
        .iter()
        .enumerate()
        .filter(|(position, _)| match usize::try_from(index) {
            Ok(explicit) => explicit == *position,
            Err(_) => choices.row_data(*position).is_some_and(|row| row.checked),
        })
        .map(|(position, member)| {
            let item = state.store.items[&member.item_id].clone();
            let name = member.name.clone().unwrap_or_else(|| item.name.clone());
            LaunchRequest {
                member_index: position as i32,
                item,
                name,
                preference: member.launch.clone(),
            }
        })
        .collect()
}

fn check_launch_requests(
    requests: &[LaunchRequest],
    check_open_items: bool,
) -> Vec<(i32, bool, String)> {
    let mut findings = Vec::new();
    let mut candidates = Vec::new();
    for (index, request) in requests.iter().enumerate() {
        match launch::preflight(&request.item, request.preference.as_ref()) {
            Ok(_) => {
                candidates.push((index as i32, request.item.kind, request.item.target.clone()))
            }
            Err(error) => findings.push((index as i32, true, error.to_string())),
        }
    }
    if check_open_items {
        let kinds: Vec<Kind> = candidates.iter().map(|(_, kind, _)| *kind).collect();
        let open = platform::open_now(&kinds);
        findings.extend(
            observed_resource_indices(&candidates, &open, cfg!(windows))
                .into_iter()
                .map(|index| (index, false, tr!("Already open"))),
        );
    }
    findings.sort_by_key(|(index, _, _)| *index);
    findings
}

/// Checks or clears every item in the launch list.
fn check_all(ui: &MainWindow, checked: bool) {
    let rows = ui.app().get_resources();
    for index in 0..rows.row_count() {
        if let Some(mut row) = rows.row_data(index)
            && row.checked != checked
        {
            row.checked = checked;
            rows.set_row_data(index, row);
        }
    }
    count_checked(ui);
}

/// Updates how many items the launch button will open.
pub(crate) fn count_checked(ui: &MainWindow) {
    let count = ui
        .app()
        .get_resources()
        .iter()
        .filter(|row| row.checked)
        .count();
    ui.app().set_launch_count(count as i32);
}

#[derive(Clone)]
struct LaunchRequest {
    member_index: i32,
    item: Item,
    name: String,
    preference: Option<Launch>,
}

/// Indices of candidates whose kind and target are open now. Windows paths compare
/// case-insensitively and ignore separator style and a trailing separator.
pub(crate) fn observed_resource_indices(
    candidates: &[(i32, Kind, String)],
    open: &platform::OpenNow,
    windows: bool,
) -> Vec<i32> {
    let path_key = |path: &str| {
        if windows {
            path.replace('/', "\\")
                .trim_end_matches('\\')
                .to_lowercase()
        } else {
            path.to_owned()
        }
    };
    let programs: HashSet<_> = open.programs.iter().map(|path| path_key(path)).collect();
    let folders: HashSet<_> = open.folders.iter().map(|path| path_key(path)).collect();
    let links: HashSet<_> = open.links.iter().map(String::as_str).collect();
    candidates
        .iter()
        .filter_map(|(index, kind, target)| {
            let open = match kind {
                Kind::Program => programs.contains(&path_key(target)),
                Kind::Folder => folders.contains(&path_key(target)),
                Kind::Link => links.contains(target.as_str()),
                Kind::File => false,
            };
            open.then_some(*index)
        })
        .collect()
}

fn show_blocked(ui: &MainWindow, blocked: Vec<LaunchResultRow>) {
    ui.notify(Tone::Error, tr!("Could not open the selected items."));
    ui.app().set_launch_results(model(blocked));
    ui.app().set_showing_results(true);
}

fn start_launch(ui: &MainWindow, requests: Vec<LaunchRequest>, blocked: Vec<LaunchResultRow>) {
    if requests.is_empty() {
        ui.app().set_busy(false);
        if blocked.is_empty() {
            ui.notify(Tone::Info, tr!("No open requests were sent."));
        } else {
            show_blocked(ui, blocked);
        }
        return;
    }
    ui.app().set_busy(true);
    ui.notify(Tone::Info, tr!("Sending open requests…"));
    let started = background(
        ui,
        "workspace-launch",
        move || {
            requests
                .into_iter()
                .map(|request| {
                    let result = launch::launch(&request.item, request.preference.as_ref());
                    LaunchResultRow {
                        ok: result.is_ok(),
                        member_index: request.member_index,
                        message: match result {
                            Ok(()) => tr!("Open request sent"),
                            Err(error) => error.to_string(),
                        }
                        .into(),
                        name: request.name.into(),
                        target: request.item.target.into(),
                    }
                })
                .collect::<Vec<_>>()
        },
        move |ui, mut results| {
            results.extend(blocked);
            let total = results.len();
            let sent = results.iter().filter(|row| row.ok).count();
            let opened_at = if sent > 0 {
                jiff::Timestamp::now().to_string().into()
            } else {
                "".into()
            };
            // Finishing replaces the status, so the new results are set afterwards.
            ui.app().invoke_launch_finished(
                tr!("Sent {0} of {1} open requests.", sent, total).into(),
                opened_at,
            );
            if sent < total {
                ui.app().set_status_tone(Tone::Error as i32);
            }
            ui.app().set_launch_results(model(results));
            ui.app().set_showing_results(sent == 0);
        },
    );
    if let Err(error) = started {
        ui.app().set_busy(false);
        ui.notify(
            Tone::Error,
            tr!("Could not start opening resources: {0}", error),
        );
    }
}
