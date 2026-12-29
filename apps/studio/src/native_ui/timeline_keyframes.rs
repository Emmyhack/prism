//! Timeline keyframe diamonds for the property selected in Effect Controls.

use super::preview::timing_text;
use super::toolkit::{ModelRc, list};
use super::{NativeExportRuntime, PrismStudio, TimelineKeyframe, selection};
use prism_commands::Command;
use prism_project::{
    AnimatedProperty, BezierEase, Clip, KeyframeInterpolation, Project, PropertyKeyframe,
};
use prism_timeline::RationalTime;

pub(super) fn property_id(property: AnimatedProperty) -> String {
    match property {
        AnimatedProperty::PositionX => "positionX",
        AnimatedProperty::PositionY => "positionY",
        AnimatedProperty::ScaleX => "scaleX",
        AnimatedProperty::ScaleY => "scaleY",
        AnimatedProperty::Rotation => "rotation",
        AnimatedProperty::Opacity => "opacity",
        AnimatedProperty::AudioGain => "audioGain",
        AnimatedProperty::Effect { effect, setting } => {
            return format!("effect.{effect}.{setting}");
        }
    }
    .to_owned()
}

/// The property a [`property_id`] names.
pub(super) fn parse_property_id(id: &str) -> Option<AnimatedProperty> {
    Some(match id {
        "positionX" => AnimatedProperty::PositionX,
        "positionY" => AnimatedProperty::PositionY,
        "scaleX" => AnimatedProperty::ScaleX,
        "scaleY" => AnimatedProperty::ScaleY,
        "rotation" => AnimatedProperty::Rotation,
        "opacity" => AnimatedProperty::Opacity,
        "audioGain" => AnimatedProperty::AudioGain,
        other => return super::runtime_timeline::effect_property(other),
    })
}

#[allow(clippy::cast_possible_truncation)]
pub(super) fn clip_keyframes(project: &Project, clip: &Clip) -> ModelRc<TimelineKeyframe> {
    let seconds = clip
        .timeline_duration()
        .unwrap_or(clip.source_duration)
        .as_seconds_f64();
    list(
        project
            .clip_keyframes(clip.id)
            .iter()
            .map(|&keyframe| TimelineKeyframe {
                ratio: (keyframe.time.as_seconds_f64() / seconds) as f32,
                keyframe,
            })
            .collect(),
    )
}

pub(super) fn interpolation_id(interpolation: KeyframeInterpolation) -> &'static str {
    match interpolation {
        KeyframeInterpolation::Hold => "hold",
        KeyframeInterpolation::Linear => "linear",
        KeyframeInterpolation::EaseIn => "easeIn",
        KeyframeInterpolation::EaseOut => "easeOut",
        KeyframeInterpolation::EaseInOut => "easeInOut",
        KeyframeInterpolation::Bezier(_) => "bezier",
    }
}

/// Converts a drag ratio to a frame on the sequence grid, excluding the clip end.
#[allow(clippy::cast_precision_loss, clippy::cast_possible_truncation)]
pub(super) fn drag_time(
    duration: RationalTime,
    frame: RationalTime,
    ratio: f32,
) -> Result<RationalTime, String> {
    let span = duration.as_seconds_f64() / frame.as_seconds_f64();
    let frame_count = (span * f64::from(ratio.clamp(0.0, 1.0))).round() as i64;
    let candidate = frame
        .checked_mul_i64(frame_count)
        .map_err(|error| error.to_string())?;
    if candidate < duration {
        return Ok(candidate);
    }
    frame
        .checked_mul_i64(frame_count.saturating_sub(1))
        .map_err(|error| error.to_string())
}

