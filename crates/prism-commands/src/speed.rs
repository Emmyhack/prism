//! Clip speed.

use super::links::linked_peers;
use super::operations::{ensure_range_available, ensure_track_editable, find_track_mut};
use super::{CommandError, Event};
use prism_core::{ClipId, SequenceId, TrackId};
use prism_project::{Clip, ClipFades, Project};
use prism_timeline::RationalTime;

/// Sets a clip's speed, and its linked partners' so picture and sound stay in
/// sync. The start and source range are kept, so the clip's timeline length
/// becomes `source_duration / speed`; a clip that would overlap the next is
/// refused. Keyframes and fades scale so each stays on the same frame.
pub(super) fn set_clip_speed(
    project: &mut Project,
    sequence_id: SequenceId,
    track_id: TrackId,
    clip_id: ClipId,
    speed: RationalTime,
) -> Result<Event, CommandError> {
    if !Clip::is_valid_speed(speed) {
        return Err(CommandError::InvalidClipSpeed);
    }
    let mut members = vec![(track_id, clip_id)];
    members.extend(
        linked_peers(project, sequence_id, clip_id)
            .into_iter()
            .map(|(peer_track, peer)| (peer_track, peer.id)),
    );
    for (member_track, member_id) in members {
        let old_speed = {
            let track = find_track_mut(project, sequence_id, member_track)?;
            ensure_track_editable(track)?;
            let clip = track
                .clips
                .iter()
                .find(|clip| clip.id == member_id)
                .ok_or(CommandError::ClipNotFound)?
                .clone();
            if clip.speed == speed {
                continue;
            }
            let length = Clip {
                speed,
                ..clip.clone()
            }
            .timeline_duration()
            .map_err(|error| CommandError::Commit(error.to_string()))?;
            ensure_range_available(track, clip.timeline_start, length, Some(member_id))?;
            if let Some(stored) = track.clips.iter_mut().find(|stored| stored.id == member_id) {
                stored.speed = speed;
            }
            clip.speed
        };
        // Clip-local times scale by old speed / new speed.
        let rescale = |time: RationalTime| {
            time.checked_mul_ratio(old_speed, speed)
                .map_err(|error| CommandError::Commit(error.to_string()))
        };
        let mut keyframes = project.clip_keyframes(member_id).to_vec();
        for keyframe in &mut keyframes {
            keyframe.time = rescale(keyframe.time)?;
        }
        project.set_clip_keyframes(member_id, keyframes);
        let fades = project.clip_fades(member_id);
        if fades != ClipFades::default() {
            project.set_clip_fades(
                member_id,
                ClipFades {
                    fade_in: rescale(fades.fade_in)?,
                    fade_out: rescale(fades.fade_out)?,
                },
            );
        }
    }
    Ok(Event::ClipSpeedChanged { id: clip_id, speed })
}
