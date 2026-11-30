//! Split and duplicate of linked clips with caller-chosen identifiers.
//!
//! Commands never invent identifiers, so an edit that creates a clip for each
//! affected link member takes an explicit `linked_ids` mapping, plus a new
//! link ID when a new group forms. Incomplete, extra or reused identifiers
//! reject the whole command.

use super::links::{clip_end, find_clip, link_clips, linked_peers, representable};
use super::operations::{duplicate_clip, split_clip};
use super::{ClipId, CommandError, Event, LinkId, Project, RationalTime, SequenceId, TrackId};
use prism_project::ClipLink;
use std::collections::{BTreeMap, BTreeSet};

/// The new clip ID a linked edit assigns for one other member of the group.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct LinkedClipId {
    /// Existing linked member clip.
    pub clip_id: ClipId,
    /// Caller-chosen ID for the clip the edit creates from that member.
    pub new_clip_id: ClipId,
}

/// Validates that `linked_ids` names exactly the `expected` clips and that
/// every new ID is distinct, differs from the other new IDs in `reserved` and
/// is unused in the project.
pub(super) fn id_mapping(
    project: &Project,
    linked_ids: &[LinkedClipId],
    expected: &BTreeSet<ClipId>,
    reserved: &[ClipId],
) -> Result<BTreeMap<ClipId, ClipId>, CommandError> {
    let mapping: BTreeMap<ClipId, ClipId> = linked_ids
        .iter()
        .map(|entry| (entry.clip_id, entry.new_clip_id))
        .collect();
    if mapping.len() != linked_ids.len() || mapping.keys().ne(expected.iter()) {
        return Err(CommandError::LinkedIdsMismatch);
    }
    let mut fresh = BTreeSet::new();
    for new_id in reserved.iter().chain(mapping.values()) {
        if !fresh.insert(*new_id) {
            return Err(CommandError::DuplicateId);
        }
    }
    let in_use = project
        .sequences
        .values()
        .flat_map(|sequence| &sequence.tracks)
        .flat_map(|track| &track.clips)
        .any(|clip| fresh.contains(&clip.id));
    if in_use {
        return Err(CommandError::DuplicateId);
    }
    Ok(mapping)
}

/// Rejects linked IDs on an edit whose clip has no link group.
fn ensure_no_linked_ids(
    linked_ids: &[LinkedClipId],
    new_link_id: Option<LinkId>,
) -> Result<(), CommandError> {
    if linked_ids.is_empty() && new_link_id.is_none() {
        Ok(())
    } else {
        Err(CommandError::LinkedIdsMismatch)
    }
}

/// Identifiers for a split: the primary clip's new right half, the other
/// members' right halves, and the link ID for the right-hand group.
pub(super) struct SplitIds<'a> {
    pub(super) right_clip_id: ClipId,
    pub(super) linked_ids: &'a [LinkedClipId],
    pub(super) new_link_id: Option<LinkId>,
}

/// Splits a clip and every linked member that strictly contains the split
/// position. Left halves and members wholly before the position keep the
/// original group; right halves and members at or after it form a new group
/// under `new_link_id`. A side with fewer than two clips forms no group, and
/// `new_link_id` must then be omitted.
pub(super) fn split_linked(
    project: &mut Project,
    sequence_id: SequenceId,
    track_id: TrackId,
    clip_id: ClipId,
    position: RationalTime,
    ids: &SplitIds<'_>,
) -> Result<Event, CommandError> {
    let Some(link) = project.link_of_clip(clip_id).cloned() else {
        ensure_no_linked_ids(ids.linked_ids, ids.new_link_id)?;
        return split_clip(
            project,
            sequence_id,
            track_id,
            clip_id,
            ids.right_clip_id,
            position,
        );
    };
    find_clip(project, sequence_id, track_id, clip_id)?;
    let peers = linked_peers(project, sequence_id, clip_id);
    let mut straddling = BTreeSet::new();
    let mut left = BTreeSet::from([clip_id]);
    let mut right = BTreeSet::from([ids.right_clip_id]);
    for (_, peer) in &peers {
        if peer.timeline_start >= position {
            right.insert(peer.id);
        } else if clip_end(peer)? > position {
            straddling.insert(peer.id);
        } else {
            left.insert(peer.id);
        }
    }
    let mapping = id_mapping(project, ids.linked_ids, &straddling, &[ids.right_clip_id])?;
    left.extend(mapping.keys());
    right.extend(mapping.values());
    let event = split_clip(
        project,
        sequence_id,
        track_id,
        clip_id,
        ids.right_clip_id,
        position,
    )?;
    for (peer_track, peer) in &peers {
        if let Some(new_id) = mapping.get(&peer.id) {
            split_clip(
                project,
                sequence_id,
                *peer_track,
                peer.id,
                *new_id,
                position,
            )?;
        }
    }
    regroup(project, &link, left, right, ids.new_link_id)?;
    Ok(event)
}

