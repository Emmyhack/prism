//! Timeline rubber bands (`docs/QUESTIONS.md`, "Timeline rubber bands
//! (#698)"): the selected clip's Opacity or Volume drawn as a line across
//! it, dragged up or down, with keyframes added by Ctrl/⌘-click and moved in
//! time and value.

use super::timeline_keyframes::drag_time;
use super::{NativeExportRuntime, PrismStudio, selection};
use prism_commands::{ClipRef, Command};
use prism_core::SequenceId;
use prism_project::{AnimatedProperty, Clip, KeyframeInterpolation, Project, PropertyKeyframe};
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

/// A clip's rubber band for one property.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Band {
    pub(super) property: AnimatedProperty,
    /// The value with no keyframes.
    pub(super) level: f32,
    /// Each keyframe with its place across the clip, 0 to 1, in time order.
    pub(super) keys: Vec<(f32, PropertyKeyframe)>,
    /// The value at evenly spaced places from the clip's start to its end,
    /// following each keyframe's ease.
    pub(super) samples: Vec<f32>,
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

impl NativeExportRuntime {
    /// The band of `property` on the clip at `index`, sampled at `samples`
    /// places (at least two).
    pub(super) fn rubber_band(
        &self,
        index: i32,
        property: AnimatedProperty,
        samples: usize,
    ) -> Option<Band> {
        let project = self.project.borrow();
        let project = project.as_ref()?;
        let (_, _, clip) = located(project, index).ok()?;
        let duration = clip.timeline_duration().ok()?.as_seconds_f64();
        let level = match property {
            AnimatedProperty::Opacity => clip.transform.opacity,
            _ => 1.0,
        };
        #[allow(clippy::cast_possible_truncation)]
        let keys = project
            .clip_keyframes(clip.id)
            .iter()
            .filter(|key| key.property == property)
            .map(|key| {
                let ratio = if duration > 0.0 {
                    (key.time.as_seconds_f64() / duration) as f32
                } else {
                    0.0
                };
                (ratio, *key)
            })
            .collect();
        let length = clip.timeline_duration().ok()?;
        let last = i64::try_from(samples.max(2) - 1).ok()?;
        let samples = (0..=last)
            .map(|step| {
                // The last sample sits just inside the clip's end.
                let at = length.checked_mul_ratio(
                    RationalTime::from_integer(step),
                    RationalTime::from_integer(last),
                );
                let at = at.ok().map_or(RationalTime::ZERO, |at| {
                    if at >= length {
                        length
                            .checked_sub(self.frame_duration())
                            .unwrap_or(RationalTime::ZERO)
                            .max(RationalTime::ZERO)
                    } else {
                        at
                    }
                });
                project.evaluate_clip_property(clip, property, at)
            })
            .collect();
        Some(Band {
            property,
            level,
            keys,
            samples,
        })
    }

    /// Sets the whole clip's level, with no keyframes: opacity in its
    /// transform, volume as one keyframe at its start.
    pub(super) fn set_band_level(
        &self,
        ui: &PrismStudio,
        index: i32,
        property: AnimatedProperty,
        value: f32,
    ) -> Result<(), String> {
        let command = {
            let project = self.project.borrow();
            let project = project.as_ref().ok_or("Open a project first")?;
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
        };
        self.commit_commands(ui, vec![command], &label(property, value))?;
        ui.set_feedback(label(property, value).into());
        Ok(())
    }

    /// Gives each of `keys` its new value, in one undoable step.
    pub(super) fn set_band_keys(
        &self,
        ui: &PrismStudio,
        index: i32,
        keys: &[(PropertyKeyframe, f32)],
    ) -> Result<(), String> {
        let commands = {
            let project = self.project.borrow();
            let project = project.as_ref().ok_or("Open a project first")?;
            let (sequence_id, reference, clip) = located(project, index)?;
            let stored = project.clip_keyframes(clip.id);
            keys.iter()
                .map(|(key, value)| {
                    if stored.contains(key) {
                        Ok(keyframe_command(
                            sequence_id,
                            reference,
                            PropertyKeyframe {
                                value: *value,
                                ..*key
                            },
                        ))
                    } else {
                        Err("Keyframe unavailable".to_owned())
                    }
                })
                .collect::<Result<Vec<_>, String>>()?
        };
        let shown = keys
            .first()
            .map(|(key, value)| label(key.property, *value))
            .unwrap_or_default();
        self.commit_commands(ui, commands, "Change keyframe values")?;
        ui.set_feedback(shown.into());
        Ok(())
    }

    /// Moves `key` to `ratio` across the clip (to the frame) and gives it
    /// `value`, in one undoable step.
    pub(super) fn move_band_key(
        &self,
        ui: &PrismStudio,
        index: i32,
        key: PropertyKeyframe,
        ratio: f32,
        value: f32,
    ) -> Result<(), String> {
        let commands = {
            let project = self.project.borrow();
            let project = project.as_ref().ok_or("Open a project first")?;
            let (sequence_id, reference, clip) = located(project, index)?;
            let stored = project.clip_keyframes(clip.id);
            if !stored.contains(&key) {
                return Err("Keyframe unavailable".to_owned());
            }
            let duration = clip
                .timeline_duration()
                .map_err(|error| error.to_string())?;
            let time = drag_time(duration, self.frame_duration(), ratio)?;
            if time != key.time
                && stored
                    .iter()
                    .any(|other| other.property == key.property && other.time == time)
            {
                return Err("A keyframe already exists at that time".to_owned());
            }
            let moved = PropertyKeyframe { time, value, ..key };
            let mut commands = Vec::new();
            if time != key.time {
                commands.push(Command::DeleteClipKeyframe {
                    sequence_id,
                    track_id: reference.track_id,
                    clip_id: reference.clip_id,
                    property: key.property,
                    time: key.time,
                });
            }
            commands.push(keyframe_command(sequence_id, reference, moved));
            commands
        };
        self.commit_commands(ui, commands, "Move keyframe")?;
        ui.set_feedback(label(key.property, value).into());
        Ok(())
    }

    /// Adds a keyframe at `ratio` across the clip (to the frame), at the
    /// band's value there.
    pub(super) fn add_band_key(
        &self,
        ui: &PrismStudio,
        index: i32,
        property: AnimatedProperty,
        ratio: f32,
    ) -> Result<(), String> {
        let (command, value) = {
            let project = self.project.borrow();
            let project = project.as_ref().ok_or("Open a project first")?;
            let (sequence_id, reference, clip) = located(project, index)?;
            let duration = clip
                .timeline_duration()
                .map_err(|error| error.to_string())?;
            let time = drag_time(duration, self.frame_duration(), ratio)?;
            if project
                .clip_keyframes(clip.id)
                .iter()
                .any(|key| key.property == property && key.time == time)
            {
                return Err("A keyframe already exists there".to_owned());
            }
            let value = project.evaluate_clip_property(clip, property, time);
            let keyframe = PropertyKeyframe {
                property,
                time,
                value,
                interpolation: KeyframeInterpolation::Linear,
            };
            (keyframe_command(sequence_id, reference, keyframe), value)
        };
        self.commit_commands(ui, vec![command], "Add keyframe")?;
        ui.set_feedback(format!("Added a keyframe · {}", label(property, value)).into());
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
