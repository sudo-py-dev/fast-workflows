use super::*;
use crate::app::AppState;
use crate::app::model;
use crate::opening::observed_resource_indices;
use crate::store::Kind;
use slint::Model;

use std::sync::{Mutex, MutexGuard};

static LANGUAGE_LOCK: Mutex<()> = Mutex::new(());

/// The bundled translation is process-wide, so tests that build a window run one at a time
/// and start in English. Without this, a test that switches to Hebrew can change the text
/// another test is asserting on.
fn english_only() -> MutexGuard<'static, ()> {
    let guard = LANGUAGE_LOCK
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let _ = slint::select_bundled_translation("");
    guard
}

#[test]
fn ready_updates_wait_until_home_is_idle_and_can_be_dismissed() {
    let _english = english_only();
    use i_slint_backend_testing::ElementHandle;
    use slint::platform::PointerEventButton;

    i_slint_backend_testing::init_no_event_loop();
    let ui = MainWindow::new().unwrap();
    settings_page::apply(
        &ui,
        &Settings {
            language: "en".into(),
            ..Settings::default()
        },
    );
    ui.window().set_size(slint::LogicalSize::new(760.0, 540.0));
    ui.show().unwrap();
    let app = ui.app();
    app.set_settings(true);
    app.set_update_version("9.8.7".into());
    app.set_update_pending(true);
    app.set_update_phase(UpdatePhase::Ready);
    let later = || ElementHandle::find_by_accessible_label(&ui, "Later").next();
    assert!(later().is_none());
    app.set_settings(false);
    i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_millis(20));
    later().unwrap().mock_single_click(PointerEventButton::Left);
    assert!(!app.get_update_pending());
    assert!(!app.get_update_panel());
    assert_eq!(app.get_update_phase(), UpdatePhase::Ready);
}

#[test]
fn all_blocked_launch_shows_failures_and_opens_the_matching_editor() {
    let _english = english_only();
    use i_slint_backend_testing::ElementHandle;
    use std::time::Duration;

    i_slint_backend_testing::init_integration_test_with_system_time();
    let directory = tempfile::tempdir().unwrap();
    let (repository, store) = Repository::open(directory.path().join("store.json"), None).unwrap();
    let ui = MainWindow::new().unwrap();
    let state = Rc::new(RefCell::new(Session::new(repository, store)));
    state.borrow().refresh(&ui);
    connect(&ui, state.clone());
    ui.show().unwrap();

    let app = ui.app();
    assert!(app.invoke_create_workspace("Workspace".into()));
    assert!(app.invoke_add_resource(0, "Other item".into(), "https://example.com".into()));
    let missing = directory.path().join("missing.txt");
    assert!(app.invoke_add_resource(1, "Missing file".into(), missing.to_str().unwrap().into()));
    app.invoke_launch_resources(1);

    let completion = slint::Timer::default();
    let weak = ui.as_weak();
    completion.start(
        slint::TimerMode::Repeated,
        Duration::from_millis(5),
        move || {
            if let Some(ui) = weak.upgrade()
                && !ui.app().get_busy()
            {
                slint::quit_event_loop().unwrap();
            }
        },
    );
    slint::Timer::single_shot(Duration::from_secs(5), || slint::quit_event_loop().unwrap());
    slint::run_event_loop().unwrap();
    drop(completion);

    assert!(!app.get_busy());
    assert!(app.get_showing_results());
    assert_eq!(app.get_launch_results().row_count(), 1);
    let result = app.get_launch_results().row_data(0).unwrap();
    assert_eq!(result.name, "Missing file");
    assert!(!result.message.is_empty());
    assert_eq!(result.member_index, 1);
    ElementHandle::find_by_accessible_label(&ui, "Edit Missing file")
        .next()
        .unwrap()
        .invoke_accessible_default_action();
    assert_eq!(app.get_page(), Page::Details);
    assert_eq!(app.get_editing_item(), 1);
    assert_eq!(app.get_draft_target(), missing.to_str().unwrap());
    let replacement = directory.path().join("replacement.txt");
    std::fs::write(&replacement, "Test document").unwrap();
    #[cfg(target_os = "macos")]
    let replacement = replacement.canonicalize().unwrap();
    assert!(app.invoke_edit_resource(
        app.get_editing_item(),
        result.name,
        replacement.to_str().unwrap().into(),
        "".into(),
        "".into(),
    ));
    let row = app.get_resources().row_data(1).unwrap();
    assert_eq!(row.target, replacement.to_str().unwrap());
    let state = state.borrow();
    let member = &state.store.workspaces[0].items[1];
    assert!(
        crate::launch::preflight(&state.store.items[&member.item_id], member.launch.as_ref())
            .is_ok()
    );
}

