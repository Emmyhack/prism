//! Track names and Delete Empty Tracks (`docs/QUESTIONS.md`, "Track names
//! (#629)").

use super::{NativeExportRuntime, PrismStudio};
use crate::native_ui::active_sequence::ActiveSequence as _;
use prism_commands::Command;
use prism_core::TrackId;
use prism_project::{Sequence, TrackKind};

/// The tracks Delete Empty Tracks removes: every unlocked track with no
/// clips, except that the sequence keeps at least one track of each kind
/// it has (the lowest of them, V1 or A1, when all are empty).
pub(super) fn empty_tracks(sequence: &Sequence) -> Vec<TrackId> {
    let mut deleted = Vec::new();
    for kind in [TrackKind::Video, TrackKind::Audio] {
        let of_kind: Vec<_> = sequence
            .tracks
            .iter()
            .filter(|track| (track.kind == TrackKind::Audio) == (kind == TrackKind::Audio))
            .collect();
        let mut empty: Vec<TrackId> = of_kind
            .iter()
            .filter(|track| track.clips.is_empty() && !track.locked)
            .map(|track| track.id)
            .collect();
        if !empty.is_empty() && empty.len() == of_kind.len() {
            // Keep the first, V1 or A1.
            empty.remove(0);
        }
        deleted.extend(empty);
    }
    deleted
}

impl NativeExportRuntime {
    /// Opens Rename Track for track `index` with its current name.
    pub(super) fn open_rename_track(&self, ui: &PrismStudio, index: i32) -> Result<(), String> {
        let project = self.project.borrow();
        let project = project.as_ref().ok_or("Open a project first")?;
        let track = project
            .active_sequence()
            .and_then(|sequence| sequence.tracks.get(usize::try_from(index).ok()?))
            .ok_or("Right-click a track header to rename it")?;
        ui.set_renaming_track(index);
        ui.set_sequence_dialog_name(project.track_name(track.id).unwrap_or("").into());
        ui.set_sequence_dialog("rename-track".into());
        Ok(())
    }

    /// Names the track Rename Track was opened for, or clears its name.
    pub(super) fn rename_track(&self, ui: &PrismStudio) -> Result<(), String> {
        let name = ui.get_sequence_dialog_name().trim().to_owned();
        let (sequence_id, track_id) = {
            let project = self.project.borrow();
            let sequence = project
                .as_ref()
                .and_then(|project| project.active_sequence())
                .ok_or("Open a sequence first")?;
            let track = usize::try_from(ui.get_renaming_track())
                .ok()
                .and_then(|index| sequence.tracks.get(index))
                .ok_or("The track is no longer there")?;
            (sequence.id, track.id)
        };
        self.commit_commands(
            ui,
            vec![Command::RenameTrack {
                sequence_id,
                track_id,
                name: name.clone(),
            }],
            "Rename track",
        )?;
        ui.set_sequence_dialog("".into());
        ui.set_renaming_track(-1);
        ui.set_feedback(
            if name.is_empty() {
                "Track name cleared".to_owned()
            } else {
                format!("Track named \u{201c}{name}\u{201d}")
            }
            .into(),
        );
        Ok(())
    }

    /// Deletes every unlocked empty track in one undoable step.
    pub(super) fn delete_empty_tracks(&self, ui: &PrismStudio) -> Result<(), String> {
        let (sequence_id, tracks) = {
            let project = self.project.borrow();
            let sequence = project
                .as_ref()
                .and_then(|project| project.active_sequence())
                .ok_or("Open a sequence first")?;
            (sequence.id, empty_tracks(sequence))
        };
        if tracks.is_empty() {
            return Err("No empty tracks to delete".to_owned());
        }
        let count = tracks.len();
        ui.set_selected_clip_index(-1);
        ui.set_selected_clips("".into());
        self.commit_commands(
            ui,
            tracks
                .into_iter()
                .map(|track_id| Command::DeleteTrack {
                    sequence_id,
                    track_id,
                })
                .collect(),
            "Delete empty tracks",
        )?;
        self.update_inspector(ui);
        ui.set_feedback(
            if count == 1 {
                "Deleted 1 empty track".to_owned()
            } else {
                format!("Deleted {count} empty tracks")
            }
            .into(),
        );
        Ok(())
    }
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use prism_commands::CommandEngine;
    use prism_core::{ClipId, MediaAssetId, SequenceId};
    use prism_project::Project;
    use prism_timeline::RationalTime;

