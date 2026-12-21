//! Panel focus and maximize (`docs/QUESTIONS.md`, "Panel focus and
//! maximize"): Shift+1 to Shift+9 bring a panel to the front of the Edit
//! workspace and focus its group, in Premiere's order (Project, Source,
//! Timeline, Program, Effect Controls, Audio Track Mixer, Effects, Media
//! Browser, Audio Clip Mixer), and the backquote key fills the workspace
//! with the focused group until it is pressed again.

use super::PrismStudio;

/// Which tab a focus key brings to the front of its group.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Front {
    /// The group as it is.
    Group,
    /// The Source monitor, in front of the panels sharing its group.
    Source,
    /// A tab of the Source group, with the Effect Controls section when
    /// `clip`.
    Inspector(&'static str, bool),
    /// A tab of the Project group.
    Browser(&'static str),
}

/// Each focus command: its panel's name, the group it focuses and the tab
/// it brings to the front.
pub(super) const FOCUS: [(&str, &str, &str, Front); 9] = [
    (
        "panel.focus_project",
        "Project",
        "lower",
        Front::Browser("Media"),
    ),
    ("panel.focus_source", "Source", "upper", Front::Source),
    ("panel.focus_timeline", "Timeline", "timeline", Front::Group),
    ("panel.focus_program", "Program", "program", Front::Group),
    (
        "panel.focus_effect_controls",
        "Effect Controls",
        "upper",
        Front::Inspector("Properties", true),
    ),
    (
        "panel.focus_track_mixer",
        "Audio Track Mixer",
        "upper",
        Front::Inspector("Mixer", false),
    ),
    (
        "panel.focus_effects",
        "Effects",
        "lower",
        Front::Browser("Effects"),
    ),
    (
        "panel.focus_media_browser",
        "Media Browser",
        "lower",
        Front::Browser("Media Browser"),
    ),
    (
        "panel.focus_clip_mixer",
        "Audio Clip Mixer",
        "upper",
        Front::Inspector("Clip Mixer", false),
    ),
];

/// The name of the panel group `panel` (`upper`, `program`, `lower` or
/// `timeline`).
fn group_name(panel: &str) -> &'static str {
    FOCUS
        .iter()
        .find(|(_, _, group, _)| *group == panel)
        .map_or("Timeline", |(_, name, _, _)| *name)
}

/// Runs `panel.maximize` or one of the `panel.focus_*` commands.
pub(super) fn panel_command(command: &str, ui: &PrismStudio) -> Result<(), String> {
    if command == "panel.maximize" {
        if !ui.get_maximized_panel().is_empty() {
            ui.set_maximized_panel("".into());
            ui.set_feedback("Panels restored".into());
            return Ok(());
        }
        ui.set_active_workspace("EDIT".into());
        let panel = ui.get_focused_panel();
        ui.set_feedback(format!("{} maximized · press ` to restore", group_name(&panel)).into());
        ui.set_maximized_panel(panel);
        return Ok(());
    }
    let (_, name, group, front) = FOCUS
        .iter()
        .find(|(id, ..)| *id == command)
        .ok_or_else(|| format!("Unknown panel command {command}"))?;
    ui.set_active_workspace("EDIT".into());
    match *front {
        Front::Group => {}
        Front::Source => ui.set_inspector_open(false),
        Front::Inspector(tab, clip) => {
            ui.set_inspector_open(true);
            ui.set_inspector_tab(tab.into());
            if clip {
                ui.set_inspector_section("Clip".into());
            }
        }
        Front::Browser(tab) => ui.set_browser_tab(tab.into()),
    }
    ui.set_focused_panel((*group).into());
    // A maximized workspace shows the newly focused group instead.
    if !ui.get_maximized_panel().is_empty() {
        ui.set_maximized_panel((*group).into());
    }
    ui.set_feedback(format!("{name} focused").into());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{FOCUS, Front, panel_command};
    use crate::native_ui::PrismStudio;

    #[test]
    fn focus_moves_between_groups_and_maximize_follows_it() -> Result<(), Box<dyn std::error::Error>>
    {
        let ui = PrismStudio::new()?;
        ui.set_active_workspace("COLOUR".into());
        for (command, _, group, front) in FOCUS {
            panel_command(command, &ui)?;
            assert_eq!(ui.get_focused_panel().as_str(), group, "{command}");
            assert_eq!(ui.get_active_workspace().as_str(), "EDIT");
            match front {
                Front::Group => {}
                Front::Source => assert!(!ui.get_inspector_open()),
                Front::Inspector(tab, _) => {
                    assert!(ui.get_inspector_open());
                    assert_eq!(ui.get_inspector_tab().as_str(), tab);
                }
                Front::Browser(tab) => assert_eq!(ui.get_browser_tab().as_str(), tab),
            }
        }
        assert!(ui.get_maximized_panel().is_empty());

        panel_command("panel.focus_program", &ui)?;
        panel_command("panel.maximize", &ui)?;
        assert_eq!(ui.get_maximized_panel().as_str(), "program");
        panel_command("panel.focus_track_mixer", &ui)?;
        assert_eq!(ui.get_maximized_panel().as_str(), "upper");
        assert_eq!(ui.get_inspector_tab().as_str(), "Mixer");
        panel_command("panel.maximize", &ui)?;
        assert!(ui.get_maximized_panel().is_empty());
        assert!(panel_command("panel.focus_nowhere", &ui).is_err());
        Ok(())
    }
}
