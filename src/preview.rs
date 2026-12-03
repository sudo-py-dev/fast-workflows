//! Renders the main screens to PNG files for visual review without a display.
//!
//! ```sh
//! FAST_WORKFLOWS_PREVIEW_DIR=/tmp/previews cargo test preview -- --ignored
//! FAST_WORKFLOWS_PREVIEW_DIR=/tmp/previews FAST_WORKFLOWS_LANG=he cargo test preview -- --ignored
//! ```

use crate::app::{AppState, Session, Tone, connect};
use crate::settings::{Appearance, Settings};
use crate::store::Kind;
use crate::store::Repository;
use crate::{MainWindow, Theme};
use crate::{icons, platform, settings_page};
use slint::platform::software_renderer::{MinimalSoftwareWindow, RepaintBufferType};
use slint::platform::{Key, Platform, PointerEventButton, WindowAdapter, WindowEvent};
use slint::{ComponentHandle, LogicalPosition, PhysicalSize};
use std::{cell::RefCell, path::Path, rc::Rc};

struct Preview(Rc<MinimalSoftwareWindow>);

impl Platform for Preview {
    fn create_window_adapter(&self) -> Result<Rc<dyn WindowAdapter>, slint::PlatformError> {
        Ok(self.0.clone())
    }
}

fn save(ui: &MainWindow, window: &MinimalSoftwareWindow, dir: &Path, name: &str) {
    // Let layouts, list views, and fade-ins settle before capturing.
    for _ in 0..6 {
        std::thread::sleep(std::time::Duration::from_millis(60));
        slint::platform::update_timers_and_animations();
        window.request_redraw();
        // Render each frame like an event loop does, so animations advance.
        let size = window.size();
        let mut frame = vec![
            slint::platform::software_renderer::PremultipliedRgbaColor::default();
            (size.width * size.height) as usize
        ];
        window.draw_if_needed(|renderer| {
            renderer.render(&mut frame, size.width as usize);
        });
    }
    let snapshot = ui.window().take_snapshot().unwrap();
    let file = std::fs::File::create(dir.join(format!("{name}.png"))).unwrap();
    let mut encoder = png::Encoder::new(file, snapshot.width(), snapshot.height());
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    encoder
        .write_header()
        .unwrap()
        .write_image_data(snapshot.as_bytes())
        .unwrap();
}

