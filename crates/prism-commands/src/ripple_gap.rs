//! Ripple delete of a gap (`docs/QUESTIONS.md`, "Ripple deleting gaps").
//!
//! An empty range on a track closes: the track's later clips move back by
//! its length. Every other unlocked, sync-locked track closes the same
//! range so it stays in sync; if one of them has a clip inside it, the edit
//! is refused rather than cutting through it, as ripple delete is. Markers
//! and titles do not move.

use super::links::{clip_end, representable};
use super::operations::ensure_track_editable;
use super::ripple::{ensure_no_overlaps, ripple_tracks};
use super::{CommandError, Project, RationalTime, SequenceId, TrackId};
use std::collections::BTreeSet;

/// Closes `start..end` on `track_id`. Returns the number of clips moved on
/// that track.
pub(super) fn ripple_delete_gap(
    project: &mut Project,
    sequence_id: SequenceId,
    track_id: TrackId,
    start: RationalTime,
    end: RationalTime,
) -> Result<usize, CommandError> {
    if start.is_negative() || end <= start {
        return Err(CommandError::NotAGap(
            "the range must start at or after 0 and end after it starts",
        ));
    }
    let length = end.checked_sub(start).map_err(|_| representable("gap"))?;
    let sequence = project
        .sequences
        .get(&sequence_id)
        .ok_or(CommandError::SequenceNotFound)?;
    let track = sequence
        .tracks
        .iter()
        .find(|track| track.id == track_id)
        .ok_or(CommandError::TrackNotFound)?;
    ensure_track_editable(track)?;
    let overlaps = |clip: &prism_project::Clip| -> Result<bool, CommandError> {
        Ok(clip.timeline_start < end && clip_end(clip)? > start)
    };
    for clip in &track.clips {
        if overlaps(clip)? {
            return Err(CommandError::NotAGap("a clip is in the range"));
        }
    }
    if !track.clips.iter().any(|clip| clip.timeline_start >= end) {
        return Err(CommandError::NotAGap("nothing follows it on the track"));
    }
    let edited = BTreeSet::from([track_id]);
    let shifting = ripple_tracks(project, sequence_id, &edited);
    for other in sequence
        .tracks
        .iter()
        .filter(|other| other.id != track_id && shifting.contains(&other.id))
    {
        for clip in &other.clips {
            if overlaps(clip)? {
                return Err(CommandError::SyncLockedClipInRange);
            }
        }
    }
    let sequence = project
        .sequences
        .get_mut(&sequence_id)
        .ok_or(CommandError::SequenceNotFound)?;
    let mut moved = 0;
    for track in sequence
        .tracks
        .iter_mut()
        .filter(|track| shifting.contains(&track.id))
    {
        for clip in track
            .clips
            .iter_mut()
            .filter(|clip| clip.timeline_start >= end)
        {
            clip.timeline_start = clip
                .timeline_start
                .checked_sub(length)
                .map_err(|_| representable("timeline_start"))?;
            if track.id == track_id {
                moved += 1;
            }
        }
    }
    ensure_no_overlaps(project, sequence_id)?;
    Ok(moved)
}
