//! Gaps on the timeline (`docs/QUESTIONS.md`, "Ripple deleting gaps"): with
//! the Selection tool, clicking empty space between clips on a track selects
//! that gap, and Clear, Ripple Delete or the Delete key closes it.
//!
//! The selection is kept as the gap's track row and its start and end as
//! shares of the sequence. Its exact times are found again from the project
//! whenever it is drawn or used, so it cannot outlive an edit that fills it.

use super::active_sequence::ActiveSequence as _;
use super::{NativeExportRuntime, PrismStudio, track_layout};
use prism_commands::Command;
use prism_core::TrackId;
use prism_project::{Project, Sequence};
use prism_timeline::RationalTime;

/// A gap: its track and exact range.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Gap {
    pub track_id: TrackId,
    pub start: RationalTime,
    pub end: RationalTime,
}

/// The gap at `seconds` on the track drawn at `row`: from the end of the
/// clip before (or the sequence start) to the start of the clip after.
/// `None` over a clip or past the track's last clip.
pub(super) fn gap_at(sequence: &Sequence, row: usize, seconds: f64) -> Option<Gap> {
    let placements = track_layout::placements(&sequence.tracks);
    let track = placements
        .iter()
        .position(|placed| placed.row == row)
        .and_then(|index| sequence.tracks.get(index))?;
    if seconds < 0.0 {
        return None;
    }
    let mut start = RationalTime::ZERO;
    let mut clips: Vec<_> = track.clips.iter().collect();
    clips.sort_by_key(|clip| clip.timeline_start);
    for clip in clips {
        let end = clip.timeline_end().ok()?;
        if seconds < clip.timeline_start.as_seconds_f64() {
            return (clip.timeline_start > start).then_some(Gap {
                track_id: track.id,
                start,
                end: clip.timeline_start,
            });
        }
        if seconds < end.as_seconds_f64() {
            return None;
        }
        start = start.max(end);
    }
    None
}

/// The selected gap, found again in `project`'s open sequence.
pub(super) fn selected_gap(ui: &PrismStudio, project: &Project) -> Option<Gap> {
    let row = usize::try_from(ui.get_selected_gap_row()).ok()?;
    let sequence = project.active_sequence()?;
    let length = sequence.duration().ok()?.as_seconds_f64();
    let middle = f64::from(ui.get_selected_gap_start() + ui.get_selected_gap_end()) / 2.0;
    gap_at(sequence, row, middle * length)
}

/// Shows `gap` on `row` as selected, or clears the selection.
fn show(ui: &PrismStudio, sequence: &Sequence, row: usize, gap: Option<Gap>) {
    let length = sequence
        .duration()
        .map_or(0.0, RationalTime::as_seconds_f64);
    match gap {
        #[allow(clippy::cast_possible_truncation)]
        Some(gap) if length > 0.0 => {
            ui.set_selected_gap_row(i32::try_from(row).unwrap_or(-1));
            ui.set_selected_gap_start((gap.start.as_seconds_f64() / length) as f32);
            ui.set_selected_gap_end((gap.end.as_seconds_f64() / length) as f32);
        }
        _ => clear(ui),
    }
}

/// Clears the gap selection.
pub(super) fn clear(ui: &PrismStudio) {
    ui.set_selected_gap_row(-1);
}

/// After the project changes: keeps the selection on the same gap if it is
/// still one, moved to its new place, or clears it.
pub(super) fn refresh(ui: &PrismStudio, project: &Project) {
    let Ok(row) = usize::try_from(ui.get_selected_gap_row()) else {
        return;
    };
    match project.active_sequence() {
        Some(sequence) => show(ui, sequence, row, selected_gap(ui, project)),
        None => clear(ui),
    }
}

impl NativeExportRuntime {
    /// A click on empty lane space at `ratio` of the sequence on screen row
    /// `row`: selects the gap there, deselecting clips, or clears the gap
    /// selection when there is none.
    pub(super) fn select_gap(&self, ui: &PrismStudio, ratio: f32, row: i32) {
        let found = {
            let project = self.project.borrow();
            project
                .as_ref()
                .and_then(|project| project.active_sequence())
                .zip(usize::try_from(row).ok())
                .and_then(|(sequence, row)| {
                    let length = sequence.duration().ok()?.as_seconds_f64();
                    let gap = gap_at(sequence, row, f64::from(ratio) * length)?;
                    show(ui, sequence, row, Some(gap));
                    Some(gap)
                })
        };
        let Some(gap) = found else {
            clear(ui);
            return;
        };
        ui.set_selected_clips(String::new().into());
        ui.set_selected_clip_index(-1);
        self.update_inspector(ui);
        let length = gap.end.checked_sub(gap.start).unwrap_or(RationalTime::ZERO);
        ui.set_feedback(
            format!(
                "Selected a {} gap. Delete closes it",
                self.display_timecode(length)
            )
            .into(),
        );
    }

    /// Closes the selected gap in one undoable step.
    pub(super) fn ripple_delete_gap(&self, ui: &PrismStudio) -> Result<(), String> {
        let command = {
            let project = self.project.borrow();
            let project = project.as_ref().ok_or("Open a project first")?;
            let sequence = project.active_sequence().ok_or("Open a sequence first")?;
            let gap = selected_gap(ui, project).ok_or("Select a gap first")?;
            Command::RippleDeleteGap {
                sequence_id: sequence.id,
                track_id: gap.track_id,
                start: gap.start,
                end: gap.end,
            }
        };
        self.commit_commands(ui, vec![command], "Ripple Delete gap")?;
        clear(ui);
        ui.set_feedback("Closed the gap".into());
        Ok(())
    }
}

#[cfg(test)]
#[path = "gap_selection_tests.rs"]
pub(super) mod tests;
