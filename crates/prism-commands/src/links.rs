//! Link and unlink commands for persisted linked-clip groups.

use super::operations::{delete_clip, ensure_track_editable, move_clip, ripple_delete, trim_clip};
use super::{
    Clip, ClipId, ClipLinkViolation, CommandError, Event, LinkId, Project, RationalTime,
    SequenceId, TrackId,
};
use prism_project::ClipLink;
use std::collections::BTreeSet;

/// Ensures every member of a group sits on an editable track of `sequence_id`.
fn ensure_members_editable(
    project: &Project,
    sequence_id: SequenceId,
    clips: &BTreeSet<ClipId>,
) -> Result<(), CommandError> {
    let sequence = project
        .sequences
        .get(&sequence_id)
        .ok_or(CommandError::SequenceNotFound)?;
    let mut tracks = BTreeSet::new();
    for clip_id in clips {
        let track = sequence
            .tracks
            .iter()
            .find(|track| track.clips.iter().any(|clip| clip.id == *clip_id))
            .ok_or(CommandError::ClipNotFound)?;
        ensure_track_editable(track)?;
        if !tracks.insert(track.id) {
            return Err(CommandError::InvalidLink(ClipLinkViolation::SharedTrack));
        }
    }
    Ok(())
}

pub(super) fn link_clips(
    project: &mut Project,
    sequence_id: SequenceId,
    link_id: LinkId,
    clip_ids: &[ClipId],
) -> Result<Event, CommandError> {
    let clips: BTreeSet<ClipId> = clip_ids.iter().copied().collect();
    if clips.len() != clip_ids.len() {
        return Err(CommandError::DuplicateId);
    }
    if clips.len() < 2 {
        return Err(CommandError::InvalidLink(ClipLinkViolation::TooFewClips));
    }
    if project.clip_link(link_id).is_some() {
        return Err(CommandError::DuplicateId);
    }
    ensure_members_editable(project, sequence_id, &clips)?;
    if clips
        .iter()
        .any(|clip_id| project.link_of_clip(*clip_id).is_some())
    {
        return Err(CommandError::InvalidLink(
            ClipLinkViolation::ClipInMultipleLinks,
        ));
    }
    let clip_count = clips.len();
    project.insert_clip_link(ClipLink {
        id: link_id,
        sequence_id,
        clips,
    });
    Ok(Event::ClipsLinked {
        id: link_id,
        clip_count,
    })
}

pub(super) fn unlink_clips(
    project: &mut Project,
    sequence_id: SequenceId,
    link_id: LinkId,
) -> Result<Event, CommandError> {
    let clips = match project.clip_link(link_id) {
        Some(link) if link.sequence_id == sequence_id => link.clips.clone(),
        _ => return Err(CommandError::LinkNotFound),
    };
    ensure_members_editable(project, sequence_id, &clips)?;
    project.remove_clip_link(link_id);
    Ok(Event::ClipsUnlinked { id: link_id })
}

/// Other members of `clip_id`'s link group, with their tracks, as they were
/// before the edit. Empty when the clip is not linked.
pub(super) fn linked_peers(
    project: &Project,
    sequence_id: SequenceId,
    clip_id: ClipId,
) -> Vec<(TrackId, Clip)> {
    let (Some(link), Some(sequence)) = (
        project.link_of_clip(clip_id),
        project.sequences.get(&sequence_id),
    ) else {
        return Vec::new();
    };
    sequence
        .tracks
        .iter()
        .flat_map(|track| track.clips.iter().map(move |clip| (track.id, clip)))
        .filter(|(_, clip)| clip.id != clip_id && link.clips.contains(&clip.id))
        .map(|(track_id, clip)| (track_id, clip.clone()))
        .collect()
}

pub(super) fn find_clip(
    project: &Project,
    sequence_id: SequenceId,
    track_id: TrackId,
    clip_id: ClipId,
) -> Result<Clip, CommandError> {
    project
        .sequences
        .get(&sequence_id)
        .ok_or(CommandError::SequenceNotFound)?
        .tracks
        .iter()
        .find(|track| track.id == track_id)
        .ok_or(CommandError::TrackNotFound)?
        .clips
        .iter()
        .find(|clip| clip.id == clip_id)
        .cloned()
        .ok_or(CommandError::ClipNotFound)
}

pub(super) fn clip_end(clip: &Clip) -> Result<RationalTime, CommandError> {
    clip.timeline_end()
        .map_err(|_| representable("timeline_end"))
}

pub(super) const fn representable(field: &'static str) -> CommandError {
    CommandError::InvalidTime {
        field,
        constraint: "representable",
    }
}

