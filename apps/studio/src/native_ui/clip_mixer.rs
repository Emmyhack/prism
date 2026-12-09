//! Clip gain controls for the audio clips underneath the sequence playhead.

use crate::native_ui::active_sequence::ActiveSequence as _;
use prism_commands::{ClipRef, Command};
use prism_core::{ClipId, SequenceId, TrackId};
use prism_project::{AnimatedProperty, KeyframeInterpolation, Project, Track, TrackKind};
use prism_timeline::RationalTime;
use std::path::Path;

pub(super) struct ClipMixerRow {
    pub(super) name: String,
    pub(super) clip: Option<ClipGainTarget>,
}

pub(super) struct ClipGainTarget {
    pub(super) id: ClipId,
    pub(super) name: String,
    pub(super) gain: f32,
    pub(super) locked: bool,
    pub(super) time: RationalTime,
    pub(super) keyed: bool,
    sequence: SequenceId,
    track: TrackId,
    interpolation: KeyframeInterpolation,
}

impl ClipGainTarget {
    pub(super) const fn delete_command(&self) -> Command {
        Command::DeleteClipKeyframe {
            sequence_id: self.sequence,
            track_id: self.track,
            clip_id: self.id,
            property: AnimatedProperty::AudioGain,
            time: self.time,
        }
    }

    pub(super) const fn command(&self, value: f32) -> Command {
        Command::SetClipKeyframe {
            sequence_id: self.sequence,
            track_id: self.track,
            clip_id: self.id,
            property: AnimatedProperty::AudioGain,
            time: self.time,
            value,
            interpolation: self.interpolation,
        }
    }
}

pub(super) fn rows(project: &Project, playhead: RationalTime) -> Vec<ClipMixerRow> {
    let Some(sequence) = project.active_sequence() else {
        return Vec::new();
    };
    super::track_layout::placements(&sequence.tracks)
        .into_iter()
        .zip(&sequence.tracks)
        .filter(|(_, track)| track.kind == TrackKind::Audio)
        .map(|(placement, track)| {
            let clip = track
                .clips
                .iter()
                .find_map(|clip| target(project, sequence.id, track, clip, playhead));
            ClipMixerRow {
                name: placement.name,
                clip,
            }
        })
        .collect()
}

pub(super) fn selected_target(
    project: &Project,
    selected: ClipRef,
    playhead: RationalTime,
) -> Option<ClipGainTarget> {
    let sequence = project.active_sequence()?;
    let track = sequence
        .tracks
        .iter()
        .find(|track| track.id == selected.track_id && track.kind == TrackKind::Audio)?;
    let clip = track
        .clips
        .iter()
        .find(|clip| clip.id == selected.clip_id)?;
    target(project, sequence.id, track, clip, playhead)
}

fn target(
    project: &Project,
    sequence: SequenceId,
    track: &Track,
    clip: &prism_project::Clip,
    playhead: RationalTime,
) -> Option<ClipGainTarget> {
    let time = playhead.checked_sub(clip.timeline_start).ok()?;
    if !time.is_non_negative() || time >= clip.timeline_duration().ok()? {
        return None;
    }
    let name = project
        .media
        .get(&clip.media_id)
        .and_then(|media| Path::new(&media.source_path).file_name())
        .map_or_else(
            || "Audio clip".to_owned(),
            |name| name.to_string_lossy().into_owned(),
        );
    let preceding = project
        .clip_keyframes(clip.id)
        .iter()
        .filter(|key| key.property == AnimatedProperty::AudioGain && key.time <= time)
        .max_by_key(|key| key.time);
    Some(ClipGainTarget {
        id: clip.id,
        name,
        gain: project.evaluate_clip_property(clip, AnimatedProperty::AudioGain, time),
        locked: track.locked,
        time,
        sequence,
        track: track.id,
        interpolation: preceding.map_or(KeyframeInterpolation::Linear, |key| key.interpolation),
        keyed: preceding.is_some_and(|key| key.time == time),
    })
}
