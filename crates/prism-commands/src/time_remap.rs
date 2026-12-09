//! Setting a clip's time remap (`docs/QUESTIONS.md`, "Time remapping").

use super::operations::{ensure_track_editable, find_track_mut};
use super::{CommandError, Event};
use prism_core::{ClipId, SequenceId, TrackId};
use prism_project::{Project, TrackKind, time_remap_problem};
use prism_timeline::RetimePoint;

/// Sets or removes a video clip's time remap. The points must fit the clip
/// as it is (see [`time_remap_problem`]); a held clip is refused.
pub(super) fn set_clip_time_remap(
    project: &mut Project,
    sequence_id: SequenceId,
    track_id: TrackId,
    clip_id: ClipId,
    points: Option<Vec<RetimePoint>>,
) -> Result<Event, CommandError> {
    let track = find_track_mut(project, sequence_id, track_id)?;
    ensure_track_editable(track)?;
    if track.kind != TrackKind::Video {
        return Err(CommandError::InvalidTimeRemap(
            "time remapping applies to video clips",
        ));
    }
    let clip = track
        .clips
        .iter()
        .find(|clip| clip.id == clip_id)
        .ok_or(CommandError::ClipNotFound)?
        .clone();
    if let Some(points) = &points {
        if let Some(problem) = time_remap_problem(&clip, points) {
            return Err(CommandError::InvalidTimeRemap(problem));
        }
        if project.clip_hold(clip_id).is_some() {
            return Err(CommandError::InvalidTimeRemap(
                "release the clip's frame hold before remapping it",
            ));
        }
    }
    let count = points.as_ref().map_or(0, Vec::len);
    project.set_clip_time_remap(clip_id, points);
    Ok(Event::ClipTimeRemapChanged {
        id: clip_id,
        points: count,
    })
}
