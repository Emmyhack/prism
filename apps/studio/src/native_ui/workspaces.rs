//! Workspace presets: named arrangements of the Edit workspace (which layout,
//! which panel is in front in the Source and Project groups, how tall the
//! monitors are). Choosing one arranges the panels; Save Layout keeps the
//! arrangement with the project, and the name is remembered for the menus.

use super::toolkit::Model;
use super::{NativeExportRuntime, PrismStudio};
use crate::saved_workspaces::{self, SavedWorkspace};

/// One preset: its id, name and arrangement.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Preset {
    /// The `workspace.<id>` command suffix.
    pub(super) id: &'static str,
    /// The name shown in menus and saved with the view.
    pub(super) name: &'static str,
    /// "Editing" or "Assembly" geometry.
    pub(super) layout: &'static str,
    /// The Source group's front panel, or `None` for the Source monitor.
    pub(super) upper: Option<&'static str>,
    /// Effect Controls' section, when it changes.
    pub(super) section: Option<&'static str>,
    /// The Project group's front tab.
    pub(super) browser: &'static str,
    /// Monitor height in points.
    pub(super) monitor_height: f32,
    /// The scope shown, when it changes.
    pub(super) scope_mode: Option<i32>,
    /// Whether the scope is drawn over Program, when it changes.
    pub(super) scope_overlay: Option<bool>,
}

const fn preset(
    id: &'static str,
    name: &'static str,
    layout: &'static str,
    upper: Option<&'static str>,
    browser: &'static str,
    monitor_height: f32,
) -> Preset {
    Preset {
        id,
        name,
        layout,
        upper,
        section: None,
        browser,
        monitor_height,
        scope_mode: None,
        scope_overlay: None,
    }
}

/// Every preset, in menu order.
pub(super) const PRESETS: [Preset; 8] = [
    preset(
        "editing",
        "Editing",
        "Editing",
        Some("Properties"),
        "Media",
        330.0,
    ),
    preset("assembly", "Assembly", "Assembly", None, "Media", 330.0),
    preset("audio", "Audio", "Editing", Some("Mixer"), "Media", 300.0),
    Preset {
        scope_mode: Some(3),
        scope_overlay: Some(true),
        ..preset(
            "colour",
            "Colour",
            "Editing",
            Some("Colour"),
            "Effects",
            420.0,
        )
    },
    preset(
        "effects",
        "Effects",
        "Editing",
        Some("Properties"),
        "Effects",
        330.0,
    ),
    Preset {
        section: Some("Title"),
        ..preset(
            "captions",
            "Captions and Graphics",
            "Editing",
            Some("Properties"),
            "Graphics",
            360.0,
        )
    },
    preset("review", "Review", "Editing", None, "Markers", 480.0),
    preset("logging", "Logging", "Assembly", None, "Metadata", 360.0),
];

/// The preset with command id `id`.
pub(super) fn preset_by_id(id: &str) -> Option<&'static Preset> {
    PRESETS.iter().find(|preset| preset.id == id)
}

/// The current arrangement, saved under `name`.
fn current(ui: &PrismStudio, name: &str) -> SavedWorkspace {
    SavedWorkspace {
        name: name.to_owned(),
        layout: ui.get_layout_preset().to_string(),
        upper: ui
            .get_inspector_open()
            .then(|| ui.get_inspector_tab().to_string()),
        section: ui.get_inspector_section().to_string(),
        browser: ui.get_browser_tab().to_string(),
        monitor_height: ui.get_monitor_height(),
        scope_mode: ui.get_program_scope_mode(),
    }
}

/// Arranges the panels as saved workspace `saved`.
fn apply_saved(ui: &PrismStudio, saved: &SavedWorkspace) {
    let window = ui
        .window()
        .size()
        .to_logical(ui.window().scale_factor())
        .height;
    ui.set_active_workspace("EDIT".into());
    ui.set_workspace_name(saved.name.as_str().into());
    ui.set_layout_preset(saved.layout.as_str().into());
    ui.set_monitor_height(
        saved
            .monitor_height
            .clamp(220.0, (window - 360.0).max(220.0)),
    );
    match &saved.upper {
        Some(tab) => {
            ui.set_inspector_open(true);
            ui.set_inspector_tab(tab.as_str().into());
        }
        None => ui.set_inspector_open(false),
    }
    ui.set_inspector_section(saved.section.as_str().into());
    ui.set_browser_tab(saved.browser.as_str().into());
    ui.set_program_scope_mode(saved.scope_mode);
}