#[test]
fn confirms_already_open_resources_by_kind_and_full_path() {
    let _english = english_only();
    let candidates = vec![
        (0, Kind::Program, "C:/Tools/a.exe".into()),
        (2, Kind::Program, "D:/Tools/a.exe".into()),
        (3, Kind::Folder, "C:/Tools/".into()),
        (4, Kind::File, "C:/Tools".into()),
    ];
    let open = crate::platform::OpenNow {
        programs: vec![r"c:\tools\A.exe".into()],
        folders: vec![r"C:\tools".into()],
        links: vec!["https://example.com/".into()],
    };
    assert_eq!(
        observed_resource_indices(&candidates, &open, true),
        vec![0, 3]
    );
}

#[test]
fn workspace_callbacks_keep_selection_and_storage_in_sync() {
    let _english = english_only();
    i_slint_backend_testing::init_no_event_loop();
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("store.json");
    let (repository, store) = Repository::open(path.clone(), None).unwrap();
    let ui = MainWindow::new().unwrap();
    let state = Rc::new(RefCell::new(Session::new(repository, store)));
    state.borrow().refresh(&ui);
    connect(&ui, state.clone());
    let app = ui.app();

    assert!(app.invoke_create_workspace("First".into()));
    assert!(app.invoke_add_resource(0, "Example".into(), "https://example.com".into()));
    assert!(app.invoke_create_workspace("Second".into()));
    assert_eq!(app.get_selected(), 1);
    assert_eq!(app.get_resources().row_count(), 0);

    app.set_capture_rows(model(vec![CaptureRow {
        kind_index: 0,
        name: "Captured example".into(),
        target: "https://example.net".into(),
        description: "".into(),
        ..Default::default()
    }]));
    app.invoke_stage_capture(0);
    app.invoke_stage_capture(0);
    assert_eq!(app.get_staged_capture().row_count(), 1);
    assert_eq!(app.get_capture_new_count(), 1);
    assert!(app.get_capture_rows().row_data(0).unwrap().staged);
    assert_eq!(app.get_resources().row_count(), 0);
    app.invoke_unstage_capture(0);
    assert_eq!(app.get_staged_capture().row_count(), 0);
    assert_eq!(app.get_capture_new_count(), 0);
    assert!(!app.get_capture_rows().row_data(0).unwrap().staged);
    app.invoke_stage_capture(0);
    assert!(!app.invoke_save_capture(false, "  ".into()));
    assert_eq!(app.get_staged_capture().row_count(), 1);
    assert_eq!(app.get_resources().row_count(), 0);
    assert!(app.invoke_edit_staged_capture(0, "Staged site".into(), "Capture notes".into()));
    assert!(app.invoke_save_capture(false, "".into()));
    assert_eq!(
        app.get_resources().row_data(0).unwrap().description,
        "Capture notes"
    );
    app.invoke_stage_capture(0);
    assert!(app.get_staged_capture().row_data(0).unwrap().duplicate);
    assert_eq!(app.get_capture_new_count(), 0);
    app.invoke_select_workspace(0);
    assert!(!app.get_staged_capture().row_data(0).unwrap().duplicate);
    assert_eq!(app.get_capture_new_count(), 1);
    app.invoke_select_workspace(1);
    assert_eq!(app.get_capture_new_count(), 0);
    assert!(!app.invoke_save_capture(false, "".into()));
    assert!(app.invoke_save_capture(true, "".into()));
    assert_eq!(app.get_resources().row_count(), 2);
    app.invoke_remove_resource(1);
    app.invoke_remove_resource(0);
    app.invoke_select_workspace(0);
    assert_eq!(app.get_resources().row_count(), 1);
    assert!(!app.invoke_add_resource(0, "Invalid".into(), "file:///temp".into()));
    assert_eq!(app.get_resources().row_count(), 1);
    app.set_launch_panel(true);
    app.invoke_toggle_resource(0, false);
    app.invoke_launch_resources(-1);
    assert!(app.get_launch_panel());
    assert!(!app.get_busy());
    assert_eq!(app.get_status(), "Select at least one item to launch.");
    app.invoke_select_workspace(0);
    assert!(app.get_resources().row_data(0).unwrap().checked);
    let original = app.get_resources().row_data(0).unwrap().target;
    assert!(app.invoke_edit_resource(
        0,
        "Local name".into(),
        original.clone(),
        "Local notes".into(),
        "".into()
    ));
    assert!(!app.invoke_edit_resource(
        0,
        "Unsaved".into(),
        original.clone(),
        "".into(),
        "relative.exe".into()
    ));
    assert_eq!(app.get_resources().row_data(0).unwrap().name, "Local name");
    let browser = if cfg!(windows) {
        r"C:\Apps\browser.exe"
    } else {
        "/opt/browser"
    };
    assert!(app.invoke_edit_resource(
        0,
        "Local name".into(),
        original.clone(),
        "Local notes".into(),
        browser.into()
    ));
    assert_eq!(app.get_resources().row_data(0).unwrap().handler, browser);
    assert!(app.invoke_add_resource(0, "Second link".into(), "https://example.org".into()));
    app.invoke_move_resource(1, 0);
    assert_eq!(app.get_resources().row_data(1).unwrap().name, "Local name");
    assert_eq!(
        app.get_resources().row_data(1).unwrap().description,
        "Local notes"
    );
    assert!(app.invoke_save_details("Renamed".into(), "Notes".into()));
    app.invoke_launch_finished("Sent 1 open request.".into(), "2026-11-28T15:00:00Z".into());
    let card = app.get_workspaces().row_data(0).unwrap();
    assert_eq!(card.name, "Renamed");
    assert!(
        card.last_opened.starts_with("Opened "),
        "{}",
        card.last_opened
    );
    assert_eq!(
        state.borrow().store.workspaces[0].last_opened_at.as_deref(),
        Some("2026-11-28T15:00:00Z")
    );
    app.invoke_select_workspace(1);
    app.invoke_filter_picker("example.com".into());
    let row = app.get_picker_rows().row_data(0).unwrap();
    assert!(!row.duplicate);
    assert!(app.invoke_copy_resource(row.workspace_index, row.member_index, false));
    assert!(!app.invoke_copy_resource(row.workspace_index, row.member_index, false));
    assert_eq!(
        app.get_resources().row_data(0).unwrap().description,
        "Local notes"
    );
    assert!(app.invoke_edit_resource(
        0,
        "Copied name".into(),
        "https://example.net/updated".into(),
        "Copied notes".into(),
        "".into()
    ));
    assert_eq!(
        app.get_resources().row_data(0).unwrap().target,
        "https://example.net/updated"
    );
    app.invoke_select_workspace(0);
    assert_eq!(app.get_resources().row_data(1).unwrap().name, "Local name");
    assert_eq!(app.get_resources().row_data(1).unwrap().target, original);
    app.invoke_select_workspace(1);
    app.invoke_remove_resource(0);
    app.invoke_select_workspace(0);
    for (kind, old, new) in [
        (Kind::Folder, "old-folder", "new-folder"),
        (Kind::Program, "old-app.exe", "new-app.exe"),
    ] {
        let old = directory.path().join(old);
        let new = directory.path().join(new);
        let index = app.get_resources().row_count() as i32;
        assert!(app.invoke_add_resource(
            kind.index(),
            "Test item".into(),
            old.to_str().unwrap().into()
        ));
        app.invoke_begin_item_edit(index);
        assert_eq!(app.get_draft_target(), old.to_str().unwrap());
        assert!(app.invoke_edit_resource(
            index,
            "Test item".into(),
            new.to_str().unwrap().into(),
            "".into(),
            "".into()
        ));
        let row = app.get_resources().row_data(index as usize).unwrap();
        assert_eq!(row.kind_index, kind.index());
        assert_eq!(row.target, new.to_str().unwrap());
        app.set_editing_item(-1);
    }
    assert!(app.invoke_delete_workspace());
    assert_eq!(app.get_workspaces().row_data(0).unwrap().name, "Second");
    drop(ui);
    drop(state);

    // Read the saved file directly: the UI callbacks may still own the store's lock.
    let reopened: crate::store::Store =
        serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    assert_eq!(reopened.workspaces.len(), 1);
    assert_eq!(reopened.workspaces[0].name, "Second");
    assert!(reopened.items.is_empty());
}

