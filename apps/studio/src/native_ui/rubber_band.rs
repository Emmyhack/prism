//! Timeline rubber bands (`docs/QUESTIONS.md`, "Timeline rubber bands
//! (#698)" and "Track volume lane (#700)"): the selected clip's Opacity or
//! Volume, or an audio track's volume automation, drawn as a line, dragged
//! up or down, with keyframes added by Ctrl/⌘-click, moved in time and
//! value, and deleted by Alt/Option-click.

use super::timeline_keyframes::drag_time;
use super::{NativeExportRuntime, PrismStudio, selection};
use crate::native_ui::active_sequence::ActiveSequence as _;
use prism_commands::{ClipRef, Command};
use prism_core::SequenceId;
use prism_effects::{AutomationCurve, Keyframe};
use prism_project::{
    AnimatedProperty, Clip, KeyframeInterpolation, Project, PropertyKeyframe, TrackGainKeyframe,
    TrackKind,
};
use prism_timeline::RationalTime;

/// The quietest volume the band shows above silence, in dB.
pub(super) const FLOOR_DB: f32 = -40.0;
/// The loudest volume the band reaches, in dB.
pub(super) const CEILING_DB: f32 = 15.0;

/// Whether `property` is drawn as a rubber band.
pub(super) fn is_band(property: AnimatedProperty) -> bool {
    matches!(
        property,
        AnimatedProperty::Opacity | AnimatedProperty::AudioGain
    )
}

/// How high `value` sits in the clip, from 0 (bottom) to 1 (top): opacity
/// directly, volume by decibels from [`FLOOR_DB`] to [`CEILING_DB`].
pub(super) fn height(property: AnimatedProperty, value: f32) -> f32 {
    match property {
        AnimatedProperty::AudioGain if value <= 0.0 => 0.0,
        AnimatedProperty::AudioGain => {
            ((20.0 * value.log10() - FLOOR_DB) / (CEILING_DB - FLOOR_DB)).clamp(0.0, 1.0)
        }
        _ => value.clamp(0.0, 1.0),
    }
}

/// The value at `height` (0 to 1): opacity to whole percent, volume to a
/// tenth of a dB, silence at the bottom.
pub(super) fn value_at(property: AnimatedProperty, height: f32) -> f32 {
    let height = height.clamp(0.0, 1.0);
    match property {
        AnimatedProperty::AudioGain if height <= 0.0 => 0.0,
        AnimatedProperty::AudioGain => {
            let db = FLOOR_DB + height * (CEILING_DB - FLOOR_DB);
            10_f32.powf((db * 10.0).round() / 10.0 / 20.0)
        }
        _ => (height * 100.0).round() / 100.0,
    }
}

/// "Opacity 65%" or "Volume −6.0 dB".
pub(super) fn label(property: AnimatedProperty, value: f32) -> String {
    match property {
        AnimatedProperty::AudioGain if value <= 0.0 => "Volume −∞ dB".to_owned(),
        AnimatedProperty::AudioGain => {
            let db = 20.0 * value.log10();
            let text = format!("{:.1}", db.abs());
            let sign = if db < -0.05 {
                "−"
            } else if db > 0.05 {
                "+"
            } else {
                ""
            };
            format!("Volume {sign}{text} dB")
        }
        _ => format!("Opacity {:.0}%", value * 100.0),
    }
}

/// What a band belongs to.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) enum BandTarget {
    /// The timeline clip at this index, in timeline order; across the clip.
    Clip(i32),
    /// The track at this display row of the timeline; across the sequence.
    Track(usize),
}

/// One point of a band.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct BandKey {
    /// Its place across the band, 0 to 1.
    pub(super) ratio: f32,
    /// Its time: clip-local for a clip, sequence time for a track.
    pub(super) time: RationalTime,
    pub(super) value: f32,
}

/// A band: its property, level without keyframes, keyframes, and values
/// sampled across a stretch of it.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Band {
    pub(super) property: AnimatedProperty,
    /// The value with no keyframes.
    pub(super) level: f32,
    /// Its keyframes in time order.
    pub(super) keys: Vec<BandKey>,
    /// The value at evenly spaced places from `from` to `to` across the
    /// band, following each keyframe's ease.
    pub(super) samples: Vec<f32>,
    pub(super) from: f32,
    pub(super) to: f32,
}