fn merge_workspaces(
    mut saved: Vec<SavedWorkspace>,
    imported: Vec<SavedWorkspace>,
) -> Result<Vec<SavedWorkspace>, String> {
    if saved.len() + imported.len() > saved_workspaces::LIMIT {
        return Err(format!(
            "Up to {} workspaces can be saved. Delete a saved workspace before importing.",
            saved_workspaces::LIMIT
        ));
    }
    for mut workspace in imported {
        let original_name = std::mem::take(&mut workspace.name);
        let base = original_name.trim();
        let in_use = |name: &str| {
            PRESETS
                .iter()
                .any(|preset| preset.name.eq_ignore_ascii_case(name))
                || saved
                    .iter()
                    .any(|saved| saved.name.eq_ignore_ascii_case(name))
        };
        if in_use(base) {
            for number in 2.. {
                let suffix = format!(" ({number})");
                let prefix: String = base.chars().take(40 - suffix.len()).collect();
                let candidate = format!("{prefix}{suffix}");
                if !in_use(&candidate) {
                    workspace.name = candidate;
                    break;
                }
            }
        } else {
            base.clone_into(&mut workspace.name);
        }
        saved.push(workspace);
    }
    Ok(saved)
}

impl NativeExportRuntime {
    fn saved_workspaces(&self) -> Result<Vec<SavedWorkspace>, String> {
        match self.workspace_store.borrow().as_deref() {
            Some(store) => saved_workspaces::load(store).map_err(|error| error.to_string()),
            None => Ok(Vec::new()),
        }
    }

    /// Lists the saved workspaces' names for the menus.
    pub(super) fn refresh_saved_workspaces(&self, ui: &PrismStudio) {
        let names: Vec<super::toolkit::SharedString> = self
            .saved_workspaces()
            .unwrap_or_default()
            .into_iter()
            .map(|saved| saved.name.into())
            .collect();
        ui.set_custom_workspaces(super::toolkit::list(names));
    }

    /// `workspace.save_dialog`, `workspace.save`, `workspace.saved.N` and
    /// `workspace.delete.N`; anything else is a preset.
    pub(super) fn workspace_command(&self, command: &str, ui: &PrismStudio) -> Result<(), String> {
        let index = |prefix: &str| {
            command
                .strip_prefix(prefix)
                .and_then(|index| index.parse::<usize>().ok())
        };
        if command == "workspace.save_dialog" {
            let count = ui.get_custom_workspaces().row_count();
            ui.set_workspace_save_name(format!("Workspace {}", count + 1).into());
            ui.set_workspace_save_open(true);
            return Ok(());
        }
        if command == "workspace.save" {
            return self.save_workspace(ui);
        }
        if command == "workspace.export" {
            return Self::export_workspace(ui);
        }
        if command == "workspace.import" {
            return self.import_workspaces(ui);
        }
        if let Some(index) = index("workspace.saved.") {
            let saved = self.saved_workspaces()?;
            let saved = saved
                .get(index)
                .ok_or("That workspace is no longer saved")?;
            apply_saved(ui, saved);
            ui.set_feedback(format!("{} workspace", saved.name).into());
            return Ok(());
        }
        if let Some(index) = index("workspace.delete.") {
            let mut saved = self.saved_workspaces()?;
            if index >= saved.len() {
                return Err("That workspace is no longer saved".to_owned());
            }
            let removed = saved.remove(index);
            self.store_workspaces(&saved)?;
            self.refresh_saved_workspaces(ui);
            ui.set_feedback(format!("Deleted the {} workspace", removed.name).into());
            return Ok(());
        }
        workspace_command(command, ui)
    }

    fn export_workspace(ui: &PrismStudio) -> Result<(), String> {
        let name = ui.get_workspace_name();
        let workspace = current(ui, &name);
        if !workspace.is_valid() {
            return Err("The current workspace cannot be exported".to_owned());
        }
        if let Some(path) = rfd::FileDialog::new()
            .set_title("Export Workspace")
            .set_file_name("Workspace.prism-workspace.json")
            .add_filter("Prism workspace", &["json"])
            .save_file()
        {
            saved_workspaces::export(&path, &workspace).map_err(|error| error.to_string())?;
            ui.set_feedback("Exported workspace".into());
        }
        Ok(())
    }

