//! Adding and deleting tracks, and moving clips between them.

use super::{NativeExportRuntime, PrismStudio, track_layout};
use crate::native_ui::active_sequence::ActiveSequence as _;
use prism_commands::Command;
use prism_core::{ClipId, TrackId};
use prism_project::TrackKind;
use prism_timeline::RationalTime;

impl NativeExportRuntime {
    /// Adds an empty track: a video track goes on top of the video tracks, an
    /// audio track below the audio tracks.
    pub(super) fn add_track(&self, ui: &PrismStudio, kind: TrackKind) -> Result<(), String> {
        let sequence_id = self
            .project
            .borrow()
            .as_ref()
            .and_then(|project| project.active_sequence_key().copied())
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
                .and_then(|project| project.active_sequence())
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
        let tracks = &project.as_ref()?.active_sequence()?.tracks;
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

    /// Moves clip `index` `rows` tracks down the screen (negative: up) and
    /// `delta` later. Moving a video clip above the top video track, or an
    /// audio clip below the bottom audio track, adds a track for it.
    pub(super) fn move_clip_rows(
        &self,
        ui: &PrismStudio,
        index: i32,
        rows: i32,
        delta: RationalTime,
    ) -> Result<(), String> {
        let (commands, clip_id, destination) = {
            let project = self.project.borrow();
            let sequence = project
                .as_ref()
                .and_then(|project| project.active_sequence())
                .ok_or_else(|| "No sequence available".to_owned())?;
            let (track_index, clip) = sequence
                .tracks
                .iter()
                .enumerate()
                .flat_map(|(track_index, track)| {
                    track.clips.iter().map(move |clip| (track_index, clip))
                })
                .nth(
                    usize::try_from(index)
                        .map_err(|_| "Select a timeline clip first".to_owned())?,
                )
                .ok_or_else(|| "Select a timeline clip first".to_owned())?;
            let placements = track_layout::placements(&sequence.tracks);
            let from = &sequence.tracks[track_index];
            let row = i64::try_from(placements[track_index].row).map_err(|e| e.to_string())?
                + i64::from(rows);
            let target = placements.iter().position(|placement| {
                i64::try_from(placement.row).is_ok_and(|placed| placed == row)
            });
            let start = clip
                .timeline_start
                .checked_add(delta)
                .map_err(|error| error.to_string())?;
            if start.is_negative() {
                return Err("A clip cannot move before the sequence start".to_owned());
            }
            let mut commands = Vec::new();
            let same_kind = target.filter(|target| sequence.tracks[*target].kind == from.kind);
            // Past the top of the video or the bottom of the audio: a new track.
            let beyond = target.is_none() && (from.kind == TrackKind::Audio) == (rows > 0);
            let (to_track_id, name) = if let Some(target) = same_kind {
                (sequence.tracks[target].id, placements[target].name.clone())
            } else if beyond {
                let id = TrackId::new();
                commands.push(Command::CreateTrack {
                    sequence_id: sequence.id,
                    id,
                    kind: from.kind,
                });
                let count = sequence
                    .tracks
                    .iter()
                    .filter(|track| track.kind == from.kind)
                    .count();
                let prefix = if from.kind == TrackKind::Audio {
                    "A"
                } else {
                    "V"
                };
                (id, format!("{prefix}{}", count + 1))
            } else {
                return Err(if from.kind == TrackKind::Audio {
                    "Audio clips stay on audio tracks".to_owned()
                } else {
                    "Video clips stay on video tracks".to_owned()
                });
            };
            commands.push(Command::MoveClipToTrack {
                sequence_id: sequence.id,
                clip_id: clip.id,
                from_track_id: from.id,
                to_track_id,
                timeline_start: start,
            });
            (commands, clip.id, name)
        };
        self.commit_commands(ui, commands, "Move clip to another track")
            .map_err(|error| {
                if error.contains("overlaps") {
                    format!("{destination} already has a clip there")
                } else {
                    error
                }
            })?;
        self.select_clip_by_id(ui, clip_id);
        ui.set_feedback(format!("Moved the clip to {destination}").into());
        Ok(())
    }

    /// Selects the clip with `clip_id` wherever it now is.
    fn select_clip_by_id(&self, ui: &PrismStudio, clip_id: ClipId) {
        let index = self
            .project
            .borrow()
            .as_ref()
            .and_then(|project| project.active_sequence())
            .and_then(|sequence| {
                sequence
                    .tracks
                    .iter()
                    .flat_map(|track| &track.clips)
                    .position(|clip| clip.id == clip_id)
            })
            .and_then(|index| i32::try_from(index).ok())
            .unwrap_or(-1);
        ui.set_selected_clip_index(index);
        self.update_inspector(ui);
    }

    /// Ripple Edit tool: moves clip `index`'s start (or end, when `end`) by
    /// `delta` and shifts later material on unlocked tracks, so no gap opens
    /// and nothing is overwritten.
    pub(super) fn ripple_trim(
        &self,
        ui: &PrismStudio,
        index: i32,
        end: bool,
        delta: RationalTime,
    ) -> Result<(), String> {
        let command = {
            let project = self.project.borrow();
            let sequence = project
                .as_ref()
                .and_then(|project| project.active_sequence())
                .ok_or_else(|| "No sequence available".to_owned())?;
            let (track, clip) = sequence
                .tracks
                .iter()
                .flat_map(|track| track.clips.iter().map(move |clip| (track, clip)))
                .nth(usize::try_from(index).map_err(|_| "Select a clip first".to_owned())?)
                .ok_or_else(|| "Selected clip unavailable".to_owned())?;
            Command::RippleTrim {
                sequence_id: sequence.id,
                track_id: track.id,
                clip_id: clip.id,
                edge: if end {
                    prism_commands::ClipEdge::End
                } else {
                    prism_commands::ClipEdge::Start
                },
                delta,
            }
        };
        self.commit(ui, command, "Ripple edit")
    }
}