#[test]
fn settings_changes_are_saved_and_applied() {
    let _english = english_only();
    i_slint_backend_testing::init_no_event_loop();
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("store.json");
    let (repository, store) = Repository::open(path.clone(), None).unwrap();
    let ui = MainWindow::new().unwrap();
    let mut session = Session::new(repository, store);
    session.settings_path = Some(settings::path_for(&path));
    let state = Rc::new(RefCell::new(session));
    connect(&ui, state.clone());
    let app = ui.app();

    app.invoke_set_appearance(2);
    app.invoke_set_check_open_items(false);
    assert_eq!(app.get_appearance_index(), 2);
    assert!(!app.get_check_open_items());
    assert_eq!(
        ui.global::<Theme>().get_color_scheme(),
        slint::language::ColorScheme::Dark
    );
    assert_eq!(
        app.get_data_folder(),
        directory.path().display().to_string()
    );

    let saved = Settings::load(&settings::path_for(&path)).unwrap();
    assert_eq!(saved.appearance, settings::Appearance::Dark);
    assert!(!saved.check_open_items);
}

#[test]
fn arabic_settings_enable_right_to_left_layout() {
    let _english = english_only();
    i_slint_backend_testing::init_no_event_loop();
    let ui = MainWindow::new().unwrap();
    let preferences = Settings {
        language: "ar".into(),
        ..Settings::default()
    };
    settings_page::apply(&ui, &preferences);
    let rtl = ui.global::<Theme>().get_rtl();
    let translated = i18n::translate("Settings saved.");
    i18n::select("en");
    slint::select_bundled_translation("").unwrap();
    assert!(rtl);
    assert_eq!(translated, "تم حفظ الإعدادات.");
}

