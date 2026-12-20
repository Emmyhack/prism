//! Panel focus and maximize (`docs/QUESTIONS.md`, "Panel focus and
//! maximize"): Shift+1 to Shift+4 bring the Project group, the Source
//! group, the Timeline and the Program monitor to the front of the Edit
//! workspace, and the backquote key fills the workspace with the focused
//! group until it is pressed again.

use super::PrismStudio;

/// Each focus command, the panel group it focuses and the group's name.
pub(super) const FOCUS: [(&str, &str, &str); 4] = [
    ("panel.focus_project", "lower", "Project"),
    ("panel.focus_source", "upper", "Source"),
    ("panel.focus_timeline", "timeline", "Timeline"),
    ("panel.focus_program", "program", "Program"),
];

/// The name of the panel group `panel` (`upper`, `program`, `lower` or
/// `timeline`).
fn group_name(panel: &str) -> &'static str {
    FOCUS
        .iter()
        .find(|(_, id, _)| *id == panel)
        .map_or("Timeline", |(_, _, name)| *name)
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
    let (_, panel, name) = FOCUS
        .iter()
        .find(|(id, _, _)| *id == command)
        .ok_or_else(|| format!("Unknown panel command {command}"))?;
    ui.set_active_workspace("EDIT".into());
    ui.set_focused_panel((*panel).into());
    // A maximized workspace shows the newly focused group instead.
    if !ui.get_maximized_panel().is_empty() {
        ui.set_maximized_panel((*panel).into());
    }
    ui.set_feedback(format!("{name} focused").into());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{FOCUS, panel_command};
    use crate::native_ui::PrismStudio;

    #[test]
    fn focus_moves_between_groups_and_maximize_follows_it() -> Result<(), Box<dyn std::error::Error>>
    {
        let ui = PrismStudio::new()?;
        ui.set_active_workspace("COLOUR".into());
        for (command, panel, _) in FOCUS {
            panel_command(command, &ui)?;
            assert_eq!(ui.get_focused_panel().as_str(), panel);
            assert_eq!(ui.get_active_workspace().as_str(), "EDIT");
        }
        assert!(ui.get_maximized_panel().is_empty());

        panel_command("panel.maximize", &ui)?;
        assert_eq!(ui.get_maximized_panel().as_str(), "program");
        panel_command("panel.focus_timeline", &ui)?;
        assert_eq!(ui.get_maximized_panel().as_str(), "timeline");
        panel_command("panel.maximize", &ui)?;
        assert!(ui.get_maximized_panel().is_empty());
        assert!(panel_command("panel.focus_nowhere", &ui).is_err());
        Ok(())
    }
}