impl NativeExportRuntime {
    pub(super) fn use_timeline_keyframe(
        &self,
        ui: &PrismStudio,
        index: i32,
        keyframe: PropertyKeyframe,
        movement: Option<f32>,
    ) -> Result<(), String> {
        let (sequence_id, reference, start, time) = {
            let project = self.project.borrow();
            let project = project.as_ref().ok_or("Open a project first")?;
            let sequence_id = super::effects_ui::first_sequence(project)?;
            let reference = selection::clip_at(project, index).ok_or("Clip unavailable")?;
            let clip = project.sequences[&sequence_id]
                .tracks
                .iter()
                .flat_map(|track| &track.clips)
                .find(|clip| clip.id == reference.clip_id)
                .ok_or("Clip unavailable")?;
            let keys = project.clip_keyframes(clip.id);
            if !keys.contains(&keyframe) {
                return Err("Keyframe unavailable".to_owned());
            }
            let time = match movement {
                Some(ratio) => drag_time(
                    clip.timeline_duration()
                        .map_err(|error| error.to_string())?,
                    self.frame_duration(),
                    ratio,
                )?,
                None => keyframe.time,
            };
            if time != keyframe.time
                && keys
                    .iter()
                    .any(|key| key.property == keyframe.property && key.time == time)
            {
                return Err("A keyframe already exists at that time".to_owned());
            }
            (sequence_id, reference, clip.timeline_start, time)
        };
        if time != keyframe.time {
            self.commit_commands(
                ui,
                vec![
                    Command::DeleteClipKeyframe {
                        sequence_id,
                        track_id: reference.track_id,
                        clip_id: reference.clip_id,
                        property: keyframe.property,
                        time: keyframe.time,
                    },
                    Command::SetClipKeyframe {
                        sequence_id,
                        track_id: reference.track_id,
                        clip_id: reference.clip_id,
                        property: keyframe.property,
                        time,
                        value: keyframe.value,
                        interpolation: keyframe.interpolation,
                    },
                ],
                "Move keyframe",
            )?;
        }
        ui.set_keyframe_property(property_id(keyframe.property).into());
        ui.set_keyframe_time(timing_text(time));
        ui.set_keyframe_value(keyframe.value.to_string().into());
        ui.set_keyframe_interpolation(interpolation_id(keyframe.interpolation).into());
        if let KeyframeInterpolation::Bezier(ease) = keyframe.interpolation {
            ui.set_keyframe_ease(ease);
        }
        self.seek_time(
            ui,
            start.checked_add(time).map_err(|error| error.to_string())?,
        );
        Ok(())
    }
}

impl NativeExportRuntime {
    /// Gives `keyframe` of the clip at `index` the custom ease `ease`, in one
    /// undoable step, and shows it as the chosen keyframe.
    pub(super) fn set_keyframe_ease(
        &self,
        ui: &PrismStudio,
        index: i32,
        keyframe: PropertyKeyframe,
        ease: BezierEase,
    ) -> Result<(), String> {
        let (sequence_id, reference) = {
            let project = self.project.borrow();
            let project = project.as_ref().ok_or("Open a project first")?;
            let sequence_id = super::effects_ui::first_sequence(project)?;
            let reference = selection::clip_at(project, index).ok_or("Clip unavailable")?;
            if !project
                .clip_keyframes(reference.clip_id)
                .contains(&keyframe)
            {
                return Err("Keyframe unavailable".to_owned());
            }
            (sequence_id, reference)
        };
        let interpolation = KeyframeInterpolation::Bezier(ease);
        self.commit_commands(
            ui,
            vec![Command::SetClipKeyframe {
                sequence_id,
                track_id: reference.track_id,
                clip_id: reference.clip_id,
                property: keyframe.property,
                time: keyframe.time,
                value: keyframe.value,
                interpolation,
            }],
            "Keyframe ease",
        )?;
        self.use_timeline_keyframe(
            ui,
            index,
            PropertyKeyframe {
                interpolation,
                ..keyframe
            },
            None,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn drag_snaps_to_frames_and_excludes_the_clip_end() -> Result<(), Box<dyn std::error::Error>> {
        let frame = RationalTime::new(1, 30)?;
        let duration = RationalTime::from_integer(1);
        assert_eq!(drag_time(duration, frame, 0.0)?, RationalTime::ZERO);
        assert_eq!(drag_time(duration, frame, 0.5)?, RationalTime::new(1, 2)?);
        assert_eq!(drag_time(duration, frame, 1.0)?, RationalTime::new(29, 30)?);
        assert_eq!(drag_time(frame, frame, 1.0)?, RationalTime::ZERO);
        Ok(())
    }
}
