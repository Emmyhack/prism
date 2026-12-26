//! Saved libraries and favourite folders in the Libraries panel
//! (`docs/QUESTIONS.md`, "Saved libraries and credentials").

use super::shared_media::{LibrariesState, spawn_dav_list};
use crate::i18n::{tr, tr_with};
use crate::saved_libraries::{self, SavedLibrary};
use egui::Ui;

/// The saved libraries, read from their file the first time.
fn saved(state: &mut LibrariesState) -> &mut Vec<SavedLibrary> {
    state.saved.get_or_insert_with(|| {
        store()
            .and_then(|store| saved_libraries::load(&store).ok())
            .unwrap_or_default()
    })
}

/// Where libraries are kept; none during tests.
fn store() -> Option<std::path::PathBuf> {
    if cfg!(test) {
        None
    } else {
        saved_libraries::default_store()
    }
}

/// Writes the saved libraries, reporting a failure in the panel status.
fn persist(state: &mut LibrariesState) {
    let libraries = saved(state).clone();
    if let Some(store) = store()
        && let Err(error) = saved_libraries::save(&store, &libraries)
    {
        state.status = tr_with("Could not save libraries: {}", &error.to_string());
    }
}

/// Fills the connection fields from saved library `index`, with its
/// password from the Keychain when one is kept.
pub(super) fn open_saved(state: &mut LibrariesState, index: usize) {
    let Some(library) = saved(state).get(index).cloned() else {
        return;
    };
    state.active = Some(index);
    state.server.clone_from(&library.server);
    state.username.clone_from(&library.username);
    state.name_draft.clone_from(&library.name);
    state.password = saved_libraries::keychain_account(&library.server, &library.username)
        .and_then(|account| saved_libraries::recall_password(&account))
        .unwrap_or_default();
    state.remember = !state.password.is_empty();
    state.current_url.clear();
    state.status = tr_with("{} · press Connect", &library.name);
}

/// Saves the connection fields as a library named `state.name_draft`,
/// keeping the favourites of one it replaces.
pub(super) fn save_current(state: &mut LibrariesState) -> Result<(), String> {
    let name = state.name_draft.trim().to_owned();
    let favourites = saved(state)
        .iter()
        .find(|library| library.name.eq_ignore_ascii_case(&name))
        .map(|library| library.favourites.clone())
        .unwrap_or_default();
    let library = SavedLibrary {
        name: name.clone(),
        server: state.server.trim().to_owned(),
        username: state.username.trim().to_owned(),
        favourites: favourites
            .into_iter()
            .filter(|favourite| favourite.url.starts_with(state.server.trim()))
            .collect(),
    };
    let libraries = saved_libraries::with_saved(saved(state).clone(), library)?;
    state.active = libraries
        .iter()
        .position(|library| library.name.eq_ignore_ascii_case(&name));
    state.saved = Some(libraries);
    persist(state);
    state.status = tr_with("Saved library {}", &name);
    Ok(())
}

/// Forgets the library in use and its kept password.
pub(super) fn remove_current(state: &mut LibrariesState) {
    let Some(index) = state.active.take() else {
        return;
    };
    let libraries = saved(state);
    if index >= libraries.len() {
        return;
    }
    let library = libraries.remove(index);
    if let Some(account) = saved_libraries::keychain_account(&library.server, &library.username) {
        saved_libraries::forget_password(&account);
    }
    persist(state);
    state.status = tr_with("Removed library {}", &library.name);
}

/// Adds the folder being browsed to the library in use's favourites.
pub(super) fn add_favourite(state: &mut LibrariesState) -> Result<(), String> {
    let first = || tr("Save this library first").into_owned();
    let index = state.active.ok_or_else(first)?;
    let url = state.current_url.clone();
    saved(state)
        .get_mut(index)
        .ok_or_else(first)?
        .add_favourite(&url)?;
    persist(state);
    state.status = tr("Added to favourites").into_owned();
    Ok(())
}

/// With Remember ticked, keeps the password in the Keychain; unticked,
/// removes one kept before.
pub(super) fn remember_if_asked(state: &mut LibrariesState) {
    if !saved_libraries::can_remember_passwords() {
        return;
    }
    let Some(account) = saved_libraries::keychain_account(&state.server, &state.username) else {
        return;
    };
    if !state.remember {
        saved_libraries::forget_password(&account);
    } else if !state.password.is_empty()
        && let Err(error) = saved_libraries::remember_password(&account, &state.password)
    {
        state.status = error;
    }
}