/// The clip at `index` (timeline order) with its sequence.
fn located(project: &Project, index: i32) -> Result<(SequenceId, ClipRef, &Clip), String> {
    let sequence_id = super::effects_ui::first_sequence(project)?;
    let reference = selection::clip_at(project, index).ok_or("Select a clip first")?;
    let clip = project.sequences[&sequence_id]
        .tracks
        .iter()
        .flat_map(|track| &track.clips)
        .find(|clip| clip.id == reference.clip_id)
        .ok_or("That clip is no longer in the sequence")?;
    Ok((sequence_id, reference, clip))
}

/// The audio track at display `row` with its sequence and the sequence's
/// length.
fn located_track(
    project: &Project,
    row: usize,
) -> Result<(SequenceId, prism_core::TrackId, RationalTime), String> {
    let sequence = project.active_sequence().ok_or("Open a sequence first")?;
    let track = super::track_layout::placements(&sequence.tracks)
        .iter()
        .position(|placement| placement.row == row)
        .and_then(|index| sequence.tracks.get(index))
        .ok_or("That track is gone")?;
    if track.kind != TrackKind::Audio {
        return Err("Only audio tracks have a volume lane".to_owned());
    }
    let length = sequence.duration().map_err(|error| error.to_string())?;
    if !length.is_positive() {
        return Err("The sequence is empty".to_owned());
    }
    Ok((sequence.id, track.id, length))
}

/// The track gain at sequence time `at`: its automation, else its fader.
fn track_gain(project: &Project, track_id: prism_core::TrackId, at: RationalTime) -> f32 {
    let points = project
        .track_gain_keyframes(track_id)
        .iter()
        .map(|point| Keyframe {
            time: point.time,
            value: point.value,
            interpolation: point.interpolation,
        });
    AutomationCurve::from_keyframes(points)
        .ok()
        .and_then(|curve| curve.evaluate(at))
        .unwrap_or_else(|| project.track_audio(track_id).gain)
}

fn keyframe_command(
    sequence_id: SequenceId,
    reference: ClipRef,
    keyframe: PropertyKeyframe,
) -> Command {
    Command::SetClipKeyframe {
        sequence_id,
        track_id: reference.track_id,
        clip_id: reference.clip_id,
        property: keyframe.property,
        time: keyframe.time,
        value: keyframe.value,
        interpolation: keyframe.interpolation,
    }
}

/// Replaces a track's whole curve with `points` in one automation pass.
fn track_curve_command(
    project: &Project,
    sequence_id: SequenceId,
    track_id: prism_core::TrackId,
    mut points: Vec<TrackGainKeyframe>,
) -> Command {
    points.sort_by_key(|point| point.time);
    let end = project
        .track_gain_keyframes(track_id)
        .iter()
        .chain(&points)
        .map(|point| point.time)
        .max()
        .unwrap_or(RationalTime::ZERO);
    Command::WriteTrackGainAutomation {
        sequence_id,
        track_id,
        start: RationalTime::ZERO,
        end,
        points,
    }
}

/// `time` as a place across a band `length` long.
#[allow(clippy::cast_possible_truncation)]
fn ratio_of(time: RationalTime, length: RationalTime) -> f32 {
    let length = length.as_seconds_f64();
    if length > 0.0 {
        (time.as_seconds_f64() / length) as f32
    } else {
        0.0
    }
}

/// The time `ratio` across a band `length` long names, to the frame.
fn time_of(length: RationalTime, frame: RationalTime, ratio: f32) -> Result<RationalTime, String> {
    drag_time(length, frame, ratio)
}