/// Moves a clip and every member of its link group by the same delta.
pub(super) fn move_linked(
    project: &mut Project,
    sequence_id: SequenceId,
    track_id: TrackId,
    clip_id: ClipId,
    timeline_start: RationalTime,
) -> Result<Event, CommandError> {
    let original = find_clip(project, sequence_id, track_id, clip_id)?.timeline_start;
    let peers = linked_peers(project, sequence_id, clip_id);
    let event = move_clip(project, sequence_id, track_id, clip_id, timeline_start)?;
    let delta = timeline_start
        .checked_sub(original)
        .map_err(|_| representable("timeline_start"))?;
    for (peer_track, peer) in peers {
        let start = peer
            .timeline_start
            .checked_add(delta)
            .map_err(|_| representable("timeline_start"))?;
        move_clip(project, sequence_id, peer_track, peer.id, start)?;
    }
    Ok(event)
}

/// Trims a clip; linked members that share the moved edge follow it with
/// edge-trim semantics. Members whose edges differ are left unchanged.
#[allow(clippy::too_many_arguments)]
pub(super) fn trim_linked(
    project: &mut Project,
    sequence_id: SequenceId,
    track_id: TrackId,
    clip_id: ClipId,
    timeline_start: RationalTime,
    source_start: RationalTime,
    source_duration: RationalTime,
) -> Result<Event, CommandError> {
    let before = find_clip(project, sequence_id, track_id, clip_id)?;
    let before_end = clip_end(&before)?;
    let peers = linked_peers(project, sequence_id, clip_id);
    let event = trim_clip(
        project,
        sequence_id,
        track_id,
        clip_id,
        timeline_start,
        source_start,
        source_duration,
    )?;
    let start_delta = timeline_start
        .checked_sub(before.timeline_start)
        .map_err(|_| representable("timeline_start"))?;
    // The trimmed clip's new timeline end, at its own speed.
    let trimmed = Clip {
        timeline_start,
        source_start,
        source_duration,
        ..before.clone()
    };
    let end_delta = trimmed
        .timeline_end()
        .and_then(|end| end.checked_sub(before_end))
        .map_err(|_| representable("timeline_end"))?;
    for (peer_track, peer) in peers {
        let (mut start, mut source, mut duration) =
            (peer.timeline_start, peer.source_start, peer.source_duration);
        let shares_end = clip_end(&peer)? == before_end;
        let mut changed = false;
        if !start_delta.is_zero() && peer.timeline_start == before.timeline_start {
            start = start
                .checked_add(start_delta)
                .map_err(|_| representable("timeline_start"))?;
            let source_delta = peer
                .source_span(start_delta)
                .map_err(|_| representable("source_start"))?;
            source = source
                .checked_add(source_delta)
                .map_err(|_| representable("source_start"))?;
            duration = duration
                .checked_sub(source_delta)
                .map_err(|_| representable("source_duration"))?;
            changed = true;
        }
        if !end_delta.is_zero() && shares_end {
            duration = duration
                .checked_add(
                    peer.source_span(end_delta)
                        .map_err(|_| representable("source_duration"))?,
                )
                .map_err(|_| representable("source_duration"))?;
            changed = true;
        }
        if changed {
            trim_clip(
                project,
                sequence_id,
                peer_track,
                peer.id,
                start,
                source,
                duration,
            )?;
        }
    }
    Ok(event)
}

/// Deletes a clip and every member of its link group.
pub(super) fn delete_linked(
    project: &mut Project,
    sequence_id: SequenceId,
    track_id: TrackId,
    clip_id: ClipId,
) -> Result<Event, CommandError> {
    let peers = linked_peers(project, sequence_id, clip_id);
    let event = delete_clip(project, sequence_id, track_id, clip_id)?;
    for (peer_track, peer) in peers {
        delete_clip(project, sequence_id, peer_track, peer.id)?;
    }
    Ok(event)
}

/// Ripple-deletes a clip and every member of its link group; each member
/// closes the gap on its own track.
pub(super) fn ripple_delete_linked(
    project: &mut Project,
    sequence_id: SequenceId,
    track_id: TrackId,
    clip_id: ClipId,
) -> Result<Event, CommandError> {
    let peers = linked_peers(project, sequence_id, clip_id);
    let event = ripple_delete(project, sequence_id, track_id, clip_id)?;
    for (peer_track, peer) in peers {
        ripple_delete(project, sequence_id, peer_track, peer.id)?;
    }
    Ok(event)
}