#[test]
fn launch_choices_search_and_unsaved_details_guide_the_user() {
    let _english = english_only();
    i_slint_backend_testing::init_no_event_loop();
    let directory = tempfile::tempdir().unwrap();
    let (repository, store) = Repository::open(directory.path().join("store.json"), None).unwrap();
    let ui = MainWindow::new().unwrap();
    let state = Rc::new(RefCell::new(Session::new(repository, store)));
    connect(&ui, state.clone());
    let app = ui.app();

    for name in ["Alpha", "Beta", "Gamma"] {
        assert!(app.invoke_create_workspace(name.into()));
    }
    assert!(app.invoke_add_resource(0, "".into(), "https://one.example".into()));
    assert!(app.invoke_add_resource(0, "".into(), "https://two.example".into()));
    assert_eq!(app.get_status_tone(), 1);

    // The launch button counts what will open.
    app.invoke_reset_launch_choices();
    assert_eq!(app.get_launch_count(), 2);
    app.invoke_toggle_resource(0, false);
    assert_eq!(app.get_launch_count(), 1);
    app.invoke_select_all_resources(false);
    assert_eq!(app.get_launch_count(), 0);
    // Search keeps each card's position in the full list.
    app.set_workspace_query("gam".into());
    app.invoke_filter_workspaces("gam".into());
    assert_eq!(app.get_launch_count(), 0);
    assert!(!app.invoke_create_workspace(" ".into()));
    assert_eq!(app.get_workspace_query(), "gam");
    assert_eq!(app.get_workspace_total(), 3);
    assert_eq!(app.get_workspaces().row_count(), 1);
    let card = app.get_workspaces().row_data(0).unwrap();
    assert_eq!(
        (card.name.as_str(), card.index, card.item_count),
        ("Gamma", 2, 2)
    );
    assert!(app.invoke_create_workspace("Delta".into()));
    assert_eq!(app.get_workspace_query(), "");
    assert_eq!(app.get_workspaces().row_count(), 4);

    // Back asks before discarding unsaved details, and errors use the error tone.
    app.invoke_open_details(0);
    app.set_draft_name("Renamed".into());
    assert!(app.get_details_dirty());
    app.invoke_back();
    assert!(app.get_details() && app.get_confirm_discard());
    app.invoke_back();
    assert!(!app.get_details());
    assert_eq!(state.borrow().store.workspaces[0].name, "Alpha");
    assert!(!app.invoke_add_resource(0, "".into(), "not a link".into()));
    assert_eq!(app.get_status_tone(), 2);
}