impl NativeExportRuntime {
    /// The band of `property` on `target`, sampled at `samples` places
    /// (at least two) from `from` to `to` across it.
    pub(super) fn band(
        &self,
        target: BandTarget,
        property: AnimatedProperty,
        (from, to): (f32, f32),
        samples: usize,
    ) -> Option<Band> {
        let project = self.project.borrow();
        let project = project.as_ref()?;
        let (from, to) = (
            from.clamp(0.0, 1.0),
            to.clamp(0.0, 1.0).max(from.clamp(0.0, 1.0)),
        );
        let last = samples.max(2) - 1;
        // The time at a place across a band `length` long, to the frame and
        // inside it.
        let frame = self.frame_duration();
        let inside = |length: RationalTime, ratio: f32| {
            drag_time(length, frame, ratio).unwrap_or(RationalTime::ZERO)
        };
        #[allow(clippy::cast_precision_loss)]
        let places = (0..=last).map(|step| from + (to - from) * step as f32 / last as f32);
        match target {
            BandTarget::Clip(index) => {
                let (_, _, clip) = located(project, index).ok()?;
                let length = clip.timeline_duration().ok()?;
                let keys = project
                    .clip_keyframes(clip.id)
                    .iter()
                    .filter(|key| key.property == property)
                    .map(|key| BandKey {
                        ratio: ratio_of(key.time, length),
                        time: key.time,
                        value: key.value,
                    })
                    .collect();
                let samples = places
                    .map(|ratio| {
                        project.evaluate_clip_property(clip, property, inside(length, ratio))
                    })
                    .collect();
                Some(Band {
                    property,
                    level: match property {
                        AnimatedProperty::Opacity => clip.transform.opacity,
                        _ => 1.0,
                    },
                    keys,
                    samples,
                    from,
                    to,
                })
            }
            BandTarget::Track(row) => {
                let (_, track_id, length) = located_track(project, row).ok()?;
                let keys = project
                    .track_gain_keyframes(track_id)
                    .iter()
                    .map(|point| BandKey {
                        ratio: ratio_of(point.time, length),
                        time: point.time,
                        value: point.value,
                    })
                    .collect();
                let samples = places
                    .map(|ratio| track_gain(project, track_id, inside(length, ratio)))
                    .collect();
                Some(Band {
                    property: AnimatedProperty::AudioGain,
                    level: project.track_audio(track_id).gain,
                    keys,
                    samples,
                    from,
                    to,
                })
            }
        }
    }

    /// Sets the whole band's level, with no keyframes: a clip's opacity in
    /// its transform; volume as one point at the start, which holds.
    pub(super) fn set_band_level(
        &self,
        ui: &PrismStudio,
        target: BandTarget,
        property: AnimatedProperty,
        value: f32,
    ) -> Result<(), String> {
        let command = {
            let project = self.project.borrow();
            let project = project.as_ref().ok_or("Open a project first")?;
            match target {
                BandTarget::Track(row) => {
                    let (sequence_id, track_id, _) = located_track(project, row)?;
                    track_curve_command(
                        project,
                        sequence_id,
                        track_id,
                        vec![TrackGainKeyframe {
                            time: RationalTime::ZERO,
                            value,
                            interpolation: KeyframeInterpolation::Linear,
                        }],
                    )
                }
                BandTarget::Clip(index) => {
                    let (sequence_id, reference, clip) = located(project, index)?;
                    match property {
                        AnimatedProperty::Opacity => Command::SetClipTransform {
                            sequence_id,
                            track_id: reference.track_id,
                            clip_id: reference.clip_id,
                            transform: prism_project::ClipTransform {
                                opacity: value,
                                ..clip.transform
                            },
                        },
                        AnimatedProperty::AudioGain => keyframe_command(
                            sequence_id,
                            reference,
                            PropertyKeyframe {
                                property,
                                time: RationalTime::ZERO,
                                value,
                                interpolation: KeyframeInterpolation::Linear,
                            },
                        ),
                        _ => return Err("Only opacity and volume have a rubber band".to_owned()),
                    }
                }
            }
        };
        self.commit_commands(ui, vec![command], &label(property, value))?;
        ui.set_feedback(label(property, value).into());
        Ok(())
    }

