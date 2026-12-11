//! Deleting tracks and moving clips between them.

use super::operations::{ensure_range_available, ensure_track_editable, move_clip};
use super::{CommandError, Event};
use prism_core::{ClipId, SequenceId, TrackId};
use prism_project::{Project, TrackAudio};
use prism_timeline::RationalTime;
use std::collections::BTreeSet;

/// Removes a track with its clips, and everything that only existed for those
/// clips: keyframes, link membership and transitions. Its mix settings go too.
pub(super) fn delete_track(
    project: &mut Project,
    sequence_id: SequenceId,
    track_id: TrackId,
) -> Result<Event, CommandError> {
    let clip_ids: BTreeSet<ClipId> = {
        let sequence = project
            .sequences
            .get_mut(&sequence_id)
            .ok_or(CommandError::SequenceNotFound)?;
        let index = sequence
            .tracks
            .iter()
            .position(|track| track.id == track_id)
            .ok_or(CommandError::TrackNotFound)?;
        ensure_track_editable(&sequence.tracks[index])?;
        let track = sequence.tracks.remove(index);
        let clip_ids: BTreeSet<ClipId> = track.clips.iter().map(|clip| clip.id).collect();
        sequence.transitions.retain(|transition| {
            !clip_ids.contains(&transition.outgoing_clip)
                && !clip_ids.contains(&transition.incoming_clip)
        });
        clip_ids
    };
    for clip_id in &clip_ids {
        project.remove_clip_keyframes(*clip_id);
        project.detach_clip_from_link(*clip_id);
    }
    project.set_track_audio(track_id, TrackAudio::default());
    project.set_track_submix(track_id, None);
    project.set_sync_locked(track_id, true);
    Ok(Event::TrackDeleted {
        sequence_id,
        id: track_id,
        clip_count: clip_ids.len(),
    })
}

/// A clip move between tracks.
pub(super) struct TrackMove {
    pub sequence_id: SequenceId,
    pub clip_id: ClipId,
    pub from_track_id: TrackId,
    pub to_track_id: TrackId,
    pub timeline_start: RationalTime,
}

/// Moves a clip to another track of the same kind at `timeline_start`.
pub(super) fn move_clip_to_track(
    project: &mut Project,
    request: &TrackMove,
) -> Result<Event, CommandError> {
    if !request.timeline_start.is_non_negative() {
        return Err(CommandError::InvalidTime {
            field: "timeline_start",
            constraint: "non-negative",
        });
    }
    if request.from_track_id == request.to_track_id {
        return move_clip(
            project,
            request.sequence_id,
            request.from_track_id,
            request.clip_id,
            request.timeline_start,
        );
    }
    let sequence = project
        .sequences
        .get_mut(&request.sequence_id)
        .ok_or(CommandError::SequenceNotFound)?;
    let position = |id: TrackId| {
        sequence
            .tracks
            .iter()
            .position(|track| track.id == id)
            .ok_or(CommandError::TrackNotFound)
    };
    let (from, to) = (
        position(request.from_track_id)?,
        position(request.to_track_id)?,
    );
    ensure_track_editable(&sequence.tracks[from])?;
    ensure_track_editable(&sequence.tracks[to])?;
    if sequence.tracks[from].kind != sequence.tracks[to].kind {
        return Err(CommandError::TrackKindMismatch);
    }
    let index = sequence.tracks[from]
        .clips
        .iter()
        .position(|clip| clip.id == request.clip_id)
        .ok_or(CommandError::ClipNotFound)?;
    let duration = sequence.tracks[from].clips[index]
        .timeline_duration()
        .map_err(|error| CommandError::Commit(error.to_string()))?;
    ensure_range_available(&sequence.tracks[to], request.timeline_start, duration, None)?;
    let mut clip = sequence.tracks[from].clips.remove(index);
    clip.timeline_start = request.timeline_start;
    let destination = &mut sequence.tracks[to];
    destination.clips.push(clip);
    destination.clips.sort_by_key(|clip| clip.timeline_start);
    sequence.transitions.retain(|transition| {
        transition.outgoing_clip != request.clip_id && transition.incoming_clip != request.clip_id
    });
    Ok(Event::ClipMovedToTrack {
        id: request.clip_id,
        track_id: request.to_track_id,
        timeline_start: request.timeline_start,
    })
}