#[cfg(debug_assertions)]
#[test]
fn workspace_dialogs_and_item_order_work_from_the_ui() {
    let _english = english_only();
    use i_slint_backend_testing::{AccessibleRole, ElementHandle};
    use slint::platform::{Key, PointerEventButton, WindowEvent};
    use slint::{LogicalSize, SharedString};

    i_slint_backend_testing::init_no_event_loop();
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("store.json");
    let (repository, store) = Repository::open(path.clone(), None).unwrap();
    let ui = MainWindow::new().unwrap();
    let mut session = Session::new(repository, store);
    session.settings.language = "en".into();
    settings_page::apply(&ui, &session.settings);
    let state = Rc::new(RefCell::new(session));
    state.borrow().refresh(&ui);
    connect(&ui, state);
    ui.window().set_size(LogicalSize::new(760.0, 540.0));
    ui.show().unwrap();
    let app = ui.app();

    let control = |label| {
        ElementHandle::find_by_accessible_label(&ui, label)
            .find(|element| element.accessible_role() != Some(AccessibleRole::Text))
            .unwrap_or_else(|| panic!("Missing control: {label}"))
    };
    let click = |label| {
        let element = control(label);
        element.mock_single_click(PointerEventButton::Left);
        i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_millis(20));
    };
    let press = |text: SharedString| {
        ui.window()
            .dispatch_event(WindowEvent::KeyPressed { text: text.clone() });
        ui.window()
            .dispatch_event(WindowEvent::KeyReleased { text });
        slint::platform::update_timers_and_animations();
    };
    let type_text = |text: &str| {
        for character in text.chars() {
            press(character.to_string().into());
        }
    };

    click("Settings");
    assert!(app.get_settings());
    assert_eq!(app.get_page(), Page::Home);
    click("Language");
    assert_eq!(control("Language").accessible_expanded(), Some(true));
    control("עברית");
    i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_millis(20));
    press(Key::DownArrow.into());
    press(Key::Return.into());
    assert_eq!(app.get_language_index(), 2);
    let theme = ui.global::<Theme>();
    assert!(theme.get_rtl());
    assert!(control("סגירה").absolute_position().x < 380.0);
    click("שפה");
    control("English");
    press(Key::Escape.into());
    assert!(app.get_settings());
    assert!(
        ElementHandle::find_by_accessible_label(&ui, "English")
            .next()
            .is_none()
    );
    click("שפה");
    click("English");
    assert_eq!(app.get_language_index(), 1);
    assert!(!theme.get_rtl());
    assert!(control("Close").absolute_position().x > 380.0);
    click("Dark");
    assert_eq!(app.get_appearance_index(), 2);
    press(Key::Escape.into());
    assert!(!app.get_settings());
    click("Settings");
    click("Close");
    assert!(!app.get_settings());

    click("New workspace");
    assert!(app.get_creating_workspace());
    type_text("Planning");
    press(Key::Return.into());
    assert_eq!(app.get_workspace_name(), "Planning");
    assert!(app.get_details());

    click("Add item");
    press(Key::Escape.into());
    assert!(app.get_details());
    click("Add item");
    click("Link");
    assert_eq!(app.get_adding_kind(), 0);
    type_text("invalid");
    press(Key::Return.into());
    assert_eq!(app.get_status_tone(), 2);
    assert_eq!(app.get_draft_target(), "invalid");
    press(Key::Escape.into());
    assert_eq!(app.get_adding_kind(), -1);

    click("Add item");
    click("Link");
    type_text("https://example.com");
    press(Key::Return.into());
    assert_eq!(app.get_adding_kind(), -1);
    assert!(app.invoke_add_resource(0, "Second link".into(), "https://example.org".into()));
    let first = app.get_resources().row_data(0).unwrap();
    click("Actions for Second link");
    assert_eq!(
        control("Actions for Second link").accessible_expanded(),
        Some(true)
    );
    press(Key::DownArrow.into());
    press(Key::Return.into());
    assert_eq!(app.get_resources().row_data(0).unwrap().name, "Second link");
    click("Actions for Second link");
    click("Move Second link down");
    assert_eq!(
        app.get_resources().row_data(0).unwrap().target,
        first.target
    );
    click("Actions for Second link");
    click("Move Second link up");
    click("Actions for Second link");
    click("Edit Second link");
    assert_eq!(app.get_editing_item(), 0);
    control("Item name");
    control("Address");
    assert_eq!(app.get_draft_target(), "https://example.org");
    app.set_draft_target("file:///invalid".into());
    click("Save");
    assert_eq!(app.get_editing_item(), 0);
    assert_eq!(app.get_status_tone(), 2);
    assert_eq!(app.get_draft_target(), "file:///invalid");
    click("Cancel");
    click("Actions for Second link");
    click("Edit Second link");
    assert_eq!(app.get_draft_target(), "https://example.org");
    app.set_draft_target("https://example.org/updated".into());
    click("Save");
    assert_eq!(app.get_editing_item(), -1);

    click("Launch…");
    assert_eq!(app.get_page(), Page::Launch);
    click("Select none");
    assert_eq!(app.get_launch_count(), 0);
    let checkbox = control("Second link");
    let mut position = checkbox.absolute_position();
    position.x += 120.0;
    position.y += checkbox.size().height / 2.0;
    ui.window().dispatch_event(WindowEvent::PointerPressed {
        position,
        button: PointerEventButton::Left,
    });
    ui.window().dispatch_event(WindowEvent::PointerReleased {
        position,
        button: PointerEventButton::Left,
    });
    assert_eq!(app.get_launch_count(), 1);
    press(Key::Escape.into());
    assert_eq!(app.get_page(), Page::Details);
    click("Launch…");
    assert_eq!(app.get_launch_count(), 2);
    click("Cancel");

    app.set_capture(true);
    app.set_capture_rows(model(vec![
        CaptureRow {
            name: "Captured link".into(),
            target: "https://capture.example".into(),
            ..Default::default()
        },
        CaptureRow {
            name: "Second captured link".into(),
            target: "https://second.example".into(),
            ..Default::default()
        },
        CaptureRow {
            name: "Same target".into(),
            target: "https://second.example".into(),
            ..Default::default()
        },
    ]));
    click("Captured link");
    assert_eq!(control("Captured link").accessible_checked(), Some(true));
    assert_eq!(control("Save 1 item").accessible_enabled(), Some(true));
    click("Edit Captured link");
    control("Item name");
    assert!(app.invoke_edit_staged_capture(0, "Captured link reviewed".into(), "".into()));
    assert_eq!(
        app.get_staged_capture().row_data(0).unwrap().name,
        "Captured link reviewed"
    );
    assert_eq!(
        app.get_capture_rows().row_data(0).unwrap().chosen_name,
        "Captured link reviewed"
    );
    click("Select all");
    assert_eq!(app.get_staged_capture().row_count(), 2);
    assert_eq!(
        app.get_staged_capture().row_data(0).unwrap().name,
        "Captured link reviewed"
    );
    assert_eq!(app.get_resources().row_count(), 2);
    assert_eq!(control("Save 2 items").accessible_enabled(), Some(true));
    click("Select none");
    assert_eq!(app.get_staged_capture().row_count(), 0);
    // Unselecting forgets the chosen name.
    assert_eq!(control("Captured link").accessible_checked(), Some(false));
    click("Captured link");
    click("Back");
    assert!(app.get_confirm_discard_capture());
    press(Key::Escape.into());
    assert!(!app.get_confirm_discard_capture());
    assert_eq!(app.get_staged_capture().row_count(), 1);
    click("Back");
    click("Discard");
    assert_eq!(app.get_page(), Page::Details);
    assert_eq!(app.get_staged_capture().row_count(), 0);

    crate::apps_page::preload(Vec::new());
    click("Add item");
    click("Installed apps");
    assert!(app.get_apps());
    press(Key::Escape.into());
    assert!(!app.get_apps());

    assert!(app.invoke_save_details("Planning".into(), "Notes".into()));
    app.invoke_reset_details();
    click("Back");
    assert_eq!(app.get_page(), Page::Home);
    click("Actions for Planning");
    click("Delete workspace");
    assert!(app.get_confirm_delete());
    press(Key::Escape.into());
    assert!(!app.get_confirm_delete());
    assert_eq!(app.get_page(), Page::Home);
    click("Actions for Planning");
    click("Rename workspace");
    assert!(app.get_renaming_workspace());
    assert_eq!(control("Rename").accessible_enabled(), Some(false));
    type_text("Planning board");
    press(Key::Return.into());
    assert!(!app.get_renaming_workspace());
    assert_eq!(app.get_page(), Page::Home);

    let saved: crate::store::Store =
        serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
    let workspace = &saved.workspaces[0];
    assert_eq!(workspace.name, "Planning board");
    assert_eq!(workspace.description.as_deref(), Some("Notes"));
    assert_eq!(
        saved.items[&workspace.items[0].item_id].target,
        "https://example.org/updated"
    );

    // Search works with one workspace, and clearing a failed search restores keyboard focus.
    click("Search workspaces");
    type_text("missing");
    assert_eq!(app.get_workspaces().row_count(), 0);
    ElementHandle::find_by_accessible_label(&ui, "Clear search")
        .filter(|element| element.accessible_role() == Some(AccessibleRole::Button))
        .max_by(|a, b| a.absolute_position().y.total_cmp(&b.absolute_position().y))
        .unwrap()
        .mock_single_click(PointerEventButton::Left);
    assert_eq!(app.get_workspace_query(), "");
    assert_eq!(app.get_workspaces().row_count(), 1);
    type_text("plan");
    assert_eq!(app.get_workspace_query(), "plan");
    // Search is followed by its clear button and the first matching workspace.
    for _ in 0..2 {
        press(Key::Tab.into());
    }
    press(Key::Return.into());
    assert_eq!(app.get_page(), Page::Details);

    app.set_details(false);
    app.set_capture(true);
    app.set_capture_rows(model(vec![CaptureRow {
        name: "Fresh link".into(),
        target: "https://fresh.example".into(),
        ..Default::default()
    }]));
    click("Fresh link");
    click("Save to a new workspace");
    assert_eq!(control("Save 1 item").accessible_enabled(), Some(false));
    click("New workspace name");
    type_text("  ");
    assert_eq!(control("Save 1 item").accessible_enabled(), Some(false));
    type_text("From Capture");
    assert_eq!(control("Save 1 item").accessible_enabled(), Some(true));
    click("Save to an existing workspace");
    control("Workspace to save to");
    click("Save to a new workspace");
    // The typed name is kept while switching back and forth.
    assert_eq!(control("Save 1 item").accessible_enabled(), Some(true));
    click("Save 1 item");
    assert_eq!(app.get_page(), Page::Home);
    assert_eq!(app.get_workspace_name(), "From Capture");
    app.invoke_open_details(app.get_selected());
    click("Actions for Fresh link");
    click("Remove Fresh link from workspace");
    assert_eq!(app.get_resources().row_count(), 0);
    let saved: crate::store::Store =
        serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
    assert!(saved.workspaces.last().unwrap().items.is_empty());
    click("Back");
    app.set_workspace_query("".into());
    app.invoke_filter_workspaces("".into());

    // A failed write keeps the workspace and leaves its confirmation open.
    std::fs::remove_file(&path).unwrap();
    std::fs::create_dir(&path).unwrap();
    click("Actions for Planning board");
    click("Delete workspace");
    click("Delete");
    assert!(app.get_confirm_delete());
    assert_eq!(app.get_status_tone(), 2);
    assert_eq!(app.get_workspace_name(), "Planning board");
    press(Key::Escape.into());
    assert!(!app.get_confirm_delete());
}

