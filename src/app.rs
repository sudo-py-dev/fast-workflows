use crate::i18n::tr;
use crate::icons;
use crate::settings::Settings;
use crate::store::{Kind, Launch, Repository, Result, Store, Workspace, new_id};
use crate::{
    App, MainWindow, PickerRow, ResourceRow, WorkspaceCard, apps_page, capture_flow, launch,
    opening, settings_page,
};
use slint::{ComponentHandle, Image, ModelRc, VecModel};
use std::{cell::RefCell, path::PathBuf, rc::Rc};

pub(crate) struct Session {
    pub(crate) repository: Repository,
    pub(crate) store: Store,
    pub(crate) selected: Option<usize>,
    /// Text that filters the workspace list on the home screen.
    pub(crate) query: String,
    pub(crate) settings: Settings,
    /// Where settings are saved. Tests and previews leave it unset.
    pub(crate) settings_path: Option<PathBuf>,
}

impl Session {
    pub(crate) fn new(repository: Repository, store: Store) -> Self {
        let selected = (!store.workspaces.is_empty()).then_some(0);
        Self {
            repository,
            store,
            selected,
            query: String::new(),
            settings: Settings::default(),
            settings_path: None,
        }
    }

    pub(crate) fn refresh(&self, ui: &MainWindow) {
        let app = ui.app();
        let workspace = self.selected.map(|index| &self.store.workspaces[index]);
        let resources = workspace
            .into_iter()
            .flat_map(|workspace| &workspace.items)
            .map(|member| {
                let item = &self.store.items[&member.item_id];
                ResourceRow {
                    kind_index: item.kind.index(),
                    icon: Image::default(),
                    name: member.name.as_deref().unwrap_or(&item.name).into(),
                    target: item.target.as_str().into(),
                    checked: true,
                    handler_available: item.kind != Kind::Program,
                    handler: member
                        .launch
                        .as_ref()
                        .and_then(|launch| {
                            if item.kind == Kind::Link {
                                launch.browser.as_deref()
                            } else {
                                launch.open_with.as_deref()
                            }
                        })
                        .unwrap_or("")
                        .into(),
                    description: member.description.as_deref().unwrap_or("").into(),
                }
            })
            .collect::<Vec<_>>();
        self.refresh_workspace_list(ui);
        app.set_workspace_names(model(
            self.store
                .workspaces
                .iter()
                .map(|workspace| workspace.name.as_str().into())
                .collect(),
        ));
        app.set_selected(self.selected.map_or(-1, |index| index as i32));
        app.set_description(
            workspace
                .and_then(|workspace| workspace.description.as_deref())
                .unwrap_or("")
                .into(),
        );
        app.set_launch_count(resources.len() as i32);
        app.set_resources(model(resources));
        capture_flow::refresh_duplicates(ui, workspace, &self.store);
        app.set_workspace_name(
            workspace
                .map(|workspace| workspace.name.as_str())
                .unwrap_or("")
                .into(),
        );
        icons::fill(ui);
    }

    fn refresh_workspace_list(&self, ui: &MainWindow) {
        let app = ui.app();
        let query = self.query.trim().to_lowercase();
        let matches = |workspace: &Workspace| {
            query.is_empty()
                || [
                    Some(workspace.name.as_str()),
                    workspace.description.as_deref(),
                ]
                .into_iter()
                .flatten()
                .any(|text| text.to_lowercase().contains(&query))
        };
        app.set_workspace_total(self.store.workspaces.len() as i32);
        app.set_workspaces(model(
            self.store
                .workspaces
                .iter()
                .enumerate()
                .filter(|(_, workspace)| matches(workspace))
                .map(|(index, workspace)| WorkspaceCard {
                    index: index as i32,
                    item_count: workspace.items.len() as i32,
                    description: workspace.description.as_deref().unwrap_or("").into(),
                    name: workspace.name.as_str().into(),
                    monogram: workspace
                        .name
                        .chars()
                        .find(|char| char.is_alphanumeric())
                        .map(|char| char.to_uppercase().collect::<String>())
                        .unwrap_or_default()
                        .into(),
                    last_opened: crate::i18n::last_opened(workspace.last_opened_at.as_deref())
                        .into(),
                })
                .collect(),
        ));
    }

