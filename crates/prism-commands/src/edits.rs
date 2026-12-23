//! Insert and overwrite edits (Task 7).
//!
//! Both place one or more source ranges of equal duration on explicit target
//! tracks at one time. Every clip the edit creates gets a caller-chosen ID, so
//! the result is deterministic and dry-run equivalent.

use super::linked_edit::{id_mapping, regroup};
use super::links::{clip_end, link_clips, representable};
use super::operations::{ClipLocation, ensure_track_editable, insert_clip, split_clip};
use super::ripple::{Shift, ensure_no_overlaps, ripple_tracks, shift_later};
use super::{
    Clip, ClipId, CommandError, Event, LinkId, LinkedClipId, MediaAssetId, Project, RationalTime,
    SequenceId, TrackId,
};
use std::collections::{BTreeMap, BTreeSet};

/// One source range placed on one target track by an insert or overwrite.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct EditPlacement {
    /// Target track; must be unlocked.
    pub track_id: TrackId,
    /// Caller-chosen ID for the new clip.
    pub clip_id: ClipId,
    /// Source media.
    pub media_id: MediaAssetId,
    /// Start in source time.
    pub source_start: RationalTime,
    /// Positive source duration, equal across one edit's placements.
    pub source_duration: RationalTime,
}

/// The new link ID for the right-hand side of a link group an insert splits.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct SplitLinkId {
    /// Existing group that keeps the material before the edit point.
    pub link_id: LinkId,
    /// Caller-chosen ID for the group formed after the edit point.
    pub new_link_id: LinkId,
}

/// An insert or overwrite request after its common fields are unpacked.
pub(super) struct EditRequest<'a> {
    pub(super) sequence_id: SequenceId,
    pub(super) time: RationalTime,
    pub(super) placements: &'a [EditPlacement],
    /// New right-side IDs for clips the edit splits.
    pub(super) split_ids: &'a [LinkedClipId],
    /// Optional group formed by the placed clips.
    pub(super) link_id: Option<LinkId>,
}

/// Checks targets and returns the shared placement duration.
fn validate_placements(
    project: &Project,
    request: &EditRequest<'_>,
) -> Result<RationalTime, CommandError> {
    let first = request.placements.first().ok_or(CommandError::EmptyField {
        field: "placements",
    })?;
    if request.time.is_negative() {
        return Err(CommandError::InvalidTime {
            field: "time",
            constraint: "non-negative",
        });
    }
    let duration = first.source_duration;
    if !duration.is_positive()
        || request
            .placements
            .iter()
            .any(|placement| placement.source_duration != duration)
    {
        return Err(CommandError::InvalidTime {
            field: "source_duration",
            constraint: "positive and equal across placements",
        });
    }
    let sequence = project
        .sequences
        .get(&request.sequence_id)
        .ok_or(CommandError::SequenceNotFound)?;
    let mut targets = BTreeSet::new();
    for placement in request.placements {
        if !targets.insert(placement.track_id) {
            return Err(CommandError::DuplicateId);
        }
        let track = sequence
            .tracks
            .iter()
            .find(|track| track.id == placement.track_id)
            .ok_or(CommandError::TrackNotFound)?;
        ensure_track_editable(track)?;
    }
    Ok(duration)
}

fn placement_ids(request: &EditRequest<'_>) -> Vec<ClipId> {
    request
        .placements
        .iter()
        .map(|placement| placement.clip_id)
        .collect()
}

/// Places every clip at `time`, links them if asked, and validates the result.
fn place(project: &mut Project, request: &EditRequest<'_>) -> Result<(), CommandError> {
    for placement in request.placements {
        insert_clip(
            project,
            ClipLocation {
                sequence_id: request.sequence_id,
                track_id: placement.track_id,
                id: placement.clip_id,
                media_id: placement.media_id,
                timeline_start: request.time,
                source_start: placement.source_start,
                source_duration: placement.source_duration,
                speed: prism_project::NORMAL_SPEED,
            },
        )?;
    }
    if let Some(link_id) = request.link_id {
        link_clips(
            project,
            request.sequence_id,
            link_id,
            &placement_ids(request),
        )?;
    }
    ensure_no_overlaps(project, request.sequence_id)?;
    ensure_transitions_intact(project, request.sequence_id)
}

