//! Coordinates update checks, downloads, and installer consent with the UI.

use crate::app::{AppState, background};
use crate::i18n::tr;
use crate::store::Repository;
use crate::updater::{self, Error, Installer, Release, Staged};
use crate::{MainWindow, UpdatePhase};
use slint::ComponentHandle;
use std::sync::{Arc, Mutex};

#[derive(Default)]
struct Files {
    release: Option<Release>,
    staged: Option<Staged>,
}

fn fail(ui: &MainWindow, error: Error) {
    let app = ui.app();
    app.set_update_pending(false);
    app.set_update_error(
        match error {
            Error::Network => tr!("Could not reach the update server."),
            Error::Release => tr!("The release does not contain a supported installer."),
            Error::Integrity => tr!("The update could not be verified."),
            Error::Storage => tr!("Could not save or read the update on this computer."),
            Error::Installer => tr!("Could not open the installer."),
        }
        .into(),
    );
    app.set_update_phase(UpdatePhase::Failed);
}

pub(crate) fn connect(ui: &MainWindow, repository: &Repository) {
    let app = ui.app();
    let Some((installer, root)) = Installer::detect().zip(updater::cache_root(repository.path()))
    else {
        return;
    };
    let files = Arc::new(Mutex::new(Files::default()));
    app.set_update_supported(true);

    let weak = ui.as_weak();
    let cache = root.clone();
    let state = files.clone();
    app.on_check_update(move |automatic| {
        let Some(ui) = weak.upgrade() else { return };
        let app = ui.app();
        if automatic && !app.get_auto_updates() {
            return;
        }
        if !automatic {
            app.set_update_panel(true);
            app.set_update_pending(false);
        }
        match app.get_update_phase() {
            UpdatePhase::Checking
            | UpdatePhase::Available
            | UpdatePhase::Downloading
            | UpdatePhase::Ready
            | UpdatePhase::Opening => return,
            UpdatePhase::Opened if automatic => return,
            _ => {}
        }
        app.set_update_error("".into());
        app.set_update_version("".into());
        app.set_update_pending(automatic);
        app.set_update_phase(UpdatePhase::Checking);
        let cache = cache.clone();
        let state = state.clone();
        let started = background(
            &ui,
            "update-check",
            move || {
                updater::clean_cache(&cache);
                let Some(release) = updater::check(installer)? else {
                    return Ok(None);
                };
                let staged = automatic
                    .then(|| updater::prepare(&cache, &release))
                    .transpose()?;
                Ok(Some((release, staged)))
            },
            move |ui, result| {
                let app = ui.app();
                match result {
                    Ok(Some((release, staged))) => {
                        let Ok(mut files) = state.lock() else {
                            fail(&ui, Error::Storage);
                            return;
                        };
                        // Respect a preference change while an automatic download was running.
                        files.staged = staged.filter(|_| app.get_auto_updates());
                        let ready = files.staged.is_some();
                        app.set_update_version(release.version.to_string().into());
                        files.release = Some(release);
                        app.set_update_phase(if ready {
                            UpdatePhase::Ready
                        } else {
                            UpdatePhase::Available
                        });
                        if !ready {
                            app.set_update_pending(false);
                        }
                    }
                    Ok(None) => {
                        app.set_update_pending(false);
                        app.set_update_phase(UpdatePhase::Current);
                    }
                    Err(error) => fail(&ui, error),
                }
            },
        );
        if started.is_err() {
            fail(&ui, Error::Network);
        }
    });

    let weak = ui.as_weak();
    let state = files.clone();
    app.on_download_update(move || {
        let Some(ui) = weak.upgrade() else { return };
        let app = ui.app();
        if app.get_update_phase() != UpdatePhase::Available {
            return;
        }
        let Some(release) = state.lock().ok().and_then(|files| files.release.clone()) else {
            fail(&ui, Error::Release);
            return;
        };
        app.set_update_phase(UpdatePhase::Downloading);
        let root = root.clone();
        let state = state.clone();
        let started = background(
            &ui,
            "update-download",
            move || updater::prepare(&root, &release),
            move |ui, result| match result {
                Ok(staged) => {
                    let Ok(mut files) = state.lock() else {
                        fail(&ui, Error::Storage);
                        return;
                    };
                    files.staged = Some(staged);
                    ui.app().set_update_phase(UpdatePhase::Ready);
                }
                Err(error) => fail(&ui, error),
            },
        );
        if started.is_err() {
            fail(&ui, Error::Network);
        }
    });

    let weak = ui.as_weak();
    app.on_open_update(move || {
        let Some(ui) = weak.upgrade() else { return };
        let app = ui.app();
        if app.get_update_phase() != UpdatePhase::Ready {
            return;
        }
        let Some(staged) = files.lock().ok().and_then(|mut files| files.staged.take()) else {
            fail(&ui, Error::Storage);
            return;
        };
        app.set_update_panel(true);
        app.set_update_pending(false);
        app.set_update_phase(UpdatePhase::Opening);
        let started = background(
            &ui,
            "update-installer",
            move || staged.open(),
            |ui, result| match result {
                Ok(()) => ui.app().set_update_phase(UpdatePhase::Opened),
                Err(error) => fail(&ui, error),
            },
        );
        if started.is_err() {
            fail(&ui, Error::Installer);
        }
    });
}