    pub(crate) fn change(
        &mut self,
        ui: &MainWindow,
        message: &str,
        edit: impl FnOnce(&mut Store, Option<usize>) -> Result<Option<usize>>,
    ) -> bool {
        let mut draft = self.store.clone();
        let result = edit(&mut draft, self.selected)
            .and_then(|selected| self.repository.save(&draft).map(|()| selected));
        match result {
            Ok(selected) => {
                self.store = draft;
                self.selected = selected;
                self.refresh(ui);
                ui.notify(Tone::Success, message);
                true
            }
            Err(error) => {
                ui.notify(Tone::Error, error.to_string());
                false
            }
        }
    }
}

/// How the status bar presents a message. Matches `status-tone` in the UI.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Tone {
    /// Progress or neutral information. Stays until the next message.
    Info = 0,
    /// A completed action. The UI dismisses it after a few seconds.
    Success = 1,
    /// Something failed. Stays until dismissed or replaced.
    Error = 2,
}

pub(crate) trait AppState {
    fn app(&self) -> App<'_>;

    /// Shows a status message, replacing the previous one and its launch results.
    fn notify(&self, tone: Tone, text: impl Into<slint::SharedString>);
}

impl AppState for MainWindow {
    fn app(&self) -> App<'_> {
        self.global::<App>()
    }

    fn notify(&self, tone: Tone, text: impl Into<slint::SharedString>) {
        let app = self.app();
        app.set_launch_results(ModelRc::default());
        app.set_showing_results(false);
        app.set_status_tone(tone as i32);
        app.set_status(text.into());
    }
}

/// Runs `job` on a named worker thread, then `done` with its result on the UI thread.
pub(crate) fn background<T: Send + 'static>(
    ui: &MainWindow,
    name: &str,
    job: impl FnOnce() -> T + Send + 'static,
    done: impl FnOnce(MainWindow, T) + Send + 'static,
) -> std::io::Result<()> {
    let weak = ui.as_weak();
    std::thread::Builder::new()
        .name(name.to_owned())
        .spawn(move || {
            let value = job();
            let _ = weak.upgrade_in_event_loop(move |ui| done(ui, value));
        })
        .map(drop)
}

pub(crate) fn model<T: Clone + 'static>(rows: Vec<T>) -> ModelRc<T> {
    ModelRc::new(VecModel::from(rows))
}

pub(crate) fn selected(index: Option<usize>) -> Result<usize> {
    index.ok_or_else(|| tr!("Select a workspace first.").into())
}

pub(crate) fn name(input: &str) -> Result<String> {
    let name = input.trim();
    if name.is_empty() || name.chars().any(char::is_control) {
        return Err(tr!("Enter a name without control characters.").into());
    }
    Ok(name.to_owned())
}

pub(crate) fn optional_description(description: &str) -> Result<Option<String>> {
    if description.encode_utf16().count() > 500
        || description
            .chars()
            .any(|c| c.is_control() && !matches!(c, '\n' | '\r' | '\t'))
    {
        return Err(tr!("Enter a description of up to 500 characters.").into());
    }
    Ok((!description.trim().is_empty()).then(|| description.to_owned()))
}

pub(crate) fn connect(ui: &MainWindow, state: Rc<RefCell<Session>>) {
    connect_workspace_callbacks(ui, &state);
    connect_resource_callbacks(ui, &state);
    capture_flow::connect(ui, state.clone());
    settings_page::connect(ui, state.clone());
    crate::update_flow::connect(ui, &state.borrow().repository);
    apps_page::connect(ui, state.clone());
    opening::connect(ui, state);
}