/// Every transition must still join two adjacent clips on one track.
pub(super) fn ensure_transitions_intact(
    project: &Project,
    sequence_id: SequenceId,
) -> Result<(), CommandError> {
    let sequence = project
        .sequences
        .get(&sequence_id)
        .ok_or(CommandError::SequenceNotFound)?;
    for transition in &sequence.transitions {
        let adjacent = sequence.tracks.iter().any(|track| {
            let outgoing = track
                .clips
                .iter()
                .find(|clip| clip.id == transition.outgoing_clip);
            let incoming = track
                .clips
                .iter()
                .find(|clip| clip.id == transition.incoming_clip);
            matches!((outgoing, incoming), (Some(out), Some(inc))
                if clip_end(out).is_ok_and(|end| end == inc.timeline_start))
        });
        if !adjacent {
            return Err(CommandError::InvalidTransition);
        }
    }
    Ok(())
}

/// Clips on the ripple tracks that strictly contain `time`, with their tracks.
fn straddling(project: &Project, gap: &Gap<'_>, time: RationalTime) -> Vec<(TrackId, Clip)> {
    let tracks = ripple_tracks(project, gap.sequence_id, gap.edited);
    sequence_clips(project, gap.sequence_id)
        .into_iter()
        .filter(|(track_id, clip)| {
            tracks.contains(track_id)
                && clip.timeline_start < time
                && clip_end(clip).is_ok_and(|end| end > time)
        })
        .collect()
}

/// Insert edit: splits every clip that straddles `time` on the destination
/// tracks and other unlocked, sync-locked tracks (right halves take
/// `split_ids`), ripples later material on those tracks plus markers and
/// titles by the placement duration, then places the
/// new clips. A split link group keeps its ID for the material before `time`;
/// the material after it forms a group under the matching `split_link_ids`
/// entry, required exactly when that side has two or more clips.
pub(super) fn insert_edit(
    project: &mut Project,
    request: &EditRequest<'_>,
    split_link_ids: &[SplitLinkId],
) -> Result<Event, CommandError> {
    let duration = validate_placements(project, request)?;
    let edited: BTreeSet<TrackId> = request
        .placements
        .iter()
        .map(|placement| placement.track_id)
        .collect();
    open_gap(
        project,
        &Gap {
            sequence_id: request.sequence_id,
            edited: &edited,
            time: request.time,
            shift: duration,
            split_ids: request.split_ids,
            split_link_ids,
            reserved: &placement_ids(request),
        },
    )?;
    place(project, request)?;
    Ok(Event::ClipsInserted {
        count: request.placements.len(),
        shift: duration,
    })
}

/// Where and how far an insert opens the timeline.
pub(super) struct Gap<'a> {
    pub(super) sequence_id: SequenceId,
    pub(super) time: RationalTime,
    pub(super) shift: RationalTime,
    /// Tracks receiving the new material; they open even with sync-lock off.
    pub(super) edited: &'a BTreeSet<TrackId>,
    /// New right-side IDs for clips on the ripple tracks straddling `time`.
    pub(super) split_ids: &'a [LinkedClipId],
    /// New link IDs for split groups keeping two or more clips after `time`.
    pub(super) split_link_ids: &'a [SplitLinkId],
    /// Other IDs the edit creates, which split IDs must not reuse.
    pub(super) reserved: &'a [ClipId],
}