    /// Rewrites `target`'s keyframes of `property` with `edit`, in one
    /// undoable step labelled `label`.
    fn edit_band(
        &self,
        ui: &PrismStudio,
        target: BandTarget,
        property: AnimatedProperty,
        label: &str,
        edit: impl FnOnce(RationalTime, &mut Vec<BandKey>) -> Result<(), String>,
    ) -> Result<(), String> {
        let commands = {
            let project = self.project.borrow();
            let project = project.as_ref().ok_or("Open a project first")?;
            let band = self
                .band(target, property, (0.0, 1.0), 2)
                .ok_or("Nothing to edit there")?;
            let mut keys = band.keys.clone();
            match target {
                BandTarget::Clip(index) => {
                    let (sequence_id, reference, clip) = located(project, index)?;
                    let length = clip
                        .timeline_duration()
                        .map_err(|error| error.to_string())?;
                    edit(length, &mut keys)?;
                    let stored: Vec<PropertyKeyframe> = project
                        .clip_keyframes(clip.id)
                        .iter()
                        .filter(|key| key.property == property)
                        .copied()
                        .collect();
                    let mut commands: Vec<Command> = stored
                        .iter()
                        .filter(|old| !keys.iter().any(|key| key.time == old.time))
                        .map(|old| Command::DeleteClipKeyframe {
                            sequence_id,
                            track_id: reference.track_id,
                            clip_id: reference.clip_id,
                            property,
                            time: old.time,
                        })
                        .collect();
                    for key in &keys {
                        let interpolation = stored
                            .iter()
                            .find(|old| old.time == key.time)
                            .map_or(KeyframeInterpolation::Linear, |old| old.interpolation);
                        let unchanged = stored.iter().any(|old| {
                            old.time == key.time && old.value.to_bits() == key.value.to_bits()
                        });
                        if !unchanged {
                            commands.push(keyframe_command(
                                sequence_id,
                                reference,
                                PropertyKeyframe {
                                    property,
                                    time: key.time,
                                    value: key.value,
                                    interpolation,
                                },
                            ));
                        }
                    }
                    commands
                }
                BandTarget::Track(row) => {
                    let (sequence_id, track_id, length) = located_track(project, row)?;
                    edit(length, &mut keys)?;
                    let stored = project.track_gain_keyframes(track_id);
                    let points = keys
                        .iter()
                        .map(|key| TrackGainKeyframe {
                            time: key.time,
                            value: key.value,
                            interpolation: stored
                                .iter()
                                .find(|old| old.time == key.time)
                                .map_or(KeyframeInterpolation::Linear, |old| old.interpolation),
                        })
                        .collect();
                    vec![track_curve_command(project, sequence_id, track_id, points)]
                }
            }
        };
        if commands.is_empty() {
            return Ok(());
        }
        self.commit_commands(ui, commands, label)
    }

    /// Gives the keyframes at `changes`' times their new values.
    pub(super) fn set_band_keys(
        &self,
        ui: &PrismStudio,
        target: BandTarget,
        property: AnimatedProperty,
        changes: &[(RationalTime, f32)],
    ) -> Result<(), String> {
        self.edit_band(ui, target, property, "Change keyframe values", |_, keys| {
            for (time, value) in changes {
                let key = keys
                    .iter_mut()
                    .find(|key| key.time == *time)
                    .ok_or("Keyframe unavailable")?;
                key.value = *value;
            }
            Ok(())
        })?;
        if let Some((_, value)) = changes.first() {
            ui.set_feedback(label(property, *value).into());
        }
        Ok(())
    }

    /// Moves the keyframe at `time` to `ratio` across the band (to the
    /// frame) with `value`.
    pub(super) fn move_band_key(
        &self,
        ui: &PrismStudio,
        target: BandTarget,
        property: AnimatedProperty,
        time: RationalTime,
        ratio: f32,
        value: f32,
    ) -> Result<(), String> {
        let frame = self.frame_duration();
        self.edit_band(ui, target, property, "Move keyframe", |length, keys| {
            let to = time_of(length, frame, ratio)?;
            if to != time && keys.iter().any(|key| key.time == to) {
                return Err("A keyframe already exists at that time".to_owned());
            }
            let key = keys
                .iter_mut()
                .find(|key| key.time == time)
                .ok_or("Keyframe unavailable")?;
            key.time = to;
            key.value = value;
            Ok(())
        })?;
        ui.set_feedback(label(property, value).into());
        Ok(())
    }

