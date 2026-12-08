// Release builds are GUI apps on Windows; keep the console for debug output.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod apps_page;
mod capture_flow;
mod i18n;
mod icons;
mod launch;
mod opening;
mod platform;
mod settings;
mod settings_page;
mod shortcut;
mod store;
mod update_flow;
mod updater;

use crate::app::AppState;
use crate::i18n::tr;
use app::{Session, connect};
use settings::Settings;
use slint::ComponentHandle;
use std::fs::TryLockError;
use std::{cell::RefCell, path::PathBuf, rc::Rc};
use store::{Repository, Result};

slint::include_modules!();

fn store_paths() -> Result<(PathBuf, Vec<PathBuf>)> {
    if cfg!(windows) {
        let data = std::env::var_os("LOCALAPPDATA")
            .ok_or_else(|| tr!("Windows local app data is unavailable."))?;
        let root = PathBuf::from(data);
        Ok((
            root.join("fast-workflows/store.json"),
            vec![
                root.join("StartAppRust/store.json"),
                root.join("StartApp/store.json"),
            ],
        ))
    } else if cfg!(target_os = "macos") {
        let root = std::env::var_os("HOME")
            .map(PathBuf::from)
            .ok_or_else(|| tr!("The macOS home directory is unavailable."))?
            .join("Library/Application Support");
        Ok((
            root.join("Fast Workflows/store.json"),
            vec![root.join("Start-app/store.json")],
        ))
    } else {
        let root = std::env::var_os("XDG_DATA_HOME")
            .filter(|path| !path.is_empty())
            .map(PathBuf::from)
            .filter(|path| path.is_absolute())
            .or_else(|| {
                std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".local/share"))
            })
            .ok_or_else(|| tr!("Local app data is unavailable."))?;
        Ok((
            root.join("fast-workflows/store.json"),
            vec![root.join("start-app-rust/store.json")],
        ))
    }
}

fn open_session(path: PathBuf, previous_stores: &[PathBuf]) -> Result<Session> {
    let settings_path = settings::path_for(&path);
    let mut previous_store = None;
    if !path.try_exists()? || !settings_path.try_exists()? {
        for candidate in previous_stores {
            if candidate.try_exists()? {
                previous_store = Some(candidate.as_path());
                break;
            }
        }
    }

    let (repository, store) = Repository::open(path, previous_store)?;
    if !settings_path.try_exists()?
        && let Some(previous_settings) = previous_store.map(settings::path_for)
        && previous_settings.try_exists()?
    {
        Settings::load(&previous_settings)?.save(&settings_path)?;
    }

    let mut session = Session::new(repository, store);
    session.settings = Settings::load(&settings_path)?;
    session.settings_path = Some(settings_path);
    Ok(session)
}

fn main() -> Result<()> {
    let args: Vec<String> = std::env::args().collect();
    if let Some(code) = shortcut::run_from_args(&args) {
        std::process::exit(code);
    }
    let session = store_paths().and_then(|(path, previous)| open_session(path, &previous));
    if matches!(
        session
            .as_ref()
            .err()
            .and_then(|error| error.downcast_ref::<TryLockError>()),
        Some(TryLockError::WouldBlock)
    ) {
        let dialog = AlreadyOpenDialog::new()?;
        let language = i18n::select(&i18n::requested_language(""));
        let _ = slint::select_bundled_translation(language.unwrap_or(""));
        dialog.on_dismiss(|| {
            let _ = slint::quit_event_loop();
        });
        dialog.run()?;
        return Ok(());
    }

    let ui = MainWindow::new()?;
    ui.set_custom_frame(!cfg!(target_os = "macos"));
    ui.on_close_window(|| {
        let _ = slint::quit_event_loop();
    });
    match session {
        Ok(session) => {
            // Apply the language before the first refresh so text built in Rust matches.
            settings_page::apply(&ui, &session.settings);
            session.refresh(&ui);
            connect(&ui, Rc::new(RefCell::new(session)));
        }
        Err(error) => {
            settings_page::apply(&ui, &Settings::default());
            let app = ui.app();
            app.set_load_failed(true);
            app.set_load_error(error.to_string().into());
            // Retrying opens the store again; on success the app starts as it would have.
            let weak = ui.as_weak();
            app.on_retry_load(move || {
                let Some(ui) = weak.upgrade() else {
                    return;
                };
                match store_paths().and_then(|(path, previous)| open_session(path, &previous)) {
                    Ok(session) => {
                        settings_page::apply(&ui, &session.settings);
                        session.refresh(&ui);
                        connect(&ui, Rc::new(RefCell::new(session)));
                        ui.app().set_load_failed(false);
                    }
                    Err(error) => ui.app().set_load_error(error.to_string().into()),
                }
            });
        }
    }
    ui.run()?;
    Ok(())
}

#[cfg(test)]
mod preview;
#[cfg(test)]
mod tests;
