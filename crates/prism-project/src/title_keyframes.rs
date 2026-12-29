//! Free keyframes on titles (`docs/QUESTIONS.md`, "Title keyframes
//! (#714)"): a title's position, scale and opacity animated by keyframes at
//! times from its start, on top of its moves in and out.

use prism_effects::{AutomationCurve, Keyframe, KeyframeInterpolation};
use prism_timeline::RationalTime;

/// Most keyframes one title keeps.
pub const MAX_TITLE_KEYFRAMES: usize = 256;

/// A title property keyframes can animate.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub enum TitleProperty {
    /// Shift right, in frame widths, -2 to 2; added to the title's offset.
    PositionX,
    /// Shift down, in frame heights, -2 to 2.
    PositionY,
    /// Size about the text's centre, 0 to 10 (1 is as set).
    Scale,
    /// Opacity of the whole title, 0 to 1.
    Opacity,
}

impl TitleProperty {
    /// Every property, in the order Properties lists them.
    pub const ALL: [Self; 4] = [Self::PositionX, Self::PositionY, Self::Scale, Self::Opacity];

    /// The value with no keyframes.
    #[must_use]
    pub const fn rest(self) -> f32 {
        match self {
            Self::PositionX | Self::PositionY => 0.0,
            Self::Scale | Self::Opacity => 1.0,
        }
    }

    /// The allowed values.
    #[must_use]
    pub const fn range(self) -> (f32, f32) {
        match self {
            Self::PositionX | Self::PositionY => (-2.0, 2.0),
            Self::Scale => (0.0, 10.0),
            Self::Opacity => (0.0, 1.0),
        }
    }

    /// Its stored name.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::PositionX => "position_x",
            Self::PositionY => "position_y",
            Self::Scale => "scale",
            Self::Opacity => "opacity",
        }
    }

    /// The property stored as `name`.
    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|property| property.name() == name)
    }
}

/// One keyframe of a title property.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TitleKeyframe {
    /// The animated property.
    pub property: TitleProperty,
    /// Time from the title's start.
    pub time: RationalTime,
    /// Its value there, in the property's range.
    pub value: f32,
    /// How the value moves toward the next keyframe; not a custom Bezier.
    pub interpolation: KeyframeInterpolation,
}

impl TitleKeyframe {
    /// Whether its time is not negative, its value in range and its ease
    /// one titles keep.
    #[must_use]
    pub fn is_valid(&self) -> bool {
        let (low, high) = self.property.range();
        self.time.is_non_negative()
            && self.value.is_finite()
            && (low..=high).contains(&self.value)
            && !matches!(self.interpolation, KeyframeInterpolation::Bezier(_))
    }
}

/// Whether `keyframes` are each valid, at most [`MAX_TITLE_KEYFRAMES`], and
/// at most one per property and time.
#[must_use]
pub fn keyframes_valid(keyframes: &[TitleKeyframe]) -> bool {
    keyframes.len() <= MAX_TITLE_KEYFRAMES
        && keyframes.iter().all(TitleKeyframe::is_valid)
        && keyframes.iter().enumerate().all(|(index, key)| {
            !keyframes[..index]
                .iter()
                .any(|other| other.property == key.property && other.time == key.time)
        })
}

/// `property`'s value at `local` (time from the title's start), or its rest
/// value without keyframes.
#[must_use]
pub fn value_at(keyframes: &[TitleKeyframe], property: TitleProperty, local: RationalTime) -> f32 {
    let points = keyframes
        .iter()
        .filter(|key| key.property == property)
        .map(|key| Keyframe {
            time: key.time,
            value: key.value,
            interpolation: key.interpolation,
        });
    AutomationCurve::from_keyframes(points)
        .ok()
        .and_then(|curve| curve.evaluate(local))
        .unwrap_or(property.rest())
}

/// `keyframes` with `key` set: replacing the one of its property and time,
/// else added, kept in property then time order.
#[must_use]
pub fn with_keyframe(keyframes: &[TitleKeyframe], key: TitleKeyframe) -> Vec<TitleKeyframe> {
    let mut keyframes: Vec<TitleKeyframe> = keyframes
        .iter()
        .copied()
        .filter(|other| !(other.property == key.property && other.time == key.time))
        .collect();
    keyframes.push(key);
    keyframes.sort_by_key(|key| (key.property, key.time));
    keyframes
}

#[cfg(test)]
mod tests {
    use super::{TitleKeyframe, TitleProperty, keyframes_valid, value_at, with_keyframe};
    use prism_effects::{BezierEase, KeyframeInterpolation};
    use prism_timeline::RationalTime;

    fn key(property: TitleProperty, seconds: i64, value: f32) -> TitleKeyframe {
        TitleKeyframe {
            property,
            time: RationalTime::from_integer(seconds),
            value,
            interpolation: KeyframeInterpolation::Linear,
        }
    }

    #[test]
    fn keyframes_evaluate_validate_and_replace_by_time() {
        let keys = [
            key(TitleProperty::Scale, 0, 1.0),
            key(TitleProperty::Scale, 2, 2.0),
        ];
        let half = RationalTime::from_integer(1);
        assert!((value_at(&keys, TitleProperty::Scale, half) - 1.5).abs() < 1e-6);
        assert!(
            (value_at(&keys, TitleProperty::Opacity, half) - 1.0).abs() < 1e-6,
            "rest"
        );
        assert!(keyframes_valid(&keys));
        let replaced = with_keyframe(&keys, key(TitleProperty::Scale, 2, 3.0));
        assert_eq!(replaced.len(), 2);
        assert!((replaced[1].value - 3.0).abs() < 1e-6);
        let mut twice = keys.to_vec();
        twice.push(key(TitleProperty::Scale, 2, 1.0));
        assert!(!keyframes_valid(&twice), "one per property and time");
        assert!(!keyframes_valid(&[key(TitleProperty::Opacity, 0, 1.5)]));
        assert!(!keyframes_valid(&[key(TitleProperty::Scale, -1, 1.0)]));
        let mut bezier = key(TitleProperty::Scale, 0, 1.0);
        bezier.interpolation =
            KeyframeInterpolation::Bezier(BezierEase::from_fractions([0.25, 0.1, 0.25, 1.0]));
        assert!(!keyframes_valid(&[bezier]));
    }
}