    #[test]
    fn empty_unlocked_tracks_go_but_one_of_each_kind_stays()
    -> Result<(), Box<dyn std::error::Error>> {
        let mut project = Project::new("Empty");
        let (media, sequence_id) = (MediaAssetId::new(), SequenceId::new());
        let ids: Vec<TrackId> = (0..6).map(|_| TrackId::new()).collect();
        let mut commands = vec![
            Command::ImportMedia {
                id: media,
                source_path: "a.mov".to_owned(),
            },
            Command::CreateSequence {
                id: sequence_id,
                name: "Main".to_owned(),
            },
        ];
        // V1 V2 V3 (V2 has a clip, V3 locked) then A1 A2 A3 all empty.
        for (index, id) in ids.iter().enumerate() {
            commands.push(Command::CreateTrack {
                sequence_id,
                id: *id,
                kind: if index < 3 {
                    TrackKind::Video
                } else {
                    TrackKind::Audio
                },
            });
        }
        commands.push(Command::InsertClip {
            sequence_id,
            track_id: ids[1],
            id: ClipId::new(),
            media_id: media,
            timeline_start: RationalTime::ZERO,
            source_start: RationalTime::ZERO,
            source_duration: RationalTime::from_integer(1),
        });
        commands.push(Command::SetTrackLocked {
            sequence_id,
            track_id: ids[2],
            locked: true,
        });
        CommandEngine::execute_transaction(&mut project, "Setup", commands)?;
        let sequence = &project.sequences[&sequence_id];
        // V1 is empty and V2 keeps the kind; V3 is locked. A1 stays.
        assert_eq!(empty_tracks(sequence), vec![ids[0], ids[4], ids[5]]);
        // A sequence with no audio tracks at all.
        let mut video_only = sequence.clone();
        video_only
            .tracks
            .retain(|track| track.kind != TrackKind::Audio);
        assert_eq!(empty_tracks(&video_only), vec![ids[0]]);
        video_only.tracks.clear();
        assert!(empty_tracks(&video_only).is_empty());
        Ok(())
    }

    /// Runs inside the offscreen workspace test: right-click V1's header,
    /// Rename Track… through the dialog by typing and Enter, see the name in
    /// the header, undo it; then Delete Empty Tracks removes two added
    /// video tracks in one step, and undo brings them back.
    pub(in crate::native_ui) fn exercise(
        ui: &PrismStudio,
        runtime: &NativeExportRuntime,
        window: &crate::native_ui::egui_ui::test_window::TestWindow,
    ) -> Result<(), Box<dyn std::error::Error>> {
        use crate::native_ui::familiarity_tests::{draw, track_named};
        use crate::native_ui::toolkit::Model as _;
        let depth = runtime.undo.borrow().len();
        window.set_size(1440, 900);
        ui.set_active_workspace("EDIT".into());
        draw(window, "TRACKS");
        let v1 = track_named(ui, "V1")?;
        let header = window
            .probe()
            .track_headers
            .get(v1)
            .copied()
            .flatten()
            .ok_or("V1's header is not drawn")?;
        // Right of the buttons, where the row takes the click.
        window.right_click(egui::pos2(header.right() - 8.0, header.center().y))?;
        draw(window, "TRACK_MENU");
        // The menu's Rename Track… sends the header's "rename" action; the
        // menu is closed first, as choosing the item closes it.
        window.key(egui::Key::Escape, egui::Modifiers::NONE)?;
        ui.invoke_track_action(i32::try_from(v1)?, "rename".into());
        assert_eq!(ui.get_sequence_dialog().as_str(), "rename-track");
        draw(window, "RENAME_TRACK");
        window.type_text("Interviews")?;
        window.key(egui::Key::Enter, egui::Modifiers::NONE)?;
        draw(window, "TRACK_NAMED");
        assert_eq!(
            ui.get_sequence_dialog().as_str(),
            "",
            "{}",
            ui.get_feedback()
        );
        let title = |ui: &PrismStudio| -> Result<String, Box<dyn std::error::Error>> {
            Ok(ui
                .get_tracks()
                .row_data(track_named(ui, "V1")?)
                .ok_or("no V1")?
                .title
                .to_string())
        };
        assert_eq!(title(ui)?, "Interviews", "{}", ui.get_feedback());
        runtime.apply_history(ui, false)?;
        assert_eq!(title(ui)?, "", "undo clears the name");

        let before = ui.get_tracks().row_count();
        // V1 holds a clip, so both new video tracks are empty extras.
        ui.invoke_command_invoked("timeline.add_video_track".into());
        ui.invoke_command_invoked("timeline.add_video_track".into());
        assert_eq!(ui.get_tracks().row_count(), before + 2);
        ui.invoke_command_invoked("sequence.delete_empty_tracks".into());
        assert!(
            ui.get_feedback().starts_with("Deleted 2 empty tracks"),
            "{}",
            ui.get_feedback()
        );
        assert_eq!(ui.get_tracks().row_count(), before);
        runtime.apply_history(ui, false)?;
        assert_eq!(ui.get_tracks().row_count(), before + 2, "one undo step");
        while runtime.undo.borrow().len() > depth {
            runtime.apply_history(ui, false)?;
        }
        runtime.redo.borrow_mut().clear();
        assert_eq!(ui.get_tracks().row_count(), before);
        Ok(())
    }
}
