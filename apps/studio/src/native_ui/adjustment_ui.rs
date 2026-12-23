//! Adjustment layers in Studio (`docs/QUESTIONS.md`, "Adjustment layers"):
//! New Adjustment Layer adds one and places it at the playhead above
//! whatever plays there, selected, ready for effects from the Effects panel.

use super::active_sequence::ActiveSequence as _;
use super::{NativeExportRuntime, PrismStudio, selection};
use prism_commands::Command;
use prism_core::{ClipId, MediaAssetId, TrackId};
use prism_project::{Sequence, TrackKind};
use prism_timeline::RationalTime;

/// How long a new adjustment layer lasts; trim it like any clip.
pub(super) const ADJUSTMENT_DURATION: RationalTime = RationalTime::from_integer(5);

/// The video track above every clip playing from `start` to `end`: the
/// first video track over the highest one with a clip there, when it is
/// free and unlocked, else `None` for a new track on top.
fn free_track_above(
    sequence: &Sequence,
    start: RationalTime,
    end: RationalTime,
) -> Option<TrackId> {
    let video: Vec<_> = sequence
        .tracks
        .iter()
        .filter(|track| track.kind == TrackKind::Video)
        .collect();
    let overlaps = |track: &prism_project::Track| {
        track.clips.iter().any(|clip| {
            clip.timeline_end()
                .is_ok_and(|clip_end| clip.timeline_start < end && start < clip_end)
        })
    };
    let above = video
        .iter()
        .rposition(|track| overlaps(track))
        .map_or(0, |highest| highest + 1);
    video
        .get(above)
        .filter(|track| !track.locked && !overlaps(track))
        .map(|track| track.id)
}

impl NativeExportRuntime {
    /// Adds an adjustment layer and places it at the playhead above what
    /// plays there, on a new top video track when none is free, then
    /// selects it.
    pub(super) fn new_adjustment_layer(&self, ui: &PrismStudio) -> Result<(), String> {
        let (layer, clip_id) = (MediaAssetId::new(), ClipId::new());
        let commands = {
            let project = self.project.borrow();
            let project = project.as_ref().ok_or("Open a project first")?;
            let sequence = project.active_sequence().ok_or("Open a sequence first")?;
            let start = self.playhead.get();
            let end = start
                .checked_add(ADJUSTMENT_DURATION)
                .map_err(|error| error.to_string())?;
            let mut commands = vec![Command::AddAdjustmentLayer { id: layer }];
            let track_id = free_track_above(sequence, start, end).unwrap_or_else(|| {
                let id = TrackId::new();
                commands.push(Command::CreateTrack {
                    sequence_id: sequence.id,
                    id,
                    kind: TrackKind::Video,
                });
                id
            });
            commands.push(Command::InsertClip {
                sequence_id: sequence.id,
                track_id,
                id: clip_id,
                media_id: layer,
                timeline_start: start,
                source_start: RationalTime::ZERO,
                source_duration: ADJUSTMENT_DURATION,
            });
            commands
        };
        self.commit_commands(ui, commands, "New Adjustment Layer")?;
        let index = self.project.borrow().as_ref().and_then(|project| {
            project
                .active_sequence()?
                .tracks
                .iter()
                .flat_map(|track| &track.clips)
                .position(|clip| clip.id == clip_id)
        });
        if let Some(index) = index.and_then(|index| i32::try_from(index).ok()) {
            selection::select_only(ui, self.project.borrow().as_ref(), index);
            self.select_clip(ui, index);
        }
        ui.set_feedback("Added an adjustment layer: its effects change the tracks beneath".into());
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::free_track_above;
    use prism_core::{ClipId, MediaAssetId, SequenceId, TrackId};
    use prism_project::{Clip, ClipTransform, NORMAL_SPEED, Sequence, Track, TrackKind};
    use prism_timeline::RationalTime;

    fn track(clips: Vec<Clip>) -> Track {
        Track {
            id: TrackId::new(),
            kind: TrackKind::Video,
            clips,
            locked: false,
            visible: true,
            muted: false,
        }
    }

    fn clip(start: i64, length: i64) -> Clip {
        Clip {
            id: ClipId::new(),
            media_id: MediaAssetId::new(),
            timeline_start: RationalTime::from_integer(start),
            source_start: RationalTime::ZERO,
            source_duration: RationalTime::from_integer(length),
            speed: NORMAL_SPEED,
            transform: ClipTransform::default(),
        }
    }

    #[test]
    fn the_layer_goes_above_what_plays() {
        let sequence = |tracks| Sequence {
            id: SequenceId::new(),
            name: "Main".to_owned(),
            markers: Vec::new(),
            transitions: Vec::new(),
            titles: Vec::new(),
            tracks,
        };
        let (from, to) = (RationalTime::from_integer(2), RationalTime::from_integer(7));
        // V1 plays there and V2 is free: V2.
        let two = sequence(vec![track(vec![clip(0, 10)]), track(vec![clip(20, 2)])]);
        assert_eq!(free_track_above(&two, from, to), Some(two.tracks[1].id));
        // V2 plays there too and nothing is above: a new track.
        let busy = sequence(vec![track(vec![clip(0, 10)]), track(vec![clip(6, 2)])]);
        assert_eq!(free_track_above(&busy, from, to), None);
        // Nothing plays there: V1.
        let empty = sequence(vec![track(vec![clip(20, 2)])]);
        assert_eq!(free_track_above(&empty, from, to), Some(empty.tracks[0].id));
    }
}

#[cfg(test)]
#[path = "adjustment_ui_tests.rs"]
mod workspace_tests;
