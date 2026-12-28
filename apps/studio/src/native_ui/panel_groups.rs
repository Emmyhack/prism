//! Panel groups (#662): which of the Edit workspace's two tabbed groups,
//! the Source group (`upper`) or the Project group (`lower`), each panel
//! sits in. Dragging a tab onto the other group moves its panel there; the
//! Source monitor and the Project panel anchor their groups. Only panels
//! away from their home group are stored, and they are saved with the
//! workspace.

use super::PrismStudio;
use std::collections::BTreeMap;

/// The Source group's panels other than its anchor, the Source monitor,
/// by tab ID.
pub(crate) const UPPER: [&str; 10] = [
    "Properties",
    "Mixer",
    "Colour",
    "Scopes",
    "Sound",
    "Timecode",
    "Clip Mixer",
    "Selection Properties",
    "Reference",
    "Shortcuts",
];

/// The Project group's panels other than its anchor, the Project panel
/// (`Media`), by tab ID.
pub(crate) const LOWER: [&str; 14] = [
    "Markers",
    "Captions",
    "Text",
    "Effects",
    "Metadata",
    "Info",
    "History",
    "Events",
    "Sequence Index",
    "Prism Stock",
    "Libraries",
    "Jobs",
    "Media Browser",
    "Graphics",
];

/// The group a panel belongs to when nothing has moved it, or `None` for
/// an anchor or an unknown ID.
pub(crate) fn home(id: &str) -> Option<&'static str> {
    if UPPER.contains(&id) {
        Some("upper")
    } else if LOWER.contains(&id) {
        Some("lower")
    } else {
        None
    }
}

/// Whether `id` names a panel that can move between groups.
pub(crate) fn movable(id: &str) -> bool {
    home(id).is_some()
}

/// The group `id` sits in now: where it was moved, else its home. The
/// anchors answer for their own groups.
pub(crate) fn group_of(ui: &PrismStudio, id: &str) -> &'static str {
    match id {
        "Source" => "upper",
        "Media" => "lower",
        _ => match ui.get_moved_panels().get(id).map(String::as_str) {
            Some("upper") => "upper",
            Some("lower") => "lower",
            _ => home(id).unwrap_or("upper"),
        },
    }
}

/// Whether the stored moves are well formed: known panels, each moved
/// to the group it does not belong to.
pub(crate) fn valid(moves: &BTreeMap<String, String>) -> bool {
    moves.len() <= UPPER.len() + LOWER.len()
        && moves.iter().all(|(id, group)| {
            home(id).is_some_and(|home| home != group)
                && ["upper", "lower"].contains(&group.as_str())
        })
}

/// Brings `id` to the front of the group it sits in, and focuses that
/// group.
pub(crate) fn bring_forward(ui: &PrismStudio, id: &str) {
    if group_of(ui, id) == "upper" {
        ui.set_inspector_open(true);
        ui.set_inspector_tab(id.into());
        ui.set_focused_panel("upper".into());
    } else {
        ui.set_browser_tab(id.into());
        ui.set_focused_panel("lower".into());
    }
}

/// Moves `id` into `group` (`upper` or `lower`) and brings it forward
/// there. Returns whether it moved.
pub(crate) fn move_panel(ui: &PrismStudio, id: &str, group: &str) -> bool {
    let Some(home) = home(id) else {
        return false;
    };
    if !["upper", "lower"].contains(&group) || group_of(ui, id) == group {
        return false;
    }
    let leaving_upper = group == "lower";
    let mut moves = ui.get_moved_panels();
    if group == home {
        moves.remove(id);
    } else {
        moves.insert(id.to_owned(), group.to_owned());
    }
    ui.set_moved_panels(moves);
    // The group it left shows its anchor if the panel was in front there.
    if leaving_upper && ui.get_inspector_tab().as_str() == id {
        ui.set_inspector_open(false);
    } else if !leaving_upper && ui.get_browser_tab().as_str() == id {
        ui.set_browser_tab("Media".into());
    }
    bring_forward(ui, id);
    true
}

