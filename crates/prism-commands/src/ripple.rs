//! Ripple trim under the Task 7 ripple rule: material at or after the edit
//! point shifts on the edited tracks and every other unlocked, sync-locked
//! track, with sequence markers and titles.

use super::links::{clip_end, find_clip, linked_peers, representable};
use super::operations::{ensure_track_editable, trim_clip};
use super::{Clip, ClipId, CommandError, Event, Project, RationalTime, SequenceId, TrackId};
use std::collections::BTreeSet;

/// Which edge of a clip an edge edit moves.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ClipEdge {
    /// The clip's first frame; moving it later trims the head in.
    Start,
    /// The clip's end; moving it later extends the tail.
    End,
}

/// New source start and duration after moving `edge` by `delta` on the
/// timeline; the source moves by `delta` times the clip's speed.
fn edge_trim(
    clip: &Clip,
    edge: ClipEdge,
    delta: RationalTime,
) -> Result<(RationalTime, RationalTime), CommandError> {
    let delta = clip
        .source_span(delta)
        .map_err(|_| representable("delta"))?;
    Ok(match edge {
        ClipEdge::Start => (
            clip.source_start
                .checked_add(delta)
                .map_err(|_| representable("source_start"))?,
            clip.source_duration
                .checked_sub(delta)
                .map_err(|_| representable("source_duration"))?,
        ),
        ClipEdge::End => (
            clip.source_start,
            clip.source_duration
                .checked_add(delta)
                .map_err(|_| representable("source_duration"))?,
        ),
    })
}

fn shifted(time: RationalTime, shift: RationalTime) -> Result<RationalTime, CommandError> {
    let time = time
        .checked_add(shift)
        .map_err(|_| representable("timeline_start"))?;
    if time.is_negative() {
        return Err(CommandError::InvalidTime {
            field: "delta",
            constraint: "must keep shifted material at or after sequence start",
        });
    }
    Ok(time)
}

/// Moves one clip edge by `delta` and ripples later material by the change
/// in the clip's duration. Linked partners that share the edited edge are
/// trimmed with it. Locked tracks are never shifted; any resulting overlap
/// rejects the whole command.
pub(super) fn ripple_trim(
    project: &mut Project,
    sequence_id: SequenceId,
    track_id: TrackId,
    clip_id: ClipId,
    edge: ClipEdge,
    delta: RationalTime,
) -> Result<Event, CommandError> {
    ripple_trim_clips(project, sequence_id, &[(track_id, clip_id)], edge, delta)
}

/// Moves the same `edge` of several clips by `delta` together, as one
/// ripple: later material shifts once by the change in their (equal)
/// durations, from the earliest of their ends, on the edited tracks and the
/// other unlocked sync-locked tracks. Each clip's linked partners that share
/// the edge are trimmed with it. The first clip names the event.
pub(super) fn ripple_trim_clips(
    project: &mut Project,
    sequence_id: SequenceId,
    clips: &[(TrackId, ClipId)],
    edge: ClipEdge,
    delta: RationalTime,
) -> Result<Event, CommandError> {
    if delta.is_zero() {
        return Err(CommandError::InvalidTime {
            field: "delta",
            constraint: "non-zero",
        });
    }
    let Some(&(_, first_id)) = clips.first() else {
        return Err(CommandError::InvalidTime {
            field: "clips",
            constraint: "at least one clip",
        });
    };
    let mut trimmed: Vec<(TrackId, Clip)> = Vec::new();
    let mut shift: Option<RationalTime> = None;
    let mut edit_point: Option<RationalTime> = None;
    for &(track_id, clip_id) in clips {
        let clip = find_clip(project, sequence_id, track_id, clip_id)?;
        let end = clip_end(&clip)?;
        let (_, new_duration) = edge_trim(&clip, edge, delta)?;
        // Later material shifts by the change in the clip's timeline length.
        let trimmed_clip = Clip {
            source_duration: new_duration,
            ..clip.clone()
        };
        let change = trimmed_clip
            .timeline_duration()
            .and_then(|length| length.checked_sub(clip.timeline_duration()?))
            .map_err(|_| representable("source_duration"))?;
        if shift.is_some_and(|shift| shift != change) {
            return Err(CommandError::InvalidTime {
                field: "delta",
                constraint: "must change every trimmed clip's length equally",
            });
        }
        shift = Some(change);
        edit_point = Some(edit_point.map_or(end, |point| point.min(end)));
        let mut members = vec![(track_id, clip.clone())];
        for (peer_track, peer) in linked_peers(project, sequence_id, clip_id) {
            let shares_edge = match edge {
                ClipEdge::Start => peer.timeline_start == clip.timeline_start,
                ClipEdge::End => clip_end(&peer)? == end,
            };
            if shares_edge {
                members.push((peer_track, peer));
            }
        }
        for member in members {
            if !trimmed.iter().any(|(_, known)| known.id == member.1.id) {
                trimmed.push(member);
            }
        }
    }
    let (Some(shift), Some(edit_point)) = (shift, edit_point) else {
        return Err(CommandError::InvalidTime {
            field: "clips",
            constraint: "at least one clip",
        });
    };
    let trimmed_ids: BTreeSet<ClipId> = trimmed.iter().map(|(_, clip)| clip.id).collect();
    {
        let sequence = project
            .sequences
            .get(&sequence_id)
            .ok_or(CommandError::SequenceNotFound)?;
        for (member_track, _) in &trimmed {
            let track = sequence
                .tracks
                .iter()
                .find(|track| track.id == *member_track)
                .ok_or(CommandError::TrackNotFound)?;
            ensure_track_editable(track)?;
        }
    }
    let edited: BTreeSet<TrackId> = trimmed.iter().map(|(track, _)| *track).collect();
    shift_later(
        project,
        sequence_id,
        &Shift {
            edit_point,
            delta: shift,
            edited: &edited,
        },
        &trimmed_ids,
    )?;
    // Trim after shifting so an extension lands in the space just opened.
    for (member_track, member) in &trimmed {
        let (source_start, duration) = edge_trim(member, edge, delta)?;
        trim_clip(
            project,
            sequence_id,
            *member_track,
            member.id,
            member.timeline_start,
            source_start,
            duration,
        )?;
    }
    ensure_no_overlaps(project, sequence_id)?;
    Ok(Event::ClipRippleTrimmed {
        id: first_id,
        shift,
    })
}

