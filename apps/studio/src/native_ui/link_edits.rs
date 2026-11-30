//! Studio command builders that respect persisted link groups.
//!
//! The engine applies move, delete, ripple delete, trims, split and duplicate
//! of a linked clip to its whole group, so Studio sends one command for the
//! group and supplies every identifier the engine needs. Unlinked clips keep
//! the aligned-A/V fallback in `native_ui.rs`.

use prism_commands::{Command, LinkedClipId, SplitLinkId};
use prism_core::{ClipId, LinkId, TrackId};
use prism_project::{Clip, Project, Sequence};
use prism_timeline::RationalTime;
use std::collections::BTreeSet;

fn end(clip: &Clip) -> Option<RationalTime> {
    clip.timeline_start.checked_add(clip.source_duration).ok()
}

fn straddles(clip: &Clip, time: RationalTime) -> bool {
    clip.timeline_start < time && end(clip).is_some_and(|end| end > time)
}

/// Other members of `clip_id`'s link group with their tracks, in track order.
pub(super) fn linked_peers<'a>(
    project: &Project,
    sequence: &'a Sequence,
    clip_id: ClipId,
) -> Vec<(TrackId, &'a Clip)> {
    let Some(link) = project.link_of_clip(clip_id) else {
        return Vec::new();
    };
    sequence
        .tracks
        .iter()
        .flat_map(|track| track.clips.iter().map(move |clip| (track.id, clip)))
        .filter(|(_, clip)| clip.id != clip_id && link.clips.contains(&clip.id))
        .collect()
}

/// One `SplitClip` for `clip` that also splits every linked member strictly
/// containing `position`, with a new group for the right-hand side when it
/// keeps two or more clips.
pub(super) fn split_command(
    project: &Project,
    sequence: &Sequence,
    track_id: TrackId,
    clip: &Clip,
    position: RationalTime,
) -> Command {
    let peers = linked_peers(project, sequence, clip.id);
    let linked_ids: Vec<LinkedClipId> = peers
        .iter()
        .filter(|(_, peer)| straddles(peer, position))
        .map(|(_, peer)| LinkedClipId {
            clip_id: peer.id,
            new_clip_id: ClipId::new(),
        })
        .collect();
    let after = peers
        .iter()
        .filter(|(_, peer)| peer.timeline_start >= position)
        .count();
    let right_side = 1 + linked_ids.len() + after;
    Command::SplitClip {
        sequence_id: sequence.id,
        track_id,
        clip_id: clip.id,
        right_clip_id: ClipId::new(),
        timeline_position: position,
        new_link_id: (!peers.is_empty() && right_side >= 2).then(LinkId::new),
        linked_ids,
    }
}

/// One `DuplicateClip` for `clip`; a linked clip duplicates its whole group
/// at the same offset into a new group.
pub(super) fn duplicate_command(
    project: &Project,
    sequence: &Sequence,
    track_id: TrackId,
    clip: &Clip,
    timeline_start: RationalTime,
) -> Command {
    let peers = linked_peers(project, sequence, clip.id);
    Command::DuplicateClip {
        sequence_id: sequence.id,
        track_id,
        clip_id: clip.id,
        new_clip_id: ClipId::new(),
        timeline_start,
        new_link_id: (!peers.is_empty()).then(LinkId::new),
        linked_ids: peers
            .iter()
            .map(|(_, peer)| LinkedClipId {
                clip_id: peer.id,
                new_clip_id: ClipId::new(),
            })
            .collect(),
    }
}

/// Fresh right-half IDs for every clip on an unlocked track that strictly
/// contains `time`, as `InsertEdit` requires.
pub(super) fn insert_split_ids(sequence: &Sequence, time: RationalTime) -> Vec<LinkedClipId> {
    sequence
        .tracks
        .iter()
        .filter(|track| !track.locked)
        .flat_map(|track| &track.clips)
        .filter(|clip| straddles(clip, time))
        .map(|clip| LinkedClipId {
            clip_id: clip.id,
            new_clip_id: ClipId::new(),
        })
        .collect()
}

/// Fresh right-hand group IDs for every link group an insert at `time` splits
/// and whose right-hand side keeps two or more clips.
pub(super) fn insert_split_link_ids(
    project: &Project,
    sequence: &Sequence,
    time: RationalTime,
    split_ids: &[LinkedClipId],
) -> Vec<SplitLinkId> {
    let split: BTreeSet<ClipId> = split_ids.iter().map(|entry| entry.clip_id).collect();
    let affected: BTreeSet<LinkId> = split
        .iter()
        .filter_map(|clip_id| project.link_of_clip(*clip_id).map(|link| link.id))
        .collect();
    affected
        .into_iter()
        .filter(|link_id| {
            let Some(link) = project.clip_link(*link_id) else {
                return false;
            };
            let right = sequence
                .tracks
                .iter()
                .flat_map(|track| &track.clips)
                .filter(|clip| link.clips.contains(&clip.id))
                .filter(|clip| clip.timeline_start >= time || split.contains(&clip.id))
                .count();
            right >= 2
        })
        .map(|link_id| SplitLinkId {
            link_id,
            new_link_id: LinkId::new(),
        })
        .collect()
}

/// Fresh trailing-part IDs for every clip on `targets` that spans the whole
/// range [`start`, `end`), as `OverwriteEdit` requires.
pub(super) fn overwrite_split_ids(
    sequence: &Sequence,
    targets: &[TrackId],
    start: RationalTime,
    end_time: RationalTime,
) -> Vec<LinkedClipId> {
    sequence
        .tracks
        .iter()
        .filter(|track| targets.contains(&track.id))
        .flat_map(|track| &track.clips)
        .filter(|clip| clip.timeline_start < start && end(clip).is_some_and(|end| end > end_time))
        .map(|clip| LinkedClipId {
            clip_id: clip.id,
            new_clip_id: ClipId::new(),
        })
        .collect()
}
