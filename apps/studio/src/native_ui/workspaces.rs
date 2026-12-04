//! Workspace presets: named arrangements of the Edit workspace (which layout,
//! which panel is in front in the Source and Project groups, how tall the
//! monitors are). Choosing one arranges the panels; Save Layout keeps the
//! arrangement with the project, and the name is remembered for the menus.

use super::PrismStudio;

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
        ..preset(
            "colour",
            "Colour",
            "Editing",
            Some("Scopes"),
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
            "Text",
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
                "Properties" | "Mixer" | "Scopes" | "Timecode" | "Shortcuts"
            )));
            assert!(matches!(
                preset.browser,
                "Media"
                    | "Markers"
                    | "Captions"
                    | "Text"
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
        assert_eq!(ui.get_inspector_tab().as_str(), "Scopes");
        assert_eq!(ui.get_program_scope_mode(), 3);
        assert_eq!(ui.get_browser_tab().as_str(), "Effects");
        // Saved and reopened, the arrangement and its name come back.
        let saved = crate::native_ui::capture_view(&ui);
        saved.validate()?;
        super::workspace_command("workspace.review", &ui)?;
        assert!(!ui.get_inspector_open(), "Review shows the Source monitor");
        assert_eq!(ui.get_browser_tab().as_str(), "Markers");
        crate::native_ui::apply_view(&ui, &saved);
        assert_eq!(ui.get_workspace_name().as_str(), "Colour");
        assert_eq!(ui.get_inspector_tab().as_str(), "Scopes");
        assert!(super::workspace_command("workspace.nonsense", &ui).is_err());
        Ok(())
    }
}