fn connect_workspace_callbacks(ui: &MainWindow, state: &Rc<RefCell<Session>>) {
    let weak = ui.as_weak();
    let session = state.clone();
    ui.app().on_select_workspace(move |index| {
        let Some(ui) = weak.upgrade() else { return };
        let mut state = session.borrow_mut();
        if let Ok(index) = usize::try_from(index)
            && index < state.store.workspaces.len()
        {
            state.selected = Some(index);
            ui.app().set_launch_panel(false);
            state.refresh(&ui);
            ui.app().invoke_reset_details();
            ui.notify(Tone::Info, "");
        }
    });

    let weak = ui.as_weak();
    let session = state.clone();
    ui.app().on_filter_workspaces(move |query| {
        let Some(ui) = weak.upgrade() else { return };
        let mut state = session.borrow_mut();
        state.query = query.to_string();
        state.refresh_workspace_list(&ui);
    });

    let weak = ui.as_weak();
    let session = state.clone();
    ui.app().on_create_workspace(move |input| {
        let Some(ui) = weak.upgrade() else {
            return false;
        };
        let mut session = session.borrow_mut();
        let saved = session.change(&ui, &tr!("Workspace saved."), |draft, _| {
            Ok(Some(draft.create_workspace(name(&input)?)))
        });
        if saved && !session.query.is_empty() {
            session.query.clear();
            ui.app().set_workspace_query("".into());
            session.refresh_workspace_list(&ui);
        }
        saved
    });

    let weak = ui.as_weak();
    let session = state.clone();
    ui.app().on_save_details(move |input, description| {
        let Some(ui) = weak.upgrade() else {
            return false;
        };
        session
            .borrow_mut()
            .change(&ui, &tr!("Workspace details saved."), |draft, current| {
                let index = selected(current)?;
                let workspace = &mut draft.workspaces[index];
                workspace.name = name(&input)?;
                workspace.description = optional_description(&description)?;
                Ok(current)
            })
    });

    let weak = ui.as_weak();
    let session = state.clone();
    ui.app().on_create_shortcut(move || {
        let Some(ui) = weak.upgrade() else { return };
        let Some(workspace) = ({
            let state = session.borrow();
            state
                .selected
                .and_then(|index| state.store.workspaces.get(index))
                .map(|workspace| (workspace.id.clone(), workspace.name.clone()))
        }) else {
            return;
        };
        ui.app().set_busy(true);
        let started = background(
            &ui,
            "workspace-shortcut",
            move || crate::shortcut::create(&workspace.0, &workspace.1),
            |ui, result| {
                ui.app().set_busy(false);
                match result {
                    Ok(path) => ui.notify(
                        Tone::Info,
                        tr!("Desktop shortcut created: {0}", path.display()),
                    ),
                    Err(error) => ui.notify(
                        Tone::Error,
                        tr!("Could not create the desktop shortcut: {0}", error),
                    ),
                }
            },
        );
        if let Err(error) = started {
            ui.app().set_busy(false);
            ui.notify(
                Tone::Error,
                tr!("Could not create the desktop shortcut: {0}", error),
            );
        }
    });

    let weak = ui.as_weak();
    let session = state.clone();
    ui.app().on_delete_workspace(move || {
        let Some(ui) = weak.upgrade() else {
            return false;
        };
        session
            .borrow_mut()
            .change(&ui, &tr!("Workspace deleted."), |draft, current| {
                let index = selected(current)?;
                draft.workspaces.remove(index);
                draft.remove_unused_items();
                Ok(draft
                    .workspaces
                    .len()
                    .checked_sub(1)
                    .map(|last| index.min(last)))
            })
    });
}

