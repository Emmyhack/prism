//! Link and unlink commands for persisted linked-clip groups.

use super::operations::ensure_track_editable;
use super::{ClipId, ClipLinkViolation, CommandError, Event, LinkId, Project, SequenceId};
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
