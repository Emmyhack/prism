//! Sequence In and Out, and Lift and Extract of the marked range.
//!
//! The marks are view state for this session, like the playhead. Lift
//! removes the range from the target tracks and leaves a gap; Extract also
//! closes the gap. Both act on the targeted tracks, or on every unlocked
//! track when none is targeted, in one undoable step.

use super::{NativeExportRuntime, PrismStudio, targeting};
use crate::native_ui::active_sequence::ActiveSequence as _;
use prism_commands::{Command, LinkedClipId};
use prism_core::ClipId;
use prism_core::TrackId;
use prism_project::Sequence;
use prism_timeline::RationalTime;

impl NativeExportRuntime {
    /// Marks sequence In (`out == false`) or Out at the playhead.
    pub(super) fn mark_sequence(&self, ui: &PrismStudio, out: bool) -> Result<(), String> {
        if self
            .project
            .borrow()
            .as_ref()
            .and_then(|p| p.active_sequence())
            .is_none()
        {
            return Err("Import media to create a sequence first".to_owned());
        }
        let time = self.playhead.get();
        if out {
            self.sequence_out.set(Some(time));
        } else {
            self.sequence_in.set(Some(time));
        }
        // A mark on the wrong side of the other one replaces it.
        if let (Some(start), Some(end)) = (self.sequence_in.get(), self.sequence_out.get())
            && end <= start
        {
            if out {
                self.sequence_in.set(None);
            } else {
                self.sequence_out.set(None);
            }
        }
        self.show_sequence_marks(ui);
        Ok(())
    }

    /// Drags a sequence boundary without moving the playhead.
    pub(super) fn drag_sequence_mark(&self, ui: &PrismStudio, out: bool, ratio: f32) {
        let length = self
            .project
            .borrow()
            .as_ref()
            .and_then(|project| project.active_sequence()?.duration().ok());
        let Some(length) = length.filter(|length| length.is_positive() && ratio.is_finite()) else {
            return;
        };
        let frame = self.frame_duration();
        let time = if ratio >= 1.0 {
            length
        } else {
            self.quantize_to_frame(length.as_seconds_f64() * f64::from(ratio))
        };
        let (min, max, mark) = if out {
            let min = self
                .sequence_in
                .get()
                .unwrap_or(RationalTime::ZERO)
                .checked_add(frame)
                .unwrap_or(length)
                .min(length);
            (min, length, &self.sequence_out)
        } else {
            let max = self
                .sequence_out
                .get()
                .unwrap_or(length)
                .checked_sub(frame)
                .unwrap_or(RationalTime::ZERO)
                .max(RationalTime::ZERO);
            (RationalTime::ZERO, max, &self.sequence_in)
        };
        let time = time.clamp(min, max);
        if mark.get() != Some(time) {
            mark.set(Some(time));
            self.show_sequence_marks(ui);
        }
    }

    pub(super) fn clear_sequence_marks(&self, ui: &PrismStudio) {
        self.sequence_in.set(None);
        self.sequence_out.set(None);
        self.show_sequence_marks(ui);
    }

    /// Lifts (`extract == false`) or extracts the marked range.
    pub(super) fn lift_or_extract(&self, ui: &PrismStudio, extract: bool) -> Result<(), String> {
        let (start, end) = self.marked_range()?;
        let command = {
            let project = self.project.borrow();
            let sequence = project
                .as_ref()
                .and_then(|project| project.active_sequence())
                .ok_or_else(|| "No sequence available".to_owned())?;
            let track_ids = range_tracks(sequence, ui)?;
            range_command(sequence, track_ids, (start, end), extract)
        };
        self.commit(
            ui,
            command,
            if extract {
                "Extract range"
            } else {
                "Lift range"
            },
        )?;
        self.clear_sequence_marks(ui);
        self.seek_time(ui, start);
        ui.set_feedback(
            if extract {
                "Extracted the marked range and closed the gap"
            } else {
                "Lifted the marked range, leaving a gap"
            }
            .into(),
        );
        Ok(())
    }