#[test]
fn rebrand_imports_workspaces_and_preferences_without_touching_previous_files() {
    let _english = english_only();
    let directory = tempfile::tempdir().unwrap();
    let previous = directory.path().join("previous/store.json");
    let current = directory.path().join("fast-workflows/store.json");
    let (repository, mut store) = Repository::open(previous.clone(), None).unwrap();
    store.create_workspace("Existing workspace".into());
    repository.save(&store).unwrap();
    drop(repository);

    let preferences = Settings {
        appearance: settings::Appearance::Dark,
        ..Settings::default()
    };
    let previous_settings = settings::path_for(&previous);
    preferences.save(&previous_settings).unwrap();
    let previous_data = std::fs::read(&previous).unwrap();
    let previous_preferences = std::fs::read(&previous_settings).unwrap();

    let session = open_session(
        current.clone(),
        &[
            directory.path().join("missing/store.json"),
            previous.clone(),
        ],
    )
    .unwrap();
    assert_eq!(session.store.workspaces[0].name, "Existing workspace");
    assert_eq!(session.settings, preferences);
    assert_eq!(
        Settings::load(&settings::path_for(&current)).unwrap(),
        preferences
    );
    assert_eq!(std::fs::read(&previous).unwrap(), previous_data);
    assert_eq!(
        std::fs::read(&previous_settings).unwrap(),
        previous_preferences
    );
}

