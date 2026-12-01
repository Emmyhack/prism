//! Adding and deleting tracks.

use super::{NativeExportRuntime, PrismStudio, track_layout};
use prism_commands::Command;
use prism_core::TrackId;
use prism_project::TrackKind;

impl NativeExportRuntime {
    /// Adds an empty track: a video track goes on top of the video tracks, an
    /// audio track below the audio tracks.
    pub(super) fn add_track(&self, ui: &PrismStudio, kind: TrackKind) -> Result<(), String> {
        let sequence_id = self
            .project
            .borrow()
            .as_ref()
            .and_then(|project| project.sequences.keys().next().copied())
            .ok_or_else(|| "Import media or open a project first".to_owned())?;
        let label = if kind == TrackKind::Audio {
            "Add audio track"
        } else {
            "Add video track"
        };
        self.commit(
            ui,
            Command::CreateTrack {
                sequence_id,
                id: TrackId::new(),
                kind,
            },
            label,
        )?;
        let name = self.track_name(usize::MAX).unwrap_or_default();
        ui.set_feedback(format!("Added track {name}").into());
        Ok(())
    }

    /// Deletes track `index` (sequence order) with its clips. Undo restores it.
    pub(super) fn delete_track(&self, ui: &PrismStudio, index: i32) -> Result<(), String> {
        let index = usize::try_from(index)
            .map_err(|_| "Select a clip on the track, or right-click its header".to_owned())?;
        let name = self
            .track_name(index)
            .ok_or_else(|| "Track unavailable".to_owned())?;
        let (sequence_id, track_id, clip_count) = {
            let project = self.project.borrow();
            let sequence = project
                .as_ref()
                .and_then(|project| project.sequences.values().next())
                .ok_or_else(|| "No sequence available".to_owned())?;
            let track = sequence
                .tracks
                .get(index)
                .ok_or_else(|| "Track unavailable".to_owned())?;
            if track.locked {
                return Err(format!("Unlock {name} to delete it"));
            }
            (sequence.id, track.id, track.clips.len())
        };
        ui.set_selected_clip_index(-1);
        ui.set_selected_clips("".into());
        self.commit(
            ui,
            Command::DeleteTrack {
                sequence_id,
                track_id,
            },
            "Delete track",
        )?;
        self.update_inspector(ui);
        ui.set_feedback(
            match clip_count {
                0 => format!("Deleted track {name}"),
                1 => format!("Deleted track {name} and its clip · Undo restores it"),
                count => format!("Deleted track {name} and its {count} clips · Undo restores it"),
            }
            .into(),
        );
        Ok(())
    }

    /// The on-screen name (V1, A2…) of track `index`; the last track for
    /// `usize::MAX`.
    fn track_name(&self, index: usize) -> Option<String> {
        let project = self.project.borrow();
        let tracks = &project.as_ref()?.sequences.values().next()?.tracks;
        let placements = track_layout::placements(tracks);
        let index = if index == usize::MAX {
            placements.len().checked_sub(1)?
        } else {
            index
        };
        placements
            .get(index)
            .map(|placement| placement.name.clone())
    }
}
