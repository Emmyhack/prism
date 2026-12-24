//! Multicam commands (`docs/QUESTIONS.md`, "Multicam (#508)"): sources
//! of 2 to 9 lined-up angles, and clips that switch between them.

use crate::operations::{ensure_track_editable, find_track_mut};
use crate::{CommandError, Event};
use prism_core::{ClipId, MulticamId, SequenceId, TrackId};
use prism_project::{ClipAngle, MulticamSource, Project, TrackKind};
use prism_timeline::RationalTime;

fn invalid(reason: impl Into<String>) -> CommandError {
    CommandError::InvalidMulticam(reason.into())
}

pub(super) fn create_multicam_source(
    project: &mut Project,
    source: MulticamSource,
) -> Result<Event, CommandError> {
    if project.multicam_source(source.id).is_some() {
        return Err(invalid("A multicam source with this ID already exists"));
    }
    if !(2..=prism_project::MAX_ANGLES).contains(&source.angles.len()) {
        return Err(invalid("A multicam source needs 2 to 9 angles"));
    }
    for (index, angle) in source.angles.iter().enumerate() {
        let media = project
            .media
            .get(&angle.media_id)
            .ok_or(CommandError::MediaNotFound)?;
        if media.is_nested_sequence() || media.is_adjustment_layer() {
            return Err(invalid(format!(
                "Angle {} must be a media file, not a sequence or adjustment layer",
                index + 1
            )));
        }
        if source.angles[..index]
            .iter()
            .any(|earlier| earlier.media_id == angle.media_id)
        {
            return Err(invalid(format!(
                "Angle {} repeats an earlier angle's file",
                index + 1
            )));
        }
    }
    if !source.is_valid() {
        return Err(invalid(
            "A multicam source needs a name, delays of zero or more and a sound angle among its angles",
        ));
    }
    let id = source.id;
    project.set_multicam_source(source);
    Ok(Event::MulticamSourceChanged { id })
}

pub(super) fn remove_multicam_source(
    project: &mut Project,
    id: MulticamId,
) -> Result<Event, CommandError> {
    if project.multicam_source(id).is_none() {
        return Err(invalid("No multicam source has this ID"));
    }
    if project
        .clip_angles()
        .values()
        .any(|angle| angle.source == id)
    {
        return Err(invalid(
            "Clips on the timeline still use this multicam source",
        ));
    }
    project.remove_multicam_source(id);
    Ok(Event::MulticamSourceChanged { id })
}

pub(super) fn set_multicam_sound(
    project: &mut Project,
    id: MulticamId,
    sound_angle: Option<usize>,
) -> Result<Event, CommandError> {
    let mut source = project
        .multicam_source(id)
        .cloned()
        .ok_or_else(|| invalid("No multicam source has this ID"))?;
    if sound_angle.is_some_and(|angle| angle >= source.angles.len()) {
        return Err(invalid("The sound angle is not one of the source's angles"));
    }
    source.sound_angle = sound_angle;
    project.set_multicam_source(source);
    Ok(Event::MulticamSourceChanged { id })
}

/// Plays `angle` of `multicam_id` in a clip. A clip of one of the source's
/// files becomes a multicam clip; a multicam clip switches angle. The clip
/// keeps its place and length and shows the same moment from the other
/// angle; a held frame or time remap moves with it. When the source's
/// sound follows the picture, the sound linked to a picture clip switches
/// too.
pub(super) fn set_clip_angle(
    project: &mut Project,
    sequence_id: SequenceId,
    track_id: TrackId,
    clip_id: ClipId,
    multicam_id: MulticamId,
    angle: usize,
) -> Result<Event, CommandError> {
    let source = project
        .multicam_source(multicam_id)
        .cloned()
        .ok_or_else(|| invalid("No multicam source has this ID"))?;
    let kind = switch_one(project, sequence_id, track_id, clip_id, &source, angle)?;
    if kind == TrackKind::Video && source.sound_angle.is_none() {
        let linked: Vec<ClipId> = project
            .link_of_clip(clip_id)
            .map(|link| {
                link.clips
                    .iter()
                    .copied()
                    .filter(|id| *id != clip_id)
                    .collect()
            })
            .unwrap_or_default();
        for other in linked {
            let Some((track, kind)) = track_of(project, sequence_id, other) else {
                continue;
            };
            let follows = project.clip_angle(other).map_or_else(
                || plays_an_angle(project, sequence_id, other, &source),
                |current| current.source == multicam_id,
            );
            if kind == TrackKind::Audio && follows {
                switch_one(project, sequence_id, track, other, &source, angle)?;
            }
        }
    }
    Ok(Event::ClipAngleChanged { id: clip_id, angle })
}

