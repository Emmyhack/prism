//! Multi-clip commands for multiselection. Each command expands the selection
//! with linked partners and is validated against the final state, because a
//! sequence of single-clip moves can collide transiently.

use super::links::linked_peers;
use super::operations::{delete_clip, ensure_track_editable};
use super::{ClipId, ClipRef, CommandError, Event, Project, RationalTime, SequenceId, TrackId};
use std::collections::{BTreeMap, BTreeSet};

/// Validates a selection and adds every linked partner, grouped by track.
pub(super) fn expand_selection(
    project: &Project,
    sequence_id: SequenceId,
    clips: &[ClipRef],
) -> Result<BTreeMap<TrackId, BTreeSet<ClipId>>, CommandError> {
    if clips.is_empty() {
        return Err(CommandError::EmptyField { field: "clips" });
    }
    let sequence = project
        .sequences
        .get(&sequence_id)
        .ok_or(CommandError::SequenceNotFound)?;
    let mut selected: BTreeMap<TrackId, BTreeSet<ClipId>> = BTreeMap::new();
    for clip in clips {
        let track = sequence
            .tracks
            .iter()
            .find(|track| track.id == clip.track_id)
            .ok_or(CommandError::TrackNotFound)?;
        if !track
            .clips
            .iter()
            .any(|candidate| candidate.id == clip.clip_id)
        {
            return Err(CommandError::ClipNotFound);
        }
        if !selected
            .entry(clip.track_id)
            .or_default()
            .insert(clip.clip_id)
        {
            return Err(CommandError::DuplicateId);
        }
    }
    let named: Vec<ClipId> = clips.iter().map(|clip| clip.clip_id).collect();
    for clip_id in named {
        for (track_id, peer) in linked_peers(project, sequence_id, clip_id) {
            selected.entry(track_id).or_default().insert(peer.id);
        }
    }
    for track_id in selected.keys() {
        let track = sequence
            .tracks
            .iter()
            .find(|track| track.id == *track_id)
            .ok_or(CommandError::TrackNotFound)?;
        ensure_track_editable(track)?;
    }
    Ok(selected)
}

fn count(selected: &BTreeMap<TrackId, BTreeSet<ClipId>>) -> usize {
    selected.values().map(BTreeSet::len).sum()
}

/// Moves every selected clip (and linked partner) by `delta` on its track.
pub(super) fn move_clips(
    project: &mut Project,
    sequence_id: SequenceId,
    clips: &[ClipRef],
    delta: RationalTime,
) -> Result<Event, CommandError> {
    let selected = expand_selection(project, sequence_id, clips)?;
    let sequence = project
        .sequences
        .get_mut(&sequence_id)
        .ok_or(CommandError::SequenceNotFound)?;
    for track in &mut sequence.tracks {
        let Some(moving) = selected.get(&track.id) else {
            continue;
        };
        for clip in track
            .clips
            .iter_mut()
            .filter(|clip| moving.contains(&clip.id))
        {
            clip.timeline_start =
                clip.timeline_start
                    .checked_add(delta)
                    .map_err(|_| CommandError::InvalidTime {
                        field: "delta",
                        constraint: "representable",
                    })?;
            if !clip.timeline_start.is_non_negative() {
                return Err(CommandError::InvalidTime {
                    field: "delta",
                    constraint: "must keep every clip at or after sequence start",
                });
            }
        }
        track.clips.sort_by_key(|clip| clip.timeline_start);
        for pair in track.clips.windows(2) {
            let end = pair[0]
                .timeline_start
                .checked_add(pair[0].source_duration)
                .map_err(|_| CommandError::InvalidTime {
                    field: "timeline_end",
                    constraint: "representable",
                })?;
            if end > pair[1].timeline_start {
                return Err(CommandError::ClipOverlap);
            }
        }
    }
    Ok(Event::ClipsMoved {
        count: count(&selected),
        delta,
    })
}

/// Deletes every selected clip and linked partner, leaving gaps.
pub(super) fn delete_clips(
    project: &mut Project,
    sequence_id: SequenceId,
    clips: &[ClipRef],
) -> Result<Event, CommandError> {
    let selected = expand_selection(project, sequence_id, clips)?;
    for (track_id, clip_ids) in &selected {
        for clip_id in clip_ids {
            delete_clip(project, sequence_id, *track_id, *clip_id)?;
        }
    }
    Ok(Event::ClipsDeleted {
        count: count(&selected),
    })
}