#[test]
#[ignore = "writes PNG previews to FAST_WORKFLOWS_PREVIEW_DIR"]
fn preview() {
    let dir =
        std::env::var_os("FAST_WORKFLOWS_PREVIEW_DIR").expect("set FAST_WORKFLOWS_PREVIEW_DIR");
    let dir = Path::new(&dir);
    std::fs::create_dir_all(dir).unwrap();
    let window = MinimalSoftwareWindow::new(RepaintBufferType::NewBuffer);
    slint::platform::set_platform(Box::new(Preview(window.clone()))).unwrap();
    window.set_size(PhysicalSize::new(1080, 720));

    let store_dir = tempfile::tempdir().unwrap();
    let (repository, store) = Repository::open(store_dir.path().join("store.json"), None).unwrap();
    let ui = MainWindow::new().unwrap();
    let language = std::env::var("FAST_WORKFLOWS_LANG").unwrap_or_else(|_| "en".into());
    let mut settings = Settings {
        language: language.clone(),
        ..Settings::default()
    };
    settings_page::apply(&ui, &settings);
    let rtl = ui.global::<Theme>().get_rtl();
    let suffix = if language == "en" {
        String::new()
    } else {
        format!("-{language}")
    };
    let save = |ui: &MainWindow, window: &MinimalSoftwareWindow, dir: &Path, name: &str| {
        icons::fill_now(ui);
        save(ui, window, dir, &format!("{name}{suffix}"))
    };
    let click = |label| {
        let control = i_slint_backend_testing::ElementHandle::find_by_accessible_label(&ui, label)
            .next()
            .unwrap_or_else(|| panic!("Missing preview control: {label}"));
        let origin = control.absolute_position();
        let size = control.size();
        let position =
            LogicalPosition::new(origin.x + size.width / 2.0, origin.y + size.height / 2.0);
        let button = PointerEventButton::Left;
        for event in [
            WindowEvent::PointerMoved { position },
            WindowEvent::PointerPressed { position, button },
            WindowEvent::PointerReleased { position, button },
        ] {
            ui.window().dispatch_event(event);
        }
    };
    let escape = || {
        for event in [
            WindowEvent::KeyPressed {
                text: Key::Escape.into(),
            },
            WindowEvent::KeyReleased {
                text: Key::Escape.into(),
            },
        ] {
            ui.window().dispatch_event(event);
        }
    };
    let session = Rc::new(RefCell::new(Session::new(repository, store)));
    session.borrow().refresh(&ui);
    connect(&ui, session);
    let app = ui.app();
    ui.show().unwrap();
    save(&ui, &window, dir, "home-empty");
    app.set_creating_workspace(true);
    save(&ui, &window, dir, "new-workspace");
    app.set_creating_workspace(false);

    let sample_link = || crate::CaptureRow {
        kind_index: Kind::Link.index(),
        name: "Reading list".into(),
        target: "https://reading.example.com".into(),
        ..Default::default()
    };
    app.set_capture(true);
    app.set_capture_rows(crate::app::model(vec![sample_link()]));
    app.invoke_stage_capture(0);
    save(&ui, &window, dir, "capture-first-workspace");
    app.invoke_discard_capture();

    let programs = ["Text Editor", "PDF Viewer", "File Manager"].map(|name| platform::Found {
        kind: Kind::Program,
        name: name.into(),
        target: store_dir
            .path()
            .join(format!("{name}.exe"))
            .display()
            .to_string(),
    });
    let names = if rtl {
        [
            "פוקוס של בוקר",
            "סקירת לקוח — עיצוב מחדש",
            "קריאה לסוף השבוע",
        ]
    } else {
        [
            "Morning focus",
            "Client review — Northwind redesign",
            "Weekend reading",
        ]
    };
    for name in names {
        assert!(app.invoke_create_workspace(name.into()));
        for link in [
            "https://figma.example.com/file/42",
            "https://docs.example.com/brief",
        ] {
            assert!(app.invoke_add_resource(0, "".into(), link.into()));
        }
        for program in &programs {
            assert!(app.invoke_add_resource(
                3,
                program.name.as_str().into(),
                program.target.as_str().into()
            ));
        }
        assert!(app.invoke_add_resource(
            2,
            "Project files".into(),
            store_dir.path().display().to_string().into()
        ));
    }
    for name in if rtl {
        ["מחקר", "חשבונות"]
    } else {
        ["Research", "Finances"]
    } {
        assert!(app.invoke_create_workspace(name.into()));
    }
    app.invoke_select_workspace(0);
    app.set_status(crate::i18n::translate("Workspace details saved.").into());
    save(&ui, &window, dir, "home");
    if cfg!(debug_assertions) {
        click(if rtl {
            "פעולות עבור פוקוס של בוקר"
        } else {
            "Actions for Morning focus"
        });
        save(&ui, &window, dir, "workspace-actions-menu");
        escape();
    }
    app.set_workspace_search_focus(true);
    save(&ui, &window, dir, "home-search-focused");

    app.invoke_open_details(1);
    app.invoke_reset_details();
    save(&ui, &window, dir, "details");
    window.set_size(PhysicalSize::new(760, 540));
    save(&ui, &window, dir, "details-minimum");
    window.set_size(PhysicalSize::new(1080, 720));
    if cfg!(debug_assertions) {
        click(if rtl {
            "הוספת פריט"
        } else {
            "Add item"
        });
        save(&ui, &window, dir, "add-item-menu");
        escape();
        click(if rtl {
            "פעולות עבור figma.example.com"
        } else {
            "Actions for figma.example.com"
        });
        save(&ui, &window, dir, "item-actions-menu");
        escape();
    }
    for (kind, filename) in ["link", "file", "folder", "program"]
        .into_iter()
        .enumerate()
    {
        app.set_adding_kind(kind as i32);
        save(&ui, &window, dir, &format!("add-{filename}"));
        app.set_adding_kind(-1);
    }
    app.invoke_begin_item_edit(0);
    save(&ui, &window, dir, "edit-item");
    app.set_editing_item(-1);

    app.set_details(false);
    app.set_renaming_workspace(true);
    save(&ui, &window, dir, "rename-workspace");
    app.set_renaming_workspace(false);
    app.invoke_open_details(1);

    app.invoke_filter_picker("".into());
    app.set_picker(true);
    save(&ui, &window, dir, "copy-from-workspace");
    app.set_picker(false);

    app.set_draft_description("Quarterly review with the design team".into());
    app.invoke_back();
    save(&ui, &window, dir, "details-unsaved");
    app.invoke_reset_details();
    app.set_confirm_discard(false);

    app.set_details(false);
    app.set_confirm_delete(true);
    save(&ui, &window, dir, "confirm-delete");
    app.set_confirm_delete(false);
    app.invoke_open_details(1);

    crate::apps_page::preload(programs.to_vec());
    app.invoke_open_installed();
    app.invoke_toggle_installed(1, true);
    app.invoke_toggle_installed(2, true);
    save(&ui, &window, dir, "apps");
    app.set_apps(false);

    app.invoke_reset_launch_choices();
    app.set_launch_panel(true);
    save(&ui, &window, dir, "launch");
    app.set_launch_panel(false);
    app.set_open_programs(crate::app::model(vec![
        crate::OpenProgramRow {
            kind_index: Kind::Program.index(),
            name: "Text Editor".into(),
            target: programs[0].target.as_str().into(),
            detail: crate::i18n::translate("Already open").into(),
            ..Default::default()
        },
        crate::OpenProgramRow {
            kind_index: Kind::Folder.index(),
            name: "Projects".into(),
            target: "/workspace/missing-project".into(),
            detail: crate::i18n::translate("Enter a full filesystem path.").into(),
            blocked: true,
            ..Default::default()
        },
    ]));
    app.set_open_program_panel(true);
    save(&ui, &window, dir, "launch-review");
    app.set_open_program_panel(false);

    ui.notify(
        Tone::Error,
        crate::i18n::tr!("Sent {0} of {1} open requests.", 1, 2),
    );
    app.set_launch_results(crate::app::model(vec![
        crate::LaunchResultRow {
            ok: true,
            member_index: 0,
            name: "figma.example.com".into(),
            target: "https://figma.example.com/file/42".into(),
            message: crate::i18n::translate("Open request sent").into(),
        },
        crate::LaunchResultRow {
            ok: false,
            member_index: 1,
            name: "Projects".into(),
            target: "/home/user/Projects".into(),
            message: crate::i18n::translate("Enter a full filesystem path.").into(),
        },
    ]));
    app.set_showing_results(true);
    save(&ui, &window, dir, "results");
    app.set_showing_results(false);
    app.set_details(false);

    app.set_capture(true);
    app.set_capture_rows(crate::app::model(Vec::new()));
    app.set_all_tabs_scan_supported(true);
    ui.notify(
        Tone::Info,
        crate::i18n::translate("Looking for open items…"),
    );
    app.set_busy(true);
    save(&ui, &window, dir, "capture-scanning");
    app.set_busy(false);
    ui.notify(Tone::Info, "");
    save(&ui, &window, dir, "capture-empty");
    let mut rows: Vec<crate::CaptureRow> = programs
        .iter()
        .map(|found| crate::CaptureRow {
            kind_index: found.kind.index(),
            name: found.name.as_str().into(),
            target: found.target.as_str().into(),
            ..Default::default()
        })
        .collect();
    rows.push(crate::CaptureRow {
        kind_index: Kind::Link.index(),
        name: "docs.example.com".into(),
        target: "https://docs.example.com/brief".into(),
        ..Default::default()
    });
    app.set_capture_rows(crate::app::model(rows));
    app.invoke_stage_capture(0);
    app.set_status("".into());
    save(&ui, &window, dir, "capture");
    if cfg!(debug_assertions) {
        click(if rtl {
            "הסביבה לשמירה"
        } else {
            "Workspace to save to"
        });
        save(&ui, &window, dir, "capture-destination-menu");
        escape();
    }
    app.invoke_back();
    save(&ui, &window, dir, "capture-discard");
    app.set_confirm_discard_capture(false);
    window.set_size(PhysicalSize::new(760, 540));
    save(&ui, &window, dir, "capture-minimum");
    window.set_size(PhysicalSize::new(1080, 720));
    app.invoke_discard_capture();

    app.set_settings(true);
    save(&ui, &window, dir, "settings");
    if cfg!(debug_assertions) {
        let label = if rtl { "שפה" } else { "Language" };
        i_slint_backend_testing::ElementHandle::find_by_accessible_label(&ui, label)
            .find(|element| element.accessible_expanded().is_some())
            .expect("language dropdown")
            .invoke_accessible_default_action();
        save(&ui, &window, dir, "settings-language");
        escape();
        assert!(app.get_settings());
    }
    app.set_check_open_items(false);
    save(&ui, &window, dir, "settings-launch-review");
    app.set_check_open_items(true);
    settings.appearance = Appearance::Light;
    settings_page::apply(&ui, &settings);
    save(&ui, &window, dir, "settings-light");
    window.set_size(PhysicalSize::new(760, 540));
    save(&ui, &window, dir, "settings-minimum");
    window.set_size(PhysicalSize::new(1080, 720));
    ui.window().dispatch_event(WindowEvent::PointerScrolled {
        position: LogicalPosition::new(520.0, 580.0),
        delta_x: 0.0,
        delta_y: -500.0,
    });
    save(&ui, &window, dir, "settings-about");
    app.set_settings(false);

    app.set_update_version("9.8.7".into());
    app.set_update_phase(crate::UpdatePhase::Available);
    app.set_update_panel(true);
    save(&ui, &window, dir, "update-available");
    app.set_update_phase(crate::UpdatePhase::Ready);
    save(&ui, &window, dir, "update-ready");
    app.set_update_panel(false);
    app.set_update_phase(crate::UpdatePhase::Idle);

    assert!(!app.invoke_add_resource(0, "".into(), "not a link".into()));
    save(&ui, &window, dir, "home-error");
    ui.notify(Tone::Info, "");

    settings.appearance = Appearance::Dark;
    settings_page::apply(&ui, &settings);
    save(&ui, &window, dir, "home-dark");
    app.invoke_open_details(1);
    save(&ui, &window, dir, "details-dark");
    app.invoke_begin_item_edit(0);
    window.set_size(PhysicalSize::new(760, 540));
    save(&ui, &window, dir, "edit-item-dark-minimum");
    window.set_size(PhysicalSize::new(1080, 720));
    app.set_editing_item(-1);
    app.set_details(false);
    app.set_settings(true);
    save(&ui, &window, dir, "settings-dark");
}
