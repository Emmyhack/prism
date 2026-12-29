//! The command items of the clip and Project item right-click menus, kept
//! in one place so the menus and the command palette list the same ones
//! (`docs/QUESTIONS.md`, "Right-click commands in the command palette
//! (#690)").

use super::Studio;
use super::menu_bar::{Act, MenuCommand};
use crate::i18n::{en, tr};
use crate::native_ui::egui_state::{MediaCard, TimelineClipItem};
use crate::native_ui::toolkit::Model as _;

/// A right-click menu item that runs a command: its English label, whether
/// it can run, and the command.
pub(super) type ContextItem = (&'static str, bool, &'static str);

/// The clip menu's command items, in the groups its separators divide.
/// Enable and Effect Controls, which the menu draws around these, are not
/// commands on the clip.
pub(super) fn clip_items(
    clip: &TimelineClipItem,
    scene_cuts_running: bool,
) -> Vec<Vec<ContextItem>> {
    let mut edit = vec![
        (en("Add Edit at Playhead"), true, "timeline.split"),
        (en("Duplicate"), true, "timeline.duplicate"),
        (
            en("Apply or Remove Transition"),
            true,
            "timeline.toggle_dissolve",
        ),
        (en("Speed/Duration…"), true, "clip.speed_dialog"),
        (en("Reverse"), true, "clip.reverse"),
    ];
    if !clip.audio {
        edit.push((en("Add Frame Hold"), true, "clip.hold.add"));
        edit.push(if scene_cuts_running {
            (en("Cancel Scene Detection"), true, "clip.scene_cuts")
        } else {
            (en("Detect Scene Cuts…"), true, "clip.scene_cuts")
        });
    }
    edit.extend([
        (en("Paste Attributes…"), true, "edit.paste_attributes"),
        (en("Link"), true, "clip.link"),
        (en("Unlink"), true, "clip.unlink"),
    ]);
    // Out of step with its linked partner (#646).
    if !clip.out_of_sync.is_empty() {
        edit.push((en("Move into Sync"), true, "clip.move_into_sync"));
        edit.push((en("Slip into Sync"), true, "clip.slip_into_sync"));
    }
    let mut place = vec![
        (en("Reveal in Project"), true, "clip.reveal_project"),
        (
            crate::native_ui::reveal_ui::reveal_label(),
            true,
            "clip.reveal_file",
        ),
        (en("Match Frame"), true, "source.match_frame"),
        (
            en("Move Clip to Track Above"),
            true,
            "timeline.clip_track_up",
        ),
        (
            en("Move Clip to Track Below"),
            true,
            "timeline.clip_track_down",
        ),
        (en("Move Track Up"), true, "timeline.track_up"),
        (en("Move Track Down"), true, "timeline.track_down"),
    ];
    if !clip.audio {
        place.push((en("Reset Transform"), true, "timeline.reset_transform"));
    }
    vec![
        vec![
            (en("Cut"), true, "timeline.cut"),
            (en("Copy"), true, "timeline.copy"),
            (en("Clear"), true, "timeline.delete"),
            (en("Ripple Delete"), true, "timeline.ripple_delete"),
        ],
        edit,
        place,
    ]
}

/// The Project item menu's command items, in four groups: the edits, the
/// file items before the bin and label submenus, the media tasks after
/// them, and, after a separator, Import.
pub(super) fn media_items(card: &MediaCard) -> [Vec<ContextItem>; 4] {
    let online = !card.offline;
    [
        vec![
            (en("Insert at Playhead"), online, "source.insert"),
            (en("Overwrite at Playhead"), online, "source.overwrite"),
            (en("Append to Sequence"), online, "source.append"),
        ],
        vec![
            (en("Find in Timeline"), card.uses > 0, "media.find_timeline"),
            (
                crate::native_ui::reveal_ui::reveal_label(),
                online,
                "media.reveal_file",
            ),
            (en("Relink Media…"), true, "media.relink_source"),
        ],
        vec![
            (en("Generate Proxy"), online, "media.generate_proxy"),
            (en("Conform Frame Rate"), online, "media.conform"),
            (en("Interpret Footage…"), true, "media.interpret"),
            (en("Analyse Media"), online, "media.analyse"),
            (en("Find Similar Visuals"), online, "media.find_similar"),
            (en("Transcribe"), online, "media.transcribe"),
        ],
        vec![(en("Import…"), true, "project.import_media")],
    ]
}

impl Studio {
    /// The right-click menu commands for the palette: the selected clip's
    /// and the selected Project item's, each as choosing it from that
    /// item's menu would run it, and dimmed when nothing is selected.
    pub(super) fn context_commands(&self) -> Vec<MenuCommand> {
        let row = |path: &str, (label, enabled, command): ContextItem| MenuCommand {
            path: path.to_owned(),
            label: tr(label).into_owned(),
            shortcut: String::new(),
            enabled,
            checked: None,
            act: Act::Command(command),
        };
        let mut found = Vec::new();
        let clip = usize::try_from(self.ui.get_selected_clip_index())
            .ok()
            .and_then(|index| self.ui.get_timeline_clips().row_data(index));
        let path = tr("Clip right-click menu");
        // With no clip selected, a video clip's full list, dimmed.
        let shown = clip.clone().unwrap_or_default();
        for item in clip_items(&shown, self.runtime.scene_cuts_running())
            .into_iter()
            .flatten()
        {
            found.push(row(&path, (item.0, item.1 && clip.is_some(), item.2)));
        }
        let selected = self.ui.get_selected_media_index();
        let card = self
            .ui
            .get_media_cards()
            .iter()
            .find(|card| card.index == selected && selected >= 0);
        let path = tr("Project item right-click menu");
        let shown = card.clone().unwrap_or_default();
        for item in media_items(&shown).into_iter().flatten() {
            found.push(row(&path, (item.0, item.1 && card.is_some(), item.2)));
        }
        found
    }
}
