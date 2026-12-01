//! Track removal.

use super::operations::ensure_track_editable;
use super::{CommandError, Event};
use prism_core::{ClipId, SequenceId, TrackId};
use prism_project::{Project, TrackAudio};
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
    Ok(Event::TrackDeleted {
        sequence_id,
        id: track_id,
        clip_count: clip_ids.len(),
    })
}