/// Library picker, its name field, and Save and Remove.
pub(super) fn saved_library_bar(ui: &mut Ui, state: &mut LibrariesState) {
    let names: Vec<String> = saved(state).iter().map(|l| l.name.clone()).collect();
    ui.horizontal_wrapped(|ui| {
        let shown = state
            .active
            .and_then(|index| names.get(index))
            .map_or_else(|| tr("New connection").into_owned(), String::clone);
        let mut chosen = None;
        egui::ComboBox::from_id_salt("saved-library")
            .selected_text(shown)
            .show_ui(ui, |ui| {
                if ui
                    .selectable_label(state.active.is_none(), tr("New connection"))
                    .clicked()
                {
                    state.active = None;
                }
                for (index, name) in names.iter().enumerate() {
                    if ui
                        .selectable_label(state.active == Some(index), name)
                        .clicked()
                    {
                        chosen = Some(index);
                    }
                }
            });
        if let Some(index) = chosen {
            open_saved(state, index);
        }
        ui.add(
            egui::TextEdit::singleline(&mut state.name_draft)
                .hint_text(tr("Library name"))
                .desired_width(120.0),
        );
        let can_save = !state.name_draft.trim().is_empty() && state.server.starts_with("https://");
        if ui
            .add_enabled(can_save, egui::Button::new(tr("Save Library")))
            .on_hover_text(tr("Keep this address and user name (not the password)"))
            .clicked()
            && let Err(error) = save_current(state)
        {
            state.status = error;
        }
        if ui
            .add_enabled(state.active.is_some(), egui::Button::new(tr("Remove")))
            .clicked()
        {
            remove_current(state);
        }
    });
}

/// The library in use's favourite folders, and Add Favourite for the
/// folder being browsed.
pub(super) fn favourites_bar(ui: &mut Ui, state: &mut LibrariesState) {
    let Some(index) = state.active else {
        return;
    };
    let favourites = saved(state)
        .get(index)
        .map(|library| library.favourites.clone())
        .unwrap_or_default();
    ui.horizontal(|ui| {
        let mut chosen = None;
        egui::ComboBox::from_id_salt("library-favourites")
            .selected_text(tr_with("★ Favourites ({})", &favourites.len().to_string()))
            .show_ui(ui, |ui| {
                for favourite in &favourites {
                    if ui
                        .selectable_label(favourite.url == state.current_url, &favourite.name)
                        .on_hover_text(&favourite.url)
                        .clicked()
                    {
                        chosen = Some(favourite.url.clone());
                    }
                }
            });
        if let Some(url) = chosen
            && state.receiver.is_none()
        {
            state.current_url = url;
            spawn_dav_list(state);
        }
        let known = favourites.iter().any(|f| f.url == state.current_url);
        if ui
            .add_enabled(!known, egui::Button::new(tr("Add Favourite")))
            .clicked()
            && let Err(error) = add_favourite(state)
        {
            state.status = error;
        }
    });
}

#[cfg(test)]
mod tests {
    use super::{add_favourite, open_saved, remove_current, save_current};
    use crate::native_ui::egui_ui::shared_media::LibrariesState;

    #[test]
    fn libraries_are_saved_opened_favourited_and_removed() -> Result<(), String> {
        let mut state = LibrariesState::default();
        state.server = "https://cloud.example/remote.php/dav/files/ada/".to_owned();
        state.username = "ada".to_owned();
        state.password = "secret".to_owned();
        assert!(add_favourite(&mut state).is_err(), "needs a saved library");
        state.name_draft = "Studio".to_owned();
        save_current(&mut state)?;
        assert_eq!(state.active, Some(0));
        state.current_url = "https://cloud.example/remote.php/dav/files/ada/Shoots/".to_owned();
        add_favourite(&mut state)?;
        // Saving again under the same name keeps the favourites.
        save_current(&mut state)?;
        let saved = state.saved.clone().unwrap_or_default();
        assert_eq!(saved.len(), 1);
        assert_eq!(saved[0].favourites[0].name, "Shoots");

        let mut fresh = LibrariesState::default();
        fresh.saved = Some(saved);
        open_saved(&mut fresh, 0);
        assert_eq!(fresh.username, "ada");
        assert!(fresh.password.is_empty(), "no Keychain during tests");
        remove_current(&mut fresh);
        assert_eq!(fresh.saved.map(|s| s.len()), Some(0));
        Ok(())
    }

    /// The Libraries panel shows the saved library, its favourites and the
    /// password controls.
    #[test]
    fn the_libraries_panel_draws_saved_libraries() -> Result<(), Box<dyn std::error::Error>> {
        use crate::native_ui::egui_ui::offscreen::{Offscreen, snapshot};
        use crate::native_ui::egui_ui::tests::{settle, studio};
        let studio = studio()?;
        studio.ui.set_active_workspace("EDIT".into());
        studio.ui.set_browser_tab("Libraries".into());
        {
            let mut state = studio.libraries.borrow_mut();
            state.server = "https://cloud.example/remote.php/dav/files/ada/".to_owned();
            state.username = "ada".to_owned();
            state.name_draft = "Studio cloud".to_owned();
            save_current(&mut state)?;
            state.current_url = "https://cloud.example/remote.php/dav/files/ada/Shoots/".to_owned();
            add_favourite(&mut state)?;
        }
        let mut screen = Offscreen::new(1440, 900, 1.0)?;
        let image = settle(&mut screen, &studio, 3)?;
        snapshot(&image, "LIBRARIES");
        let state = studio.libraries.borrow();
        assert_eq!(state.active, Some(0));
        assert_eq!(state.saved.as_ref().map(Vec::len), Some(1));
        Ok(())
    }
}
