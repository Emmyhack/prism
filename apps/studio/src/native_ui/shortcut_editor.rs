//! Changing keys in the Keyboard Shortcuts panel (#642): Change waits for
//! the next key press, which the keyboard hands to [`capture`]; Reset to
//! Defaults, Export… and Import… work on the current layout's changes.
//! The changes themselves live in `crate::custom_shortcuts`.

use super::{NativeExportRuntime, PrismStudio};
use crate::custom_shortcuts::{self, Keys};
use crate::edit_shortcuts::default_bindings;

fn premiere(ui: &PrismStudio) -> bool {
    ui.get_keyboard_preset().as_str() == "Premiere"
}

/// The current layout's default keys, in table order.
fn defaults(premiere: bool) -> Vec<Keys> {
    default_bindings(premiere)
        .iter()
        .map(crate::edit_shortcuts::Binding::default_keys)
        .collect()
}

/// The name of the binding whose default keys are `default`.
fn name_of(premiere: bool, default: &Keys) -> &'static str {
    default_bindings(premiere)
        .into_iter()
        .find(|binding| binding.default_keys() == *default)
        .map_or("", |binding| binding.name)
}

/// How `keys` read in the panel, such as `Ctrl/Cmd+Shift+k`.
fn label(keys: &Keys) -> String {
    let mut parts = Vec::new();
    if keys.primary {
        parts.push("Ctrl/Cmd");
    }
    if keys.shift {
        parts.push("Shift");
    }
    parts.push(&keys.key);
    parts.join("+")
}

/// Change: the next key press sets new keys for the binding `id`.
pub(super) fn start_change(ui: &PrismStudio, id: &str) {
    ui.set_shortcut_capture(id.into());
    ui.set_feedback("Press the new keys · Esc cancels · Delete clears the key".into());
}

/// Gives `keys` (None clears) to the binding `id` of the current layout.
fn change(ui: &PrismStudio, id: &str, keys: Option<Keys>) -> Result<(), String> {
    let premiere = premiere(ui);
    let defaults = defaults(premiere);
    let default = defaults
        .iter()
        .find(|default| default.id() == id)
        .ok_or("That shortcut is not in this layout")?
        .clone();
    let mut changes = custom_shortcuts::current();
    let taken = changes.assign(premiere, &defaults, &default, keys.clone());
    custom_shortcuts::replace(changes)?;
    super::project_edit::refresh_shortcuts(ui);
    let name = name_of(premiere, &default);
    ui.set_feedback(
        match (keys, taken) {
            (None, _) => format!("{name} has no keys now"),
            (Some(keys), Some(taken)) => format!(
                "{name} is now {} · {} has no keys now",
                label(&keys),
                name_of(premiere, &taken)
            ),
            (Some(keys), None) => format!("{name} is now {}", label(&keys)),
        }
        .into(),
    );
    Ok(())
}

/// A key press while a binding waits for new keys: Esc cancels, Delete or
/// Backspace alone clears, Alt is refused, anything else is assigned.
/// Returns whether the press was used (always, while waiting).
pub(super) fn capture(ui: &PrismStudio, key: &str, primary: bool, shift: bool, alt: bool) -> bool {
    let id = ui.get_shortcut_capture().to_string();
    if id.is_empty() {
        return false;
    }
    ui.set_shortcut_capture("".into());
    let outcome = match key {
        "Escape" => {
            ui.set_feedback("Shortcut unchanged".into());
            Ok(())
        }
        "Delete" | "Backspace" if !primary && !shift && !alt => change(ui, &id, None),
        _ if alt => Err("Shortcuts with Alt are not supported; the key is unchanged".to_owned()),
        _ => change(ui, &id, Some(Keys::new(key, primary, shift))),
    };
    if let Err(error) = outcome {
        ui.set_feedback(error.into());
    }
    true
}

impl NativeExportRuntime {
    /// Reset to Defaults: the current layout's changes go.
    pub(super) fn reset_shortcuts(ui: &PrismStudio) -> Result<(), String> {
        let premiere = premiere(ui);
        let mut changes = custom_shortcuts::current();
        changes.reset(premiere);
        custom_shortcuts::replace(changes)?;
        super::project_edit::refresh_shortcuts(ui);
        ui.set_feedback("Keyboard shortcuts reset to the layout's own keys".into());
        Ok(())
    }

    /// Export…: the changes as a JSON file.
    pub(super) fn export_shortcuts(ui: &PrismStudio) -> Result<(), String> {
        if let Some(path) = rfd::FileDialog::new()
            .set_title("Export Keyboard Shortcuts")
            .set_file_name("Prism Keyboard Shortcuts.json")
            .add_filter("Prism keyboard shortcuts", &["json"])
            .save_file()
        {
            custom_shortcuts::write(&path, &custom_shortcuts::current())?;
            ui.set_feedback("Exported keyboard shortcuts".into());
        }
        Ok(())
    }