    fn import_workspaces(&self, ui: &PrismStudio) -> Result<(), String> {
        let Some(path) = rfd::FileDialog::new()
            .set_title("Import Workspace")
            .add_filter("Prism workspace", &["json"])
            .pick_file()
        else {
            return Ok(());
        };
        let imported = saved_workspaces::load(&path).map_err(|error| error.to_string())?;
        if imported.is_empty() {
            return Err("The file contains no valid workspaces".to_owned());
        }
        let saved = merge_workspaces(self.saved_workspaces()?, imported)?;
        self.store_workspaces(&saved)?;
        self.refresh_saved_workspaces(ui);
        ui.set_feedback("Imported workspace layouts".into());
        Ok(())
    }

    fn store_workspaces(&self, saved: &[SavedWorkspace]) -> Result<(), String> {
        let store = self
            .workspace_store
            .borrow()
            .clone()
            .ok_or("No folder to save workspaces in")?;
        saved_workspaces::save(&store, saved).map_err(|error| error.to_string())
    }

    /// Saves the current arrangement under the name in the Save Workspace
    /// dialog; a preset's name is refused, a saved one's is replaced.
    fn save_workspace(&self, ui: &PrismStudio) -> Result<(), String> {
        let name = ui.get_workspace_save_name().trim().to_owned();
        if name.is_empty() {
            return Err("Give the workspace a name".to_owned());
        }
        if PRESETS
            .iter()
            .any(|preset| preset.name.eq_ignore_ascii_case(&name))
        {
            return Err(format!(
                "{name} is a built-in workspace; choose another name"
            ));
        }
        let workspace = current(ui, &name);
        if !workspace.is_valid() {
            return Err("Names can be up to 40 characters".to_owned());
        }
        let saved = saved_workspaces::with_saved(self.saved_workspaces()?, workspace)?;
        self.store_workspaces(&saved)?;
        ui.set_workspace_name(name.as_str().into());
        ui.set_workspace_save_open(false);
        self.refresh_saved_workspaces(ui);
        ui.set_feedback(format!("Saved the {name} workspace").into());
        Ok(())
    }
}

/// `workspace.<id>`: arranges the Edit workspace as preset `<id>`.
pub(super) fn workspace_command(command: &str, ui: &PrismStudio) -> Result<(), String> {
    let preset = command
        .strip_prefix("workspace.")
        .and_then(preset_by_id)
        .ok_or("Unknown workspace")?;
    apply_preset(ui, preset);
    ui.set_feedback(format!("{} workspace", preset.name).into());
    Ok(())
}

/// Arranges the panels as `preset`, keeping the monitors within the window.
pub(super) fn apply_preset(ui: &PrismStudio, preset: &Preset) {
    let window = ui
        .window()
        .size()
        .to_logical(ui.window().scale_factor())
        .height;
    ui.set_active_workspace("EDIT".into());
    ui.set_workspace_name(preset.name.into());
    ui.set_layout_preset(preset.layout.into());
    ui.set_monitor_height(
        preset
            .monitor_height
            .clamp(220.0, (window - 360.0).max(220.0)),
    );
    match preset.upper {
        Some(tab) => {
            ui.set_inspector_open(true);
            ui.set_inspector_tab(tab.into());
        }
        None => ui.set_inspector_open(false),
    }
    if let Some(section) = preset.section {
        ui.set_inspector_section(section.into());
    }
    ui.set_browser_tab(preset.browser.into());
    if let Some(mode) = preset.scope_mode {
        ui.set_program_scope_mode(mode);
    }
    if let Some(overlay) = preset.scope_overlay {
        ui.set_show_monitor_scope(overlay);
    }
}

#[cfg(test)]
mod tests {
    use super::{PRESETS, preset_by_id};

    #[test]
    fn presets_have_unique_ids_and_use_panels_that_exist() {
        let ids: std::collections::BTreeSet<_> = PRESETS.iter().map(|preset| preset.id).collect();
        assert_eq!(ids.len(), PRESETS.len());
        for preset in PRESETS {
            assert!(
                matches!(preset.layout, "Editing" | "Assembly"),
                "{}",
                preset.name
            );
            assert!(preset.upper.is_none_or(|tab| matches!(
                tab,
                "Properties"
                    | "Mixer"
                    | "Colour"
                    | "Scopes"
                    | "Timecode"
                    | "Reference"
                    | "Clip Mixer"
                    | "Shortcuts"
            )));
            assert!(matches!(
                preset.browser,
                "Media"
                    | "Markers"
                    | "Captions"
                    | "Text"
                    | "Graphics"
                    | "Media Browser"
                    | "Effects"
                    | "Metadata"
                    | "Info"
                    | "History"
                    | "Jobs"
            ));
            assert!((220.0..=4096.0).contains(&preset.monitor_height));
        }
        assert_eq!(
            preset_by_id("colour").map(|preset| preset.scope_mode),
            Some(Some(3))
        );
    }