/// Moves the panel whose tab, labelled `label`, was dropped on `group`,
/// and says so.
pub(crate) fn dropped(ui: &PrismStudio, id: &str, label: &str, group: &str) {
    if move_panel(ui, id, group) {
        let name = if group == "upper" {
            "Source"
        } else {
            "Project"
        };
        ui.set_feedback(format!("{label} moved to the {name} group").into());
    }
}

/// Returns every panel to its home group.
pub(crate) fn reset(ui: &PrismStudio) {
    ui.set_moved_panels(BTreeMap::new());
    follow(ui);
}

/// Keeps each group's front tab in that group. Menus, focus keys and
/// commands name the panel they bring forward by its home group's
/// property (`inspector_tab` or `browser_tab`); a panel since moved to
/// the other group is brought forward there instead.
pub(crate) fn follow(ui: &PrismStudio) {
    let browser = ui.get_browser_tab().to_string();
    if group_of(ui, &browser) == "upper" && movable(&browser) {
        ui.set_browser_tab("Media".into());
        ui.set_inspector_open(true);
        ui.set_inspector_tab(browser.into());
    }
    let inspector = ui.get_inspector_tab().to_string();
    if ui.get_inspector_open() && movable(&inspector) && group_of(ui, &inspector) == "lower" {
        ui.set_inspector_open(false);
        ui.set_browser_tab(inspector.into());
    }
}

#[cfg(test)]
mod tests {
    use super::{follow, group_of, move_panel, reset, valid};
    use crate::native_ui::PrismStudio;

    #[test]
    fn panels_move_between_groups_and_commands_follow_them()
    -> Result<(), Box<dyn std::error::Error>> {
        let ui = PrismStudio::new()?;
        assert_eq!(group_of(&ui, "Effects"), "lower");
        assert!(!move_panel(&ui, "Media", "upper"), "anchors stay");
        assert!(!move_panel(&ui, "Effects", "lower"), "already there");

        ui.set_browser_tab("Effects".into());
        assert!(move_panel(&ui, "Effects", "upper"));
        assert_eq!(group_of(&ui, "Effects"), "upper");
        assert_eq!(
            ui.get_browser_tab().as_str(),
            "Media",
            "it left the Project group"
        );
        assert!(ui.get_inspector_open());
        assert_eq!(ui.get_inspector_tab().as_str(), "Effects");
        assert_eq!(ui.get_focused_panel().as_str(), "upper");
        assert!(valid(&ui.get_moved_panels()));

        // A command naming it by the Project group finds it in the Source
        // group.
        ui.set_inspector_open(false);
        ui.set_browser_tab("Effects".into());
        follow(&ui);
        assert_eq!(ui.get_browser_tab().as_str(), "Media");
        assert!(ui.get_inspector_open());
        assert_eq!(ui.get_inspector_tab().as_str(), "Effects");

        // The mixer goes the other way.
        assert!(move_panel(&ui, "Mixer", "lower"));
        ui.set_inspector_open(true);
        ui.set_inspector_tab("Mixer".into());
        follow(&ui);
        assert!(!ui.get_inspector_open());
        assert_eq!(ui.get_browser_tab().as_str(), "Mixer");

        // Home again stores nothing; reset returns everything.
        assert!(move_panel(&ui, "Effects", "lower"));
        assert_eq!(ui.get_moved_panels().len(), 1);
        reset(&ui);
        assert!(ui.get_moved_panels().is_empty());
        assert_eq!(group_of(&ui, "Mixer"), "upper");
        assert_eq!(
            ui.get_browser_tab().as_str(),
            "Effects",
            "Effects came home in front"
        );

        let mut bad = std::collections::BTreeMap::new();
        bad.insert("Effects".to_owned(), "lower".to_owned());
        assert!(!valid(&bad), "a move to its own home is not stored");
        bad.clear();
        bad.insert("Source".to_owned(), "lower".to_owned());
        assert!(!valid(&bad), "anchors never move");
        Ok(())
    }
}