/// The tracks a ripple edit shifts: unlocked tracks that are either among
/// the `edited` ones or sync-locked. Studio uses the same rule to plan the
/// IDs an insert needs.
#[must_use]
pub fn ripple_tracks(
    project: &Project,
    sequence_id: SequenceId,
    edited: &BTreeSet<TrackId>,
) -> BTreeSet<TrackId> {
    project
        .sequences
        .get(&sequence_id)
        .into_iter()
        .flat_map(|sequence| &sequence.tracks)
        .filter(|track| {
            !track.locked && (edited.contains(&track.id) || project.is_sync_locked(track.id))
        })
        .map(|track| track.id)
        .collect()
}

/// Where and how far a ripple edit shifts later material, and which tracks
/// it edits (they shift even with sync-lock off).
pub(super) struct Shift<'a> {
    pub(super) edit_point: RationalTime,
    pub(super) delta: RationalTime,
    pub(super) edited: &'a BTreeSet<TrackId>,
}

/// The ripple rule: shifts clips starting at or after `edit_point` on the
/// [`ripple_tracks`] (except `exclude`), plus markers and titles starting
/// there, by `shift`.
pub(super) fn shift_later(
    project: &mut Project,
    sequence_id: SequenceId,
    request: &Shift<'_>,
    exclude: &BTreeSet<ClipId>,
) -> Result<(), CommandError> {
    let Shift {
        edit_point,
        delta: shift,
        ..
    } = *request;
    let tracks = ripple_tracks(project, sequence_id, request.edited);
    let sequence = project
        .sequences
        .get_mut(&sequence_id)
        .ok_or(CommandError::SequenceNotFound)?;
    for track in sequence
        .tracks
        .iter_mut()
        .filter(|track| tracks.contains(&track.id))
    {
        for later in track
            .clips
            .iter_mut()
            .filter(|later| later.timeline_start >= edit_point && !exclude.contains(&later.id))
        {
            later.timeline_start = shifted(later.timeline_start, shift)?;
        }
        track.clips.sort_by_key(|clip| clip.timeline_start);
    }
    for marker in sequence
        .markers
        .iter_mut()
        .filter(|marker| marker.time >= edit_point)
    {
        marker.time = shifted(marker.time, shift)?;
    }
    sequence.markers.sort_by_key(|marker| marker.time);
    for title in sequence
        .titles
        .iter_mut()
        .filter(|title| title.start >= edit_point)
    {
        title.start = shifted(title.start, shift)?;
    }
    sequence.titles.sort_by_key(|title| title.start);
    // Captions follow the same rule as titles, on every caption track.
    let shift_captions = |mut captions: Vec<prism_project::Caption>| {
        for caption in captions
            .iter_mut()
            .filter(|caption| caption.start >= edit_point)
        {
            caption.start = shifted(caption.start, shift)?;
        }
        Ok::<_, CommandError>(captions)
    };
    let captions = shift_captions(project.captions(sequence_id).to_vec())?;
    project.set_captions(sequence_id, captions);
    project.change_other_caption_tracks(sequence_id, shift_captions)
}

pub(super) fn ensure_no_overlaps(
    project: &Project,
    sequence_id: SequenceId,
) -> Result<(), CommandError> {
    let sequence = project
        .sequences
        .get(&sequence_id)
        .ok_or(CommandError::SequenceNotFound)?;
    for track in &sequence.tracks {
        let mut starts: Vec<&Clip> = track.clips.iter().collect();
        starts.sort_by_key(|clip| clip.timeline_start);
        for pair in starts.windows(2) {
            if clip_end(pair[0])? > pair[1].timeline_start {
                return Err(CommandError::ClipOverlap);
            }
        }
    }
    Ok(())
}