fn track_of(
    project: &Project,
    sequence_id: SequenceId,
    clip_id: ClipId,
) -> Option<(TrackId, TrackKind)> {
    project
        .sequences
        .get(&sequence_id)?
        .tracks
        .iter()
        .find(|track| track.clips.iter().any(|clip| clip.id == clip_id))
        .map(|track| (track.id, track.kind))
}

fn plays_an_angle(
    project: &Project,
    sequence_id: SequenceId,
    clip_id: ClipId,
    source: &MulticamSource,
) -> bool {
    project
        .sequences
        .get(&sequence_id)
        .into_iter()
        .flat_map(|sequence| &sequence.tracks)
        .flat_map(|track| &track.clips)
        .find(|clip| clip.id == clip_id)
        .is_some_and(|clip| source.angle_of(clip.media_id).is_some())
}

fn switch_one(
    project: &mut Project,
    sequence_id: SequenceId,
    track_id: TrackId,
    clip_id: ClipId,
    source: &MulticamSource,
    angle: usize,
) -> Result<TrackKind, CommandError> {
    let Some(target) = source.angles.get(angle) else {
        return Err(invalid(format!(
            "{} has {} angles, not {}",
            source.name,
            source.angles.len(),
            angle + 1
        )));
    };
    let current = project.clip_angle(clip_id);
    if current.is_some_and(|current| current.source != source.id) {
        return Err(invalid("The clip belongs to another multicam source"));
    }
    let (hold, remap) = (
        project.clip_hold(clip_id),
        project.clip_time_remap(clip_id).map(<[_]>::to_vec),
    );
    let track = find_track_mut(project, sequence_id, track_id)?;
    ensure_track_editable(track)?;
    let kind = track.kind;
    let clip = track
        .clips
        .iter_mut()
        .find(|clip| clip.id == clip_id)
        .ok_or(CommandError::ClipNotFound)?;
    let from = current.map(|current| current.angle).map_or_else(
        || {
            source
                .angle_of(clip.media_id)
                .ok_or_else(|| invalid(format!("The clip does not play a file of {}", source.name)))
        },
        Ok,
    )?;
    let moved = |time: RationalTime| {
        source.matching_time(from, angle, time).ok_or_else(|| {
            invalid(format!(
                "Angle {} was not recording at this clip's start",
                angle + 1
            ))
        })
    };
    let start = moved(clip.source_start)?;
    let hold = hold.map(moved).transpose()?;
    let remap = remap
        .map(|points| {
            points
                .into_iter()
                .map(|mut point| {
                    point.source_time = moved(point.source_time)?;
                    Ok(point)
                })
                .collect::<Result<Vec<_>, CommandError>>()
        })
        .transpose()?;
    clip.media_id = target.media_id;
    clip.source_start = start;
    if hold.is_some() {
        project.set_clip_hold(clip_id, hold);
    }
    if remap.is_some() {
        project.set_clip_time_remap(clip_id, remap);
    }
    project.set_clip_angle(
        clip_id,
        Some(ClipAngle {
            source: source.id,
            angle,
        }),
    );
    Ok(kind)
}