    /// The marked range: In to Out, In to the sequence end, or the start to Out.
    pub(super) fn marked_range(&self) -> Result<(RationalTime, RationalTime), String> {
        let length = self
            .project
            .borrow()
            .as_ref()
            .and_then(|project| project.active_sequence()?.duration().ok())
            .unwrap_or(RationalTime::ZERO);
        match (self.sequence_in.get(), self.sequence_out.get()) {
            (None, None) => Err(
                "Mark In and Out on the sequence first (I and O with the timeline focused)"
                    .to_owned(),
            ),
            (start, end) => {
                let (start, end) = (start.unwrap_or(RationalTime::ZERO), end.unwrap_or(length));
                if end > start {
                    Ok((start, end))
                } else {
                    Err("Sequence Out must come after In".to_owned())
                }
            }
        }
    }

    /// Shows the marks on the timeline ruler and the Program scrub bar.
    pub(super) fn show_sequence_marks(&self, ui: &PrismStudio) {
        let length = self
            .project
            .borrow()
            .as_ref()
            .and_then(|project| project.active_sequence()?.duration().ok())
            .filter(|length| length.is_positive());
        let ratio = |time: Option<RationalTime>| -> f32 {
            #[allow(clippy::cast_possible_truncation)]
            match (time, length) {
                (Some(time), Some(length)) => {
                    (time.as_seconds_f64() / length.as_seconds_f64()).clamp(0.0, 1.0) as f32
                }
                _ => -1.0,
            }
        };
        ui.set_sequence_in_ratio(ratio(self.sequence_in.get()));
        ui.set_sequence_out_ratio(ratio(self.sequence_out.get()));
        // Timecodes for the Timecode panel; "—" when unmarked.
        let label = |time: Option<RationalTime>| {
            time.map_or_else(|| "—".to_owned(), |time| self.display_timecode(time))
        };
        ui.set_sequence_in_label(label(self.sequence_in.get()).into());
        ui.set_sequence_out_label(label(self.sequence_out.get()).into());
        let range = self
            .marked_range()
            .ok()
            .and_then(|(start, end)| end.checked_sub(start).ok());
        ui.set_sequence_range_label(label(range).into());
    }
}

/// The tracks Lift and Extract act on: the targeted ones, or every unlocked
/// track when none is targeted.
pub(super) fn range_tracks(sequence: &Sequence, ui: &PrismStudio) -> Result<Vec<TrackId>, String> {
    let targeted = targeting::targeted_tracks(sequence, &ui.get_track_targets());
    let track_ids: Vec<_> = if targeted.is_empty() {
        sequence
            .tracks
            .iter()
            .filter(|track| !track.locked)
            .map(|track| track.id)
            .collect()
    } else {
        targeted
    };
    if track_ids.is_empty() {
        return Err("Every track is locked".to_owned());
    }
    Ok(track_ids)
}

/// Extracts (closing the gap) or lifts `start..end` from `track_ids`.
pub(super) fn range_command(
    sequence: &Sequence,
    track_ids: Vec<TrackId>,
    (start, end): (RationalTime, RationalTime),
    extract: bool,
) -> Command {
    // A clip spanning the whole range is split in two.
    let split_ids = sequence
        .tracks
        .iter()
        .filter(|track| track_ids.contains(&track.id))
        .flat_map(|track| &track.clips)
        .filter(|clip| {
            clip.timeline_start < start && clip.timeline_end().is_ok_and(|clip_end| clip_end > end)
        })
        .map(|clip| LinkedClipId {
            clip_id: clip.id,
            new_clip_id: ClipId::new(),
        })
        .collect();
    if extract {
        Command::ExtractRange {
            sequence_id: sequence.id,
            track_ids,
            start,
            end,
            split_ids,
        }
    } else {
        Command::LiftRange {
            sequence_id: sequence.id,
            track_ids,
            start,
            end,
            split_ids,
        }
    }
}
