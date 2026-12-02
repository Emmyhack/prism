//! Lift and extract of a time range on target tracks (Task 7).

use super::edits::{Span, clear_range, ensure_transitions_intact};
use super::links::representable;
use super::operations::ensure_track_editable;
use super::ripple::{Shift, ensure_no_overlaps, shift_later};
use super::{CommandError, Event, LinkedClipId, Project, RationalTime, SequenceId, TrackId};
use std::collections::BTreeSet;

/// A lift or extract request after its fields are unpacked.
pub(super) struct RangeRequest<'a> {
    pub(super) sequence_id: SequenceId,
    pub(super) track_ids: &'a [TrackId],
    pub(super) start: RationalTime,
    pub(super) end: RationalTime,
    pub(super) split_ids: &'a [LinkedClipId],
}

/// Validates the range and targets, then clears the range on the targets.
fn lift_range(project: &mut Project, request: &RangeRequest<'_>) -> Result<(), CommandError> {
    if request.track_ids.is_empty() {
        return Err(CommandError::EmptyField { field: "track_ids" });
    }
    if request.start.is_negative() || request.end <= request.start {
        return Err(CommandError::InvalidTime {
            field: "range",
            constraint: "non-negative start before end",
        });
    }
    let targets: BTreeSet<TrackId> = request.track_ids.iter().copied().collect();
    if targets.len() != request.track_ids.len() {
        return Err(CommandError::DuplicateId);
    }
    let sequence = project
        .sequences
        .get(&request.sequence_id)
        .ok_or(CommandError::SequenceNotFound)?;
    for track_id in &targets {
        let track = sequence
            .tracks
            .iter()
            .find(|track| track.id == *track_id)
            .ok_or(CommandError::TrackNotFound)?;
        ensure_track_editable(track)?;
    }
    let span = Span {
        sequence_id: request.sequence_id,
        targets: &targets,
        start: request.start,
        end: request.end,
    };
    clear_range(project, &span, request.split_ids, &[])
}

/// Lift: removes material in [`start`, `end`) on the target tracks and leaves
/// a gap. Clips spanning the whole range keep their ID before it and take
/// their `split_ids` entry after it.
pub(super) fn lift(
    project: &mut Project,
    request: &RangeRequest<'_>,
) -> Result<Event, CommandError> {
    lift_range(project, request)?;
    ensure_transitions_intact(project, request.sequence_id)?;
    Ok(Event::RangeLifted {
        track_count: request.track_ids.len(),
    })
}

/// Extract: lift, then close the gap under the ripple rule. Material starting
/// at or after `end` on the targeted tracks and every other unlocked,
/// sync-locked track, plus markers and titles, moves earlier by the range
/// duration. An untargeted sync-locked track whose material would then
/// overlap rejects the whole command.
pub(super) fn extract(
    project: &mut Project,
    request: &RangeRequest<'_>,
) -> Result<Event, CommandError> {
    lift_range(project, request)?;
    let shift = request
        .start
        .checked_sub(request.end)
        .map_err(|_| representable("range"))?;
    let edited: BTreeSet<TrackId> = request.track_ids.iter().copied().collect();
    shift_later(
        project,
        request.sequence_id,
        &Shift {
            edit_point: request.end,
            delta: shift,
            edited: &edited,
        },
        &BTreeSet::new(),
    )?;
    ensure_no_overlaps(project, request.sequence_id)?;
    ensure_transitions_intact(project, request.sequence_id)?;
    Ok(Event::RangeExtracted {
        track_count: request.track_ids.len(),
        shift,
    })
}