    /// Adds a keyframe at `ratio` across the band (to the frame), at the
    /// band's value there.
    pub(super) fn add_band_key(
        &self,
        ui: &PrismStudio,
        target: BandTarget,
        property: AnimatedProperty,
        ratio: f32,
    ) -> Result<(), String> {
        let frame = self.frame_duration();
        let value = std::cell::Cell::new(0.0);
        let at_time = |time: RationalTime| -> Option<f32> {
            let project = self.project.borrow();
            let project = project.as_ref()?;
            Some(match target {
                BandTarget::Clip(index) => {
                    let (_, _, clip) = located(project, index).ok()?;
                    project.evaluate_clip_property(clip, property, time)
                }
                BandTarget::Track(row) => {
                    let (_, track_id, _) = located_track(project, row).ok()?;
                    track_gain(project, track_id, time)
                }
            })
        };
        // Read the value before the edit borrows the project.
        let length = match target {
            BandTarget::Clip(index) => {
                let project = self.project.borrow();
                let project = project.as_ref().ok_or("Open a project first")?;
                located(project, index)?
                    .2
                    .timeline_duration()
                    .map_err(|error| error.to_string())?
            }
            BandTarget::Track(row) => {
                let project = self.project.borrow();
                let project = project.as_ref().ok_or("Open a project first")?;
                located_track(project, row)?.2
            }
        };
        let time = time_of(length, frame, ratio)?;
        value.set(at_time(time).ok_or("Nothing to edit there")?);
        self.edit_band(ui, target, property, "Add keyframe", |length, keys| {
            if keys.iter().any(|key| key.time == time) {
                return Err("A keyframe already exists there".to_owned());
            }
            keys.push(BandKey {
                ratio: ratio_of(time, length),
                time,
                value: value.get(),
            });
            keys.sort_by_key(|key| key.time);
            Ok(())
        })?;
        ui.set_feedback(format!("Added a keyframe · {}", label(property, value.get())).into());
        Ok(())
    }

    /// The clip at `index`'s keyframe of `property` at `time`.
    pub(super) fn clip_band_keyframe(
        &self,
        index: i32,
        property: AnimatedProperty,
        time: RationalTime,
    ) -> Result<PropertyKeyframe, String> {
        let project = self.project.borrow();
        let project = project.as_ref().ok_or("Open a project first")?;
        let (_, _, clip) = located(project, index)?;
        project
            .clip_keyframes(clip.id)
            .iter()
            .find(|stored| stored.property == property && stored.time == time)
            .copied()
            .ok_or_else(|| "Keyframe unavailable".to_owned())
    }

    /// Deletes the keyframe at `time` (Alt/Option-click).
    pub(super) fn delete_band_key(
        &self,
        ui: &PrismStudio,
        target: BandTarget,
        property: AnimatedProperty,
        time: RationalTime,
    ) -> Result<(), String> {
        self.edit_band(ui, target, property, "Delete keyframe", |_, keys| {
            let before = keys.len();
            keys.retain(|key| key.time != time);
            if keys.len() == before {
                return Err("Keyframe unavailable".to_owned());
            }
            Ok(())
        })?;
        ui.set_feedback("Deleted the keyframe".into());
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::{height, label, value_at};
    use prism_project::AnimatedProperty::{AudioGain, Opacity};

    #[test]
    fn heights_map_opacity_and_decibels() {
        assert!((height(Opacity, 0.65) - 0.65).abs() < 1e-6);
        assert!((value_at(Opacity, 0.654) - 0.65).abs() < 1e-6);
        // 0 dB sits 40/55 of the way up; the bottom is silence.
        assert!((height(AudioGain, 1.0) - 40.0 / 55.0).abs() < 1e-6);
        assert!(height(AudioGain, 0.0).abs() < f32::EPSILON);
        assert!(value_at(AudioGain, 0.0).abs() < f32::EPSILON);
        let half = value_at(AudioGain, 34.0 / 55.0);
        assert!((20.0 * half.log10() + 6.0).abs() < 1e-3, "−6 dB");
        assert_eq!(label(AudioGain, half), "Volume −6.0 dB");
        assert_eq!(label(AudioGain, 1.0), "Volume 0.0 dB");
        assert_eq!(label(AudioGain, 0.0), "Volume −∞ dB");
        assert_eq!(label(Opacity, 0.65), "Opacity 65%");
    }
}
