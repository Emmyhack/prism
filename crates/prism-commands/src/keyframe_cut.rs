//! Cutting a clip's keyframes for one piece of the clip (a split's halves,
//! an overwritten clip's head and tail) without changing what the piece
//! shows. Each animated property gets a keyframe at the piece's start with
//! the value there, and one on its last frame when the animation carries on
//! past the piece, so a cut through a fade or a move continues from the same
//! value instead of jumping. Ease curves cut this way keep their end values
//! but not their exact shape.

use super::CommandError;
use prism_effects::{AutomationCurve, Keyframe};
use prism_project::{AnimatedProperty, KeyframeInterpolation, PropertyKeyframe};
use prism_timeline::RationalTime;
use std::collections::BTreeSet;

fn representable(field: &'static str) -> CommandError {
    CommandError::InvalidTime {
        field,
        constraint: "representable",
    }
}

/// The keyframes of the clip-local span `start..end`, shifted to start at 0.
/// `frame` is one sequence frame.
pub(super) fn piece(
    keyframes: &[PropertyKeyframe],
    start: RationalTime,
    end: RationalTime,
    frame: RationalTime,
) -> Result<Vec<PropertyKeyframe>, CommandError> {
    let properties: BTreeSet<AnimatedProperty> =
        keyframes.iter().map(|keyframe| keyframe.property).collect();
    let last_frame = end
        .checked_sub(frame)
        .map_err(|_| representable("keyframe_time"))?;
    let mut kept = Vec::new();
    for property in properties {
        let own: Vec<PropertyKeyframe> = keyframes
            .iter()
            .copied()
            .filter(|keyframe| keyframe.property == property)
            .collect();
        let Ok(curve) = AutomationCurve::from_keyframes(own.iter().map(|keyframe| Keyframe {
            time: keyframe.time,
            value: keyframe.value,
            interpolation: keyframe.interpolation,
        })) else {
            continue;
        };
        // The interpolation in force at `time`: the last keyframe at or before it.
        let in_force = |time: RationalTime| {
            own.iter()
                .rev()
                .find(|keyframe| keyframe.time <= time)
                .map_or(KeyframeInterpolation::Linear, |keyframe| {
                    keyframe.interpolation
                })
        };
        let shift = |time: RationalTime| {
            time.checked_sub(start)
                .map_err(|_| representable("keyframe_time"))
        };
        let inside: Vec<PropertyKeyframe> = own
            .iter()
            .copied()
            .filter(|keyframe| keyframe.time >= start && keyframe.time < end)
            .collect();
        if !inside.iter().any(|keyframe| keyframe.time == start)
            && let Some(value) = curve.evaluate(start)
        {
            kept.push(PropertyKeyframe {
                property,
                time: RationalTime::ZERO,
                value,
                interpolation: in_force(start),
            });
        }
        for keyframe in &inside {
            kept.push(PropertyKeyframe {
                time: shift(keyframe.time)?,
                ..*keyframe
            });
        }
        let continues = own.iter().any(|keyframe| keyframe.time >= end);
        let latest = inside.last().map_or(start, |keyframe| keyframe.time);
        // Not needed when the value is already held to the end.
        let held = curve.evaluate(latest);
        if continues
            && last_frame > latest
            && let Some(value) = curve.evaluate(last_frame)
            && held.is_none_or(|held| (held - value).abs() > f32::EPSILON)
        {
            kept.push(PropertyKeyframe {
                property,
                time: shift(last_frame)?,
                value,
                interpolation: KeyframeInterpolation::Hold,
            });
        }
    }
    kept.sort_by_key(|keyframe| (keyframe.property, keyframe.time));
    Ok(kept)
}

#[cfg(test)]
mod tests {
    use super::piece;
    use prism_project::{AnimatedProperty, KeyframeInterpolation, PropertyKeyframe};
    use prism_timeline::RationalTime;

    fn key(seconds: i64, value: f32) -> PropertyKeyframe {
        PropertyKeyframe {
            property: AnimatedProperty::Opacity,
            time: RationalTime::from_integer(seconds),
            value,
            interpolation: KeyframeInterpolation::Linear,
        }
    }

    #[test]
    fn a_cut_through_a_fade_keeps_the_value_on_both_sides() -> Result<(), Box<dyn std::error::Error>>
    {
        let fade = [key(0, 0.0), key(4, 1.0)];
        let frame = RationalTime::new(1, 2)?;
        let left = piece(
            &fade,
            RationalTime::ZERO,
            RationalTime::from_integer(2),
            frame,
        )?;
        // The left half keeps 0 and ends at 1.5 s = 0.375.
        assert_eq!(left.len(), 2, "{left:?}");
        assert_eq!(left[1].time, RationalTime::new(3, 2)?);
        assert!((left[1].value - 0.375).abs() < 1e-6);
        let right = piece(
            &fade,
            RationalTime::from_integer(2),
            RationalTime::from_integer(4),
            frame,
        )?;
        // The right half starts at 0.5 and reaches the fade's end after 2 s;
        // the keyframe at 4 s is the clip's end, outside both halves.
        assert!((right[0].value - 0.5).abs() < 1e-6, "{right:?}");
        assert_eq!(right[0].time, RationalTime::ZERO);
        // A piece wholly after the animation holds its last value.
        let after = piece(
            &[key(0, 0.25)],
            RationalTime::from_integer(2),
            RationalTime::from_integer(3),
            frame,
        )?;
        assert_eq!(after.len(), 1);
        assert!((after[0].value - 0.25).abs() < 1e-6);
        Ok(())
    }
}