/// Splits clips straddling `gap.time` on the ripple tracks, regroups split link
/// groups by side, and ripples later material, markers and titles by
/// `gap.shift`.
pub(super) fn open_gap(project: &mut Project, gap: &Gap<'_>) -> Result<(), CommandError> {
    let time = gap.time;
    let split = straddling(project, gap, time);
    let expected = split.iter().map(|(_, clip)| clip.id).collect();
    let mapping = id_mapping(project, gap.split_ids, &expected, gap.reserved)?;
    let new_links: BTreeMap<LinkId, LinkId> = gap
        .split_link_ids
        .iter()
        .map(|entry| (entry.link_id, entry.new_link_id))
        .collect();
    let affected: BTreeSet<LinkId> = split
        .iter()
        .filter_map(|(_, clip)| project.link_of_clip(clip.id).map(|link| link.id))
        .collect();
    if new_links.len() != gap.split_link_ids.len()
        || new_links.keys().any(|link_id| !affected.contains(link_id))
    {
        return Err(CommandError::LinkedIdsMismatch);
    }
    for (track_id, clip) in &split {
        let right_id = *mapping
            .get(&clip.id)
            .ok_or(CommandError::LinkedIdsMismatch)?;
        split_clip(project, gap.sequence_id, *track_id, clip.id, right_id, time)?;
    }
    for link_id in affected {
        let link = project
            .clip_link(link_id)
            .cloned()
            .ok_or(CommandError::LinkNotFound)?;
        let (mut left, mut right) = (BTreeSet::new(), BTreeSet::new());
        for (_, member) in sequence_clips(project, gap.sequence_id)
            .into_iter()
            .filter(|(_, clip)| link.clips.contains(&clip.id))
        {
            if member.timeline_start < time {
                left.insert(member.id);
            } else {
                right.insert(member.id);
            }
            if let Some(right_id) = mapping.get(&member.id) {
                right.insert(*right_id);
            }
        }
        regroup(
            project,
            &link,
            left,
            right,
            new_links.get(&link_id).copied(),
        )?;
    }
    shift_later(
        project,
        gap.sequence_id,
        &Shift {
            edit_point: time,
            delta: gap.shift,
            edited: gap.edited,
        },
        &BTreeSet::new(),
    )?;
    Ok(())
}

/// Every clip in the sequence with its track.
fn sequence_clips(project: &Project, sequence_id: SequenceId) -> Vec<(TrackId, Clip)> {
    project
        .sequences
        .get(&sequence_id)
        .into_iter()
        .flat_map(|sequence| &sequence.tracks)
        .flat_map(|track| track.clips.iter().map(move |clip| (track.id, clip.clone())))
        .collect()
}

/// What clearing a range keeps of one clip under it.
struct Cut {
    track_id: TrackId,
    clip: Clip,
    /// Clip-local offset where overwritten material begins.
    head: Option<RationalTime>,
    /// Clip-local offset where kept material resumes.
    tail: Option<RationalTime>,
}

/// Clips on the `targets` tracks that overlap [`start`, `end`).
fn cuts(project: &Project, span: &Span<'_>) -> Result<Vec<Cut>, CommandError> {
    let mut found = Vec::new();
    for (track_id, clip) in sequence_clips(project, span.sequence_id) {
        let clip_finish = clip_end(&clip)?;
        if !span.targets.contains(&track_id)
            || clip.timeline_start >= span.end
            || clip_finish <= span.start
        {
            continue;
        }
        let offset = |time: RationalTime| {
            time.checked_sub(clip.timeline_start)
                .map_err(|_| representable("timeline_start"))
        };
        let head = (clip.timeline_start < span.start)
            .then(|| offset(span.start))
            .transpose()?;
        let tail = (clip_finish > span.end)
            .then(|| offset(span.end))
            .transpose()?;
        found.push(Cut {
            track_id,
            clip,
            head,
            tail,
        });
    }
    Ok(found)
}

/// A time range on a set of target tracks.
pub(super) struct Span<'a> {
    pub(super) sequence_id: SequenceId,
    pub(super) targets: &'a BTreeSet<TrackId>,
    pub(super) start: RationalTime,
    pub(super) end: RationalTime,
}

/// Removes material under the span on its target tracks. A clip spanning the
/// whole range keeps its ID before the range; its part after the range takes
/// its `split_ids` entry, which must be distinct from `reserved` and unused.
/// Covered keyframes are discarded and fully removed clips leave their links.
pub(super) fn clear_range(
    project: &mut Project,
    span: &Span<'_>,
    split_ids: &[LinkedClipId],
    reserved: &[ClipId],
) -> Result<(), CommandError> {
    let cuts = cuts(project, span)?;
    let expected = cuts
        .iter()
        .filter(|cut| cut.head.is_some() && cut.tail.is_some())
        .map(|cut| cut.clip.id)
        .collect();
    let mapping = id_mapping(project, split_ids, &expected, reserved)?;
    for cut in &cuts {
        apply_cut(
            project,
            span.sequence_id,
            cut,
            mapping.get(&cut.clip.id).copied(),
        )?;
    }
    Ok(())
}