    /// Import…: replaces the changes with a file's, if it is valid.
    pub(super) fn import_shortcuts(ui: &PrismStudio) -> Result<(), String> {
        if let Some(path) = rfd::FileDialog::new()
            .set_title("Import Keyboard Shortcuts")
            .add_filter("Prism keyboard shortcuts", &["json"])
            .pick_file()
        {
            import_from(ui, &path)?;
        }
        Ok(())
    }
}

/// Imports the changes in `path`, replacing the current ones.
pub(super) fn import_from(ui: &PrismStudio, path: &std::path::Path) -> Result<(), String> {
    let changes = custom_shortcuts::read(path)?;
    custom_shortcuts::replace(changes)?;
    super::project_edit::refresh_shortcuts(ui);
    ui.set_feedback("Imported keyboard shortcuts".into());
    Ok(())
}

#[cfg(test)]
mod tests {
    use crate::native_ui::active_sequence::set_active;
    use crate::native_ui::egui_ui::test_window::TestWindow;
    use crate::native_ui::project_edit::{insert_media_into_project, refresh_shortcuts};
    use crate::native_ui::toolkit::Model as _;
    use crate::native_ui::{
        NativeExportRuntime, PrismStudio, apply_project_summary, bind_editor_callbacks,
    };
    use egui::{Key, Modifiers};
    use prism_project::Project;
    use prism_timeline::RationalTime;
    use std::rc::Rc;

    type TestResult<T = ()> = Result<T, Box<dyn std::error::Error>>;

    fn keys_of(ui: &PrismStudio, name: &str) -> String {
        ui.get_shortcut_items()
            .iter()
            .find(|item| item.name.as_str() == name)
            .map(|item| item.keys.to_string())
            .unwrap_or_default()
    }

    #[test]
    #[allow(clippy::too_many_lines)]
    fn keys_change_clear_reset_and_import() -> TestResult {
        set_active(None);
        let folder =
            std::env::temp_dir().join(format!("prism-shortcut-editor-{}", std::process::id()));
        std::fs::create_dir_all(&folder)?;
        let mut project = Project::new("Keys");
        insert_media_into_project(
            &mut project,
            &folder.join("clip.mp4"),
            RationalTime::from_integer(2),
            true,
        )?;
        let path = folder.join("keys.prism");
        prism_persistence::save_atomic(&project, &path)?;
        let ui = PrismStudio::new()?;
        apply_project_summary(&ui, &project, &path);
        let runtime = Rc::new(NativeExportRuntime::new(Some(project), Some(path)));
        bind_editor_callbacks(&ui, &runtime);
        let window = TestWindow::new(&ui, &runtime)?;
        ui.set_active_workspace("EDIT".into());
        ui.set_keyboard_preset("Premiere".into());
        ui.set_inspector_open(true);
        ui.set_inspector_tab("Shortcuts".into());
        ui.set_shortcut_query("tool".into());
        refresh_shortcuts(&ui);
        window.draw("SHORTCUTS")?;
        assert_eq!(keys_of(&ui, "Razor tool"), "c");
        let ripple = keys_of(&ui, "Ripple Edit tool");
        assert_eq!(ripple, "b");

        // Change Razor to B: Ripple Edit loses it, and B now picks Razor.
        let change = window
            .named("Change the keys for Razor tool")
            .ok_or("no Change button")?;
        window.click(change)?;
        window.draw("SHORTCUTS_WAITING")?;
        assert!(!ui.get_shortcut_capture().is_empty());
        window.key(Key::B, Modifiers::NONE)?;
        assert_eq!(keys_of(&ui, "Razor tool"), "b", "{}", ui.get_feedback());
        assert_eq!(keys_of(&ui, "Ripple Edit tool"), "—");
        assert!(
            ui.get_feedback()
                .contains("Ripple Edit tool has no keys now"),
            "{}",
            ui.get_feedback()
        );
        window.draw("SHORTCUTS_CHANGED")?;
        ui.set_focused_panel("timeline".into());
        ui.set_active_tool("V".into());
        window.key(Key::B, Modifiers::NONE)?;
        assert_eq!(ui.get_active_tool().as_str(), "C", "B picks Razor now");
        ui.set_active_tool("V".into());
        window.key(Key::C, Modifiers::NONE)?;
        assert_eq!(ui.get_active_tool().as_str(), "V", "C does nothing now");

        // Esc leaves it; Delete clears it; Alt is refused.
        let change = window
            .named("Change the keys for Razor tool")
            .ok_or("no Change button")?;
        window.click(change)?;
        window.key(Key::Escape, Modifiers::NONE)?;
        assert_eq!(keys_of(&ui, "Razor tool"), "b");
        window.click(change)?;
        window.key(Key::R, Modifiers::ALT)?;
        assert_eq!(keys_of(&ui, "Razor tool"), "b", "Alt refused");
        window.click(change)?;
        window.key(Key::Delete, Modifiers::NONE)?;
        assert_eq!(keys_of(&ui, "Razor tool"), "—");

        // Export the changes, reset, then import them back.
        let exported = folder.join("mine.json");
        crate::custom_shortcuts::write(&exported, &crate::custom_shortcuts::current())?;
        ui.invoke_command_invoked("keyboard.reset".into());
        assert_eq!(keys_of(&ui, "Razor tool"), "c");
        assert_eq!(keys_of(&ui, "Ripple Edit tool"), "b");
        super::import_from(&ui, &exported)?;
        assert_eq!(keys_of(&ui, "Razor tool"), "—");
        assert_eq!(keys_of(&ui, "Ripple Edit tool"), "—");
        // A bad file changes nothing.
        std::fs::write(&exported, "{}")?;
        assert!(super::import_from(&ui, &exported).is_err());
        assert_eq!(keys_of(&ui, "Razor tool"), "—");
        // The Prism layout has its own keys, untouched.
        ui.set_keyboard_preset("Prism".into());
        assert!(
            crate::edit_shortcuts::bindings(false)
                .iter()
                .all(|binding| !binding.custom),
            "the Prism layout is untouched"
        );
        ui.invoke_command_invoked("keyboard.reset".into());
        ui.set_keyboard_preset("Premiere".into());
        ui.invoke_command_invoked("keyboard.reset".into());
        let _ = std::fs::remove_dir_all(&folder);
        Ok(())
    }

