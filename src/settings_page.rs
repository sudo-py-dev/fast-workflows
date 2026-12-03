//! Binds the settings screen and applies preferences to the window.

use crate::app::{AppState, Session, Tone, model};
use crate::i18n::{self, LANGUAGES, tr};
use crate::settings::{Appearance, Settings};
use crate::{AboutLink, MainWindow, Theme};
use slint::ComponentHandle;
use slint::language::ColorScheme;
use std::{cell::RefCell, rc::Rc};

/// Applies the language, reading direction, and color scheme.
pub(crate) fn apply(ui: &MainWindow, settings: &Settings) {
    let language = i18n::select(&i18n::requested_language(&settings.language));
    let _ = slint::select_bundled_translation(language.unwrap_or(""));
    let theme = ui.global::<Theme>();
    theme.set_rtl(language.is_some_and(i18n::is_right_to_left));
    theme.set_color_scheme(match settings.appearance {
        Appearance::System => ColorScheme::Unknown,
        Appearance::Light => ColorScheme::Light,
        Appearance::Dark => ColorScheme::Dark,
    });

    let app = ui.app();
    app.set_language_names(model(
        std::iter::once(tr!("System default"))
            .chain(LANGUAGES.iter().map(|(_, name)| (*name).to_owned()))
            .map(Into::into)
            .collect(),
    ));
    app.set_language_index(
        LANGUAGES
            .iter()
            .position(|(code, _)| *code == settings.language)
            .map_or(0, |index| index as i32 + 1),
    );
    app.set_appearance_index(
        Appearance::ALL
            .iter()
            .position(|appearance| *appearance == settings.appearance)
            .unwrap_or(0) as i32,
    );
    app.set_check_open_items(settings.check_open_items);
    app.set_auto_updates(settings.auto_updates);
}

/// Saves a settings change, then applies it and redraws text built in Rust.
fn update(ui: &MainWindow, session: &RefCell<Session>, edit: impl FnOnce(&mut Settings)) {
    let mut session = session.borrow_mut();
    let mut next = session.settings.clone();
    edit(&mut next);
    if next == session.settings {
        return;
    }
    if let Some(path) = &session.settings_path
        && let Err(error) = next.save(path)
    {
        ui.notify(Tone::Error, tr!("Could not save settings: {0}", error));
        apply(ui, &session.settings);
        return;
    }
    session.settings = next;
    apply(ui, &session.settings);
    session.refresh(ui);
    ui.notify(Tone::Success, tr!("Settings saved."));
}

/// The project's home. Links are fixed here, so nothing in the UI can open another address.
const REPOSITORY: &str = env!("CARGO_PKG_REPOSITORY");

fn link(target: AboutLink) -> String {
    match target {
        AboutLink::Source => REPOSITORY.to_owned(),
        AboutLink::Issues => format!("{REPOSITORY}/issues/new"),
        AboutLink::Releases => format!("{REPOSITORY}/releases"),
        AboutLink::License => format!("{REPOSITORY}/blob/main/LICENSE"),
    }
}

pub(crate) fn connect(ui: &MainWindow, state: Rc<RefCell<Session>>) {
    let app = ui.app();
    app.set_version(env!("CARGO_PKG_VERSION").into());

    let weak = ui.as_weak();
    app.on_open_link(move |target| {
        let Some(ui) = weak.upgrade() else { return };
        if let Err(error) = open::that_detached(link(target)) {
            ui.notify(Tone::Error, tr!("Could not open the page: {0}", error));
        }
    });

    let folder = state
        .borrow()
        .repository
        .path()
        .parent()
        .map(|folder| folder.display().to_string())
        .unwrap_or_default();
    app.set_data_folder(folder.clone().into());

    let weak = ui.as_weak();
    let session = state.clone();
    app.on_set_language(move |index| {
        let Some(ui) = weak.upgrade() else { return };
        let language = usize::try_from(index - 1)
            .ok()
            .and_then(|index| LANGUAGES.get(index))
            .map_or("", |(code, _)| *code);
        update(&ui, &session, |settings| {
            settings.language = language.to_owned()
        });
    });

    let weak = ui.as_weak();
    let session = state.clone();
    app.on_set_appearance(move |index| {
        let Some(ui) = weak.upgrade() else { return };
        let appearance = usize::try_from(index)
            .ok()
            .and_then(|index| Appearance::ALL.get(index))
            .copied()
            .unwrap_or_default();
        update(&ui, &session, |settings| settings.appearance = appearance);
    });

    let weak = ui.as_weak();
    let session = state.clone();
    app.on_set_check_open_items(move |enabled| {
        let Some(ui) = weak.upgrade() else { return };
        update(&ui, &session, |settings| {
            settings.check_open_items = enabled
        });
    });

    let weak = ui.as_weak();
    app.on_set_auto_updates(move |enabled| {
        let Some(ui) = weak.upgrade() else { return };
        update(&ui, &state, |settings| settings.auto_updates = enabled);
    });

    let weak = ui.as_weak();
    app.on_open_data_folder(move || {
        let Some(ui) = weak.upgrade() else { return };
        if let Err(error) = open::that_detached(&folder) {
            ui.notify(
                Tone::Error,
                tr!("Could not open the data folder: {0}", error),
            );
        }
    });
}