    #[test]
    fn a_preset_arranges_the_panels_and_survives_a_saved_view()
    -> Result<(), Box<dyn std::error::Error>> {
        let ui = crate::native_ui::PrismStudio::new()?;
        super::workspace_command("workspace.colour", &ui)?;
        assert_eq!(ui.get_active_workspace().as_str(), "EDIT");
        assert_eq!(ui.get_workspace_name().as_str(), "Colour");
        assert!(ui.get_inspector_open());
        assert_eq!(ui.get_inspector_tab().as_str(), "Colour");
        assert_eq!(ui.get_program_scope_mode(), 3);
        assert!(ui.get_show_monitor_scope(), "the parade stays in view");
        assert_eq!(ui.get_browser_tab().as_str(), "Effects");
        // Saved and reopened, the arrangement and its name come back.
        let saved = crate::native_ui::capture_view(&ui);
        saved.validate()?;
        super::workspace_command("workspace.review", &ui)?;
        assert!(!ui.get_inspector_open(), "Review shows the Source monitor");
        assert_eq!(ui.get_browser_tab().as_str(), "Markers");
        crate::native_ui::apply_view(&ui, &saved);
        assert_eq!(ui.get_workspace_name().as_str(), "Colour");
        assert_eq!(ui.get_inspector_tab().as_str(), "Colour");
        assert!(super::workspace_command("workspace.nonsense", &ui).is_err());
        Ok(())
    }

    #[test]
    fn your_own_workspaces_save_apply_replace_and_delete() -> Result<(), Box<dyn std::error::Error>>
    {
        use crate::native_ui::toolkit::Model;
        let ui = crate::native_ui::PrismStudio::new()?;
        let runtime = crate::native_ui::NativeExportRuntime::new(None, None);
        let folder =
            std::env::temp_dir().join(format!("prism-own-workspaces-{}", std::process::id()));
        *runtime.workspace_store.borrow_mut() = Some(folder.join("workspaces.json"));
        runtime.handle("workspace.audio", &ui)?;
        ui.set_browser_tab("Markers".into());
        runtime.handle("workspace.save_dialog", &ui)?;
        assert!(ui.get_workspace_save_open());
        assert_eq!(ui.get_workspace_save_name().as_str(), "Workspace 1");
        ui.set_workspace_save_name("colour".into());
        assert!(
            runtime.handle("workspace.save", &ui).is_err(),
            "a preset's name"
        );
        ui.set_workspace_save_name("  ".into());
        assert!(runtime.handle("workspace.save", &ui).is_err(), "no name");
        ui.set_workspace_save_name("Interviews".into());
        runtime.handle("workspace.save", &ui)?;
        assert!(!ui.get_workspace_save_open());
        assert_eq!(ui.get_workspace_name().as_str(), "Interviews");
        assert_eq!(
            ui.get_custom_workspaces()
                .iter()
                .map(|name| name.to_string())
                .collect::<Vec<_>>(),
            ["Interviews"]
        );
        // Another preset, then the saved one brings its arrangement back.
        runtime.handle("workspace.colour", &ui)?;
        runtime.handle("workspace.saved.0", &ui)?;
        assert_eq!(ui.get_workspace_name().as_str(), "Interviews");
        assert_eq!(ui.get_inspector_tab().as_str(), "Mixer");
        assert_eq!(ui.get_browser_tab().as_str(), "Markers");
        // Saving under the same name in any case replaces it.
        ui.set_browser_tab("Metadata".into());
        ui.set_workspace_save_name("INTERVIEWS".into());
        runtime.handle("workspace.save", &ui)?;
        assert_eq!(ui.get_custom_workspaces().row_count(), 1);
        // A fresh runtime reads the same file, as Studio does at launch.
        let again = crate::native_ui::NativeExportRuntime::new(None, None);
        *again.workspace_store.borrow_mut() = runtime.workspace_store.borrow().clone();
        again.refresh_saved_workspaces(&ui);
        assert_eq!(ui.get_custom_workspaces().row_count(), 1);
        runtime.handle("workspace.colour", &ui)?;
        runtime.handle("workspace.saved.0", &ui)?;
        assert_eq!(ui.get_browser_tab().as_str(), "Metadata");
        runtime.handle("workspace.delete.0", &ui)?;
        assert_eq!(ui.get_custom_workspaces().row_count(), 0);
        assert!(runtime.handle("workspace.saved.0", &ui).is_err());
        std::fs::remove_dir_all(folder)?;
        Ok(())
    }
}