    /// Undo moved to Ctrl/⌘ U (#727): it undoes by the new keys in a
    /// workspace without the timeline too, Ctrl/⌘ Z no longer does, and
    /// the Edit menu shows the new keys.
    #[test]
    fn application_keys_follow_their_changes_everywhere() -> TestResult {
        set_active(None);
        let folder = std::env::temp_dir().join(format!("prism-app-keys-{}", std::process::id()));
        std::fs::create_dir_all(&folder)?;
        let mut project = Project::new("App keys");
        insert_media_into_project(
            &mut project,
            &folder.join("clip.mp4"),
            RationalTime::from_integer(2),
            true,
        )?;
        let path = folder.join("keys.prism");
        prism_persistence::save_atomic(&project, &path)?;
        let ui = PrismStudio::new()?;
        apply_project_summary(&ui, &project, &path);
        let runtime = Rc::new(NativeExportRuntime::new(Some(project), Some(path)));
        bind_editor_callbacks(&ui, &runtime);
        let window = TestWindow::new(&ui, &runtime)?;
        ui.set_active_workspace("EDIT".into());
        ui.set_keyboard_preset("Premiere".into());
        ui.set_inspector_open(true);
        ui.set_inspector_tab("Shortcuts".into());
        ui.set_shortcut_query("undo".into());
        refresh_shortcuts(&ui);
        window.draw("APP_KEYS")?;
        let change = window
            .named("Change the keys for Undo")
            .ok_or("no Change button")?;
        window.click(change)?;
        window.key(Key::U, Modifiers::COMMAND)?;
        assert_eq!(keys_of(&ui, "Undo"), "Ctrl/Cmd+u", "{}", ui.get_feedback());
        assert_eq!(
            crate::edit_shortcuts::menu_keys(true, "edit.undo").as_deref(),
            Some("Ctrl/⌘ U")
        );

        // An edit, then the Export workspace: Ctrl/⌘ Z leaves it, Ctrl/⌘ U
        // undoes it.
        runtime.handle("timeline.add_title", &ui)?;
        let depth = runtime.undo.borrow().len();
        ui.set_inspector_open(false);
        ui.set_active_workspace("EXPORT".into());
        window.draw("APP_KEYS_EXPORT")?;
        window.key(Key::Z, Modifiers::COMMAND)?;
        assert_eq!(runtime.undo.borrow().len(), depth, "Ctrl/⌘ Z is free now");
        window.key(Key::U, Modifiers::COMMAND)?;
        assert_eq!(
            runtime.undo.borrow().len(),
            depth - 1,
            "{}",
            ui.get_feedback()
        );
        // Save keeps its keys and works there too.
        ui.set_feedback("".into());
        window.key(Key::S, Modifiers::COMMAND)?;
        assert_eq!(ui.get_feedback().as_str(), "Project saved");

        ui.invoke_command_invoked("keyboard.reset".into());
        assert_eq!(
            crate::edit_shortcuts::menu_keys(true, "edit.undo").as_deref(),
            Some("Ctrl/⌘ Z")
        );
        let _ = std::fs::remove_dir_all(&folder);
        Ok(())
    }
}