fn connect_resource_callbacks(ui: &MainWindow, state: &Rc<RefCell<Session>>) {
    let weak = ui.as_weak();
    let session = state.clone();
    ui.app().on_add_resource(move |index, input, target| {
        let Some(ui) = weak.upgrade() else {
            return false;
        };
        session
            .borrow_mut()
            .change(&ui, &tr!("Resource saved."), |draft, current| {
                let workspace = selected(current)?;
                let kind = Kind::from_index(index).ok_or_else(|| tr!("Select a resource type."))?;
                launch::validate_target(kind, &target)?;
                let derived_name = if input.trim().is_empty() {
                    match kind {
                        Kind::Link => url::Url::parse(&target)?
                            .host_str()
                            .unwrap_or(&target)
                            .to_owned(),
                        _ => std::path::Path::new(target.as_str())
                            .file_name()
                            .and_then(|leaf| leaf.to_str())
                            .unwrap_or(&target)
                            .to_owned(),
                    }
                } else {
                    name(&input)?
                };
                draft.add_item(workspace, kind, &derived_name, &target);
                Ok(current)
            })
    });

    let weak = ui.as_weak();
    let session = state.clone();
    ui.app().on_filter_picker(move |query| {
        let Some(ui) = weak.upgrade() else { return };
        let state = session.borrow();
        let Some(destination) = state.selected else {
            return;
        };
        let query = query.trim().to_lowercase();
        let destination_items = &state.store.workspaces[destination].items;
        let mut rows = Vec::new();
        for (workspace_index, workspace) in state.store.workspaces.iter().enumerate() {
            if workspace_index == destination {
                continue;
            }
            for (member_index, member) in workspace.items.iter().enumerate() {
                let item = &state.store.items[&member.item_id];
                let name = member.name.as_deref().unwrap_or(&item.name);
                if ![name, &item.target, &workspace.name]
                    .iter()
                    .any(|field| field.to_lowercase().contains(&query))
                {
                    continue;
                }
                rows.push(PickerRow {
                    kind_index: item.kind.index(),
                    icon: Image::default(),
                    workspace_index: workspace_index as i32,
                    member_index: member_index as i32,
                    workspace: workspace.name.as_str().into(),
                    name: name.into(),
                    target: item.target.as_str().into(),
                    duplicate: destination_items
                        .iter()
                        .any(|entry| entry.item_id == member.item_id),
                });
            }
        }
        ui.app().set_picker_rows(model(rows));
        icons::fill(&ui);
    });

    let weak = ui.as_weak();
    let session = state.clone();
    ui.app()
        .on_copy_resource(move |source, index, allow_duplicate| {
            let Some(ui) = weak.upgrade() else {
                return false;
            };
            session
                .borrow_mut()
                .change(&ui, &tr!("Item copied."), |draft, current| {
                    let destination = selected(current)?;
                    let source = usize::try_from(source)?;
                    if source == destination {
                        return Err(tr!("Choose an item from another workspace.").into());
                    }
                    let index = usize::try_from(index)?;
                    let mut member = draft
                        .workspaces
                        .get(source)
                        .and_then(|workspace| workspace.items.get(index))
                        .cloned()
                        .ok_or_else(|| tr!("The source item no longer exists."))?;
                    let items = &mut draft.workspaces[destination].items;
                    if !allow_duplicate && items.iter().any(|entry| entry.item_id == member.item_id)
                    {
                        return Err(tr!("This item is already in the workspace.").into());
                    }
                    member.id = Some(new_id());
                    items.push(member);
                    Ok(current)
                })
        });

    let weak = ui.as_weak();
    let session = state.clone();
    ui.app()
        .on_edit_resource(move |index, input, target, description, handler| {
            let Some(ui) = weak.upgrade() else {
                return false;
            };
            session
                .borrow_mut()
                .change(&ui, &tr!("Item saved."), |draft, current| {
                    let workspace = selected(current)?;
                    let index = usize::try_from(index)?;
                    let member = draft.workspaces[workspace]
                        .items
                        .get(index)
                        .ok_or_else(|| tr!("Item no longer exists."))?;
                    let item = &draft.items[&member.item_id];
                    let kind = item.kind;
                    let target_changed = target != item.target;
                    if target_changed {
                        launch::validate_target(kind, &target)?;
                    }
                    let member_name = if input.trim().is_empty() {
                        None
                    } else {
                        Some(name(&input)?)
                    };
                    let handler = handler.trim();
                    let preference = if handler.is_empty() {
                        None
                    } else {
                        if kind == Kind::Program {
                            return Err(tr!("Programs cannot use an alternate handler.").into());
                        }
                        launch::validate_handler(handler)?;
                        Some(if kind == Kind::Link {
                            Launch {
                                browser: Some(handler.to_owned()),
                                open_with: None,
                            }
                        } else {
                            Launch {
                                browser: None,
                                open_with: Some(handler.to_owned()),
                            }
                        })
                    };
                    let description = optional_description(&description)?;
                    let item_id = if target_changed {
                        let catalog_name = member_name.as_deref().unwrap_or(&item.name).to_owned();
                        draft.catalog_item_id(kind, &catalog_name, &target)
                    } else {
                        member.item_id.clone()
                    };
                    let member = &mut draft.workspaces[workspace].items[index];
                    member.item_id = item_id;
                    member.name = member_name;
                    member.launch = preference;
                    member.description = description;
                    if target_changed {
                        draft.remove_unused_items();
                    }
                    Ok(current)
                })
        });

    let weak = ui.as_weak();
    let session = state.clone();
    ui.app().on_move_resource(move |from, to| {
        let Some(ui) = weak.upgrade() else { return };
        session
            .borrow_mut()
            .change(&ui, &tr!("Item moved."), |draft, current| {
                let items = &mut draft.workspaces[selected(current)?].items;
                let from = usize::try_from(from)?;
                let to = usize::try_from(to)?;
                if from >= items.len() || to >= items.len() {
                    return Err(tr!("Item position is no longer available.").into());
                }
                let item = items.remove(from);
                items.insert(to, item);
                Ok(current)
            });
    });

    let weak = ui.as_weak();
    let session = state.clone();
    ui.app().on_remove_resource(move |index| {
        let Some(ui) = weak.upgrade() else { return };
        session
            .borrow_mut()
            .change(&ui, &tr!("Resource removed."), |draft, current| {
                let workspace = &mut draft.workspaces[selected(current)?];
                let index = usize::try_from(index)?;
                if index >= workspace.items.len() {
                    return Err(tr!("Resource no longer exists.").into());
                }
                workspace.items.remove(index);
                draft.remove_unused_items();
                Ok(current)
            });
    });
}