/// Replaces `link` with a left group (keeping its ID) and a right group under
/// `new_link_id`, dropping either side that has fewer than two clips.
pub(super) fn regroup(
    project: &mut Project,
    link: &ClipLink,
    left: BTreeSet<ClipId>,
    right: BTreeSet<ClipId>,
    new_link_id: Option<LinkId>,
) -> Result<(), CommandError> {
    let right_link = match (right.len() >= 2, new_link_id) {
        (true, Some(id)) => Some(id),
        (false, None) => None,
        _ => return Err(CommandError::LinkedIdsMismatch),
    };
    if let Some(id) = right_link
        && (id == link.id || project.clip_link(id).is_some())
    {
        return Err(CommandError::DuplicateId);
    }
    project.remove_clip_link(link.id);
    for (id, clips) in [(Some(link.id), left), (right_link, right)] {
        if let Some(id) = id
            && clips.len() >= 2
        {
            project.insert_clip_link(ClipLink {
                id,
                sequence_id: link.sequence_id,
                clips,
            });
        }
    }
    Ok(())
}

/// Duplicates a clip and every member of its link group by the same offset;
/// the duplicates form a new group under `new_link_id`.
#[allow(clippy::too_many_arguments)]
pub(super) fn duplicate_linked(
    project: &mut Project,
    sequence_id: SequenceId,
    track_id: TrackId,
    clip_id: ClipId,
    new_clip_id: ClipId,
    timeline_start: RationalTime,
    linked_ids: &[LinkedClipId],
    new_link_id: Option<LinkId>,
) -> Result<Event, CommandError> {
    if project.link_of_clip(clip_id).is_none() {
        ensure_no_linked_ids(linked_ids, new_link_id)?;
        return duplicate_clip(
            project,
            sequence_id,
            track_id,
            clip_id,
            new_clip_id,
            timeline_start,
        );
    }
    let original = find_clip(project, sequence_id, track_id, clip_id)?.timeline_start;
    let delta = timeline_start
        .checked_sub(original)
        .map_err(|_| representable("timeline_start"))?;
    let peers = linked_peers(project, sequence_id, clip_id);
    let members = peers.iter().map(|(_, peer)| peer.id).collect();
    let mapping = id_mapping(project, linked_ids, &members, &[new_clip_id])?;
    let new_link_id = new_link_id.ok_or(CommandError::LinkedIdsMismatch)?;
    let event = duplicate_clip(
        project,
        sequence_id,
        track_id,
        clip_id,
        new_clip_id,
        timeline_start,
    )?;
    let mut duplicates = vec![new_clip_id];
    for (peer_track, peer) in &peers {
        let new_id = *mapping
            .get(&peer.id)
            .ok_or(CommandError::LinkedIdsMismatch)?;
        let start = peer
            .timeline_start
            .checked_add(delta)
            .map_err(|_| representable("timeline_start"))?;
        duplicate_clip(project, sequence_id, *peer_track, peer.id, new_id, start)?;
        duplicates.push(new_id);
    }
    link_clips(project, sequence_id, new_link_id, &duplicates)?;
    Ok(event)
}