/// Overwrite edit: on the target tracks only, removes material under
/// [`time`, `time + duration`) with [`clear_range`] and places the new clips
/// there. Nothing ripples.
pub(super) fn overwrite_edit(
    project: &mut Project,
    request: &EditRequest<'_>,
) -> Result<Event, CommandError> {
    let duration = validate_placements(project, request)?;
    let end = request
        .time
        .checked_add(duration)
        .map_err(|_| representable("time"))?;
    let targets = request.placements.iter().map(|p| p.track_id).collect();
    let span = Span {
        sequence_id: request.sequence_id,
        targets: &targets,
        start: request.time,
        end,
    };
    clear_range(project, &span, request.split_ids, &placement_ids(request))?;
    place(project, request)?;
    Ok(Event::ClipsOverwritten {
        count: request.placements.len(),
    })
}

/// Shortens, splits or removes one overwritten clip.
fn apply_cut(
    project: &mut Project,
    sequence_id: SequenceId,
    cut: &Cut,
    tail_id: Option<ClipId>,
) -> Result<(), CommandError> {
    let keyframes = project.clip_keyframes(cut.clip.id).to_vec();
    let tail_clip = cut
        .tail
        .map(|offset| -> Result<Clip, CommandError> {
            // `offset` is clip-local timeline time; the source moves by it
            // times the clip's speed.
            let source_offset = cut
                .clip
                .source_span(offset)
                .map_err(|_| representable("source_start"))?;
            Ok(Clip {
                id: tail_id.unwrap_or(cut.clip.id),
                timeline_start: cut
                    .clip
                    .timeline_start
                    .checked_add(offset)
                    .map_err(|_| representable("timeline_start"))?,
                source_start: cut
                    .clip
                    .source_start
                    .checked_add(source_offset)
                    .map_err(|_| representable("source_start"))?,
                source_duration: cut
                    .clip
                    .source_duration
                    .checked_sub(source_offset)
                    .map_err(|_| representable("source_duration"))?,
                ..cut.clip.clone()
            })
        })
        .transpose()?;
    let track = project
        .sequences
        .get_mut(&sequence_id)
        .ok_or(CommandError::SequenceNotFound)?
        .tracks
        .iter_mut()
        .find(|track| track.id == cut.track_id)
        .ok_or(CommandError::TrackNotFound)?;
    track.clips.retain(|clip| clip.id != cut.clip.id);
    if let Some(head) = cut.head {
        track.clips.push(Clip {
            source_duration: cut
                .clip
                .source_span(head)
                .map_err(|_| representable("source_duration"))?,
            ..cut.clip.clone()
        });
    }
    if let Some(tail) = &tail_clip {
        track.clips.push(tail.clone());
    }
    track.clips.sort_by_key(|clip| clip.timeline_start);
    let frame = project
        .sequence_frame_duration(sequence_id)
        .ok_or(CommandError::SequenceNotFound)?;
    let whole = cut
        .clip
        .timeline_duration()
        .map_err(|_| representable("keyframe_time"))?;
    let head_keys = cut
        .head
        .map(|head| super::keyframe_cut::piece(&keyframes, RationalTime::ZERO, head, frame))
        .transpose()?;
    let tail_keys = match cut.tail {
        Some(offset) => super::keyframe_cut::piece(&keyframes, offset, whole, frame)?,
        None => Vec::new(),
    };
    project.remove_clip_keyframes(cut.clip.id);
    match (head_keys, &tail_clip) {
        (Some(head_keys), tail) => {
            project.set_clip_keyframes(cut.clip.id, head_keys);
            if let Some(tail) = tail {
                project.set_clip_keyframes(tail.id, tail_keys);
            }
        }
        (None, Some(tail)) => project.set_clip_keyframes(tail.id, tail_keys),
        (None, None) => project.detach_clip_from_link(cut.clip.id),
    }
    project.partition_clip_fades(
        cut.clip.id,
        cut.head.map(|_| cut.clip.id),
        tail_clip.as_ref().map(|tail| tail.id),
    );
    if let Some(tail) = &tail_clip {
        project.copy_clip_hold(cut.clip.id, tail.id);
        project.copy_clip_angle(cut.clip.id, tail.id);
        project.copy_clip_effects(cut.clip.id, tail.id);
    }
    Ok(())
}
