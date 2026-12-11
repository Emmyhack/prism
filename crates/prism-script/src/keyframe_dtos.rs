//! The protocol shape of keyframe interpolation, including custom bezier
//! eases (`docs/QUESTIONS.md`, "Keyframe graphs").

use prism_project::KeyframeInterpolation;
use serde::{Deserialize, Serialize};

/// Serialized outgoing keyframe interpolation: a name, or
/// `{"bezier": {"outX", "outY", "inX", "inY"}}` for a custom ease.
#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum KeyframeInterpolationDto {
    /// Preserve the outgoing value.
    Hold,
    /// Constant velocity.
    Linear,
    /// Quadratic acceleration.
    EaseIn,
    /// Quadratic deceleration.
    EaseOut,
    /// Cubic smoothstep acceleration/deceleration.
    EaseInOut,
    /// A custom ease leaving through `(outX, outY)` and arriving through
    /// `(inX, inY)`, as fractions of the segment's time and value change;
    /// each is clamped to 0 to 1 and kept to thousandths.
    Bezier {
        /// Outgoing handle time.
        out_x: f64,
        /// Outgoing handle value.
        out_y: f64,
        /// Incoming handle time.
        in_x: f64,
        /// Incoming handle value.
        in_y: f64,
    },
}

impl From<KeyframeInterpolationDto> for KeyframeInterpolation {
    fn from(value: KeyframeInterpolationDto) -> Self {
        match value {
            KeyframeInterpolationDto::Hold => Self::Hold,
            KeyframeInterpolationDto::Linear => Self::Linear,
            KeyframeInterpolationDto::EaseIn => Self::EaseIn,
            KeyframeInterpolationDto::EaseOut => Self::EaseOut,
            KeyframeInterpolationDto::EaseInOut => Self::EaseInOut,
            KeyframeInterpolationDto::Bezier {
                out_x,
                out_y,
                in_x,
                in_y,
            } => Self::Bezier(prism_project::BezierEase::from_fractions([
                out_x, out_y, in_x, in_y,
            ])),
        }
    }
}
