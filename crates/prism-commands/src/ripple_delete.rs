//! Ripple delete under track sync-lock.
//!
//! The deleted clips and their linked partners leave their tracks, and each
//! of those tracks closes its own gap. Every other unlocked, sync-locked
//! track closes the same time range so it stays in sync; if one of them has
//! a clip inside that range the whole delete is refused rather than cutting
//! through it. Markers and titles do not move.

use super::links::{clip_end, linked_peers, representable};
use super::operations::ripple_delete;
use super::ripple::{ensure_no_overlaps, ripple_tracks};
use super::{ClipRef, CommandError, Project, RationalTime, SequenceId, TrackId};
use std::collections::BTreeSet;

/// Ripple-deletes `clips` and their linked partners in one step. Returns the
/// number of clips shifted on the deleted clips' own tracks.
pub(super) fn ripple_delete_clips(
    project: &mut Project,
    sequence_id: SequenceId,
    clips: &[ClipRef],
) -> Result<usize, CommandError> {
    if clips.is_empty() {
        return Err(CommandError::EmptyField { field: "clips" });
    }
    let sequence = project
        .sequences
        .get(&sequence_id)
        .ok_or(CommandError::SequenceNotFound)?;
    // Every member with its timeline range, latest first.
    let mut members: Vec<(TrackId, super::ClipId, RationalTime, RationalTime)> = Vec::new();
    let mut seen = BTreeSet::new();
    for clip in clips {
        let track = sequence
            .tracks
            .iter()
            .find(|track| track.id == clip.track_id)
            .ok_or(CommandError::TrackNotFound)?;
        let found = track
            .clips
            .iter()
            .find(|candidate| candidate.id == clip.clip_id)
            .ok_or(CommandError::ClipNotFound)?;
        let mut group = vec![(track.id, found.clone())];
        group.extend(linked_peers(project, sequence_id, clip.clip_id));
        for (track_id, member) in group {
            if seen.insert(member.id) {
                members.push((
                    track_id,
                    member.id,
                    member.timeline_start,
                    clip_end(&member)?,
                ));
            }
        }
    }
    members.sort_by(|a, b| b.2.cmp(&a.2));
    let edited: BTreeSet<TrackId> = members.iter().map(|member| member.0).collect();
    let others: BTreeSet<TrackId> = ripple_tracks(project, sequence_id, &edited)
        .difference(&edited)
        .copied()
        .collect();
    let ranges = merged_ranges(members.iter().map(|member| (member.2, member.3)).collect());
    // Refuse before changing anything if a synced track has a clip in a range.
    for track in sequence
        .tracks
        .iter()
        .filter(|track| others.contains(&track.id))
    {
        for clip in &track.clips {
            let end = clip_end(clip)?;
            if ranges
                .iter()
                .any(|(start, stop)| clip.timeline_start < *stop && end > *start)
            {
                return Err(CommandError::SyncLockedClipInRange);
            }
        }
    }
    let mut shifted = 0;
    for (track_id, clip_id, ..) in &members {
        if let super::Event::ClipRippleDeleted { shifted_count, .. } =
            ripple_delete(project, sequence_id, *track_id, *clip_id)?
        {
            shifted += shifted_count;
        }
    }
    let sequence = project
        .sequences
        .get_mut(&sequence_id)
        .ok_or(CommandError::SequenceNotFound)?;
    for track in sequence
        .tracks
        .iter_mut()
        .filter(|track| others.contains(&track.id))
    {
        // Latest range first, so earlier ranges see unshifted times.
        for (start, stop) in ranges.iter().rev() {
            let length = stop
                .checked_sub(*start)
                .map_err(|_| representable("range"))?;
            for clip in track
                .clips
                .iter_mut()
                .filter(|clip| clip.timeline_start >= *stop)
            {
                clip.timeline_start = clip
                    .timeline_start
                    .checked_sub(length)
                    .map_err(|_| representable("timeline_start"))?;
            }
        }
    }
    ensure_no_overlaps(project, sequence_id)?;
    Ok(shifted)
}

/// Sorted, non-overlapping union of `ranges`.
fn merged_ranges(
    mut ranges: Vec<(RationalTime, RationalTime)>,
) -> Vec<(RationalTime, RationalTime)> {
    ranges.sort();
    let mut merged: Vec<(RationalTime, RationalTime)> = Vec::new();
    for (start, end) in ranges {
        match merged.last_mut() {
            Some(last) if start <= last.1 => last.1 = last.1.max(end),
            _ => merged.push((start, end)),
        }
    }
    merged
}