#[cfg(debug_assertions)]
#[test]
fn custom_title_bar_controls_the_window() {
    let _english = english_only();
    use i_slint_backend_testing::{AccessibleRole, ElementHandle};
    use slint::platform::PointerEventButton;
    use std::cell::Cell;

    i_slint_backend_testing::init_no_event_loop();
    let ui = MainWindow::new().unwrap();
    let settings = crate::settings::Settings {
        language: "en".into(),
        ..Default::default()
    };
    settings_page::apply(&ui, &settings);
    let closed = Rc::new(Cell::new(false));
    let close_requested = Rc::clone(&closed);
    ui.on_close_window(move || close_requested.set(true));
    ui.set_custom_frame(true);
    ui.window().set_size(slint::LogicalSize::new(1000.0, 720.0));
    ui.show().unwrap();

    let control = |label| {
        ElementHandle::find_by_accessible_label(&ui, label)
            .find(|element| element.accessible_role() == Some(AccessibleRole::Button))
            .unwrap_or_else(|| panic!("Missing window control: {label}"))
    };
    let click = |label| {
        let button = control(label);
        assert!(button.absolute_position().y < 10.0);
        button.mock_single_click(PointerEventButton::Left);
        i_slint_backend_testing::mock_elapsed_time(std::time::Duration::from_millis(600));
    };
    click("Maximize");
    assert!(ui.window().is_maximized());
    click("Restore window");
    assert!(!ui.window().is_maximized());
    click("Minimize");
    assert!(ui.window().is_minimized());
    ui.window().set_minimized(false);
    click("Close");
    assert!(closed.get());

    let minimize = control("Minimize").absolute_position();
    let maximize = control("Maximize").absolute_position();
    let close = control("Close").absolute_position();
    assert!(minimize.x > 500.0 && minimize.x < maximize.x && maximize.x < close.x);

    ui.global::<crate::Theme>().set_rtl(true);
    let minimize = control("Minimize").absolute_position();
    let maximize = control("Maximize").absolute_position();
    let close = control("Close").absolute_position();
    assert!(close.x < maximize.x && maximize.x < minimize.x && minimize.x < 500.0);
    assert_eq!(close.y, maximize.y);
    assert_eq!(maximize.y, minimize.y);
    assert!(close.y < 10.0);
}
