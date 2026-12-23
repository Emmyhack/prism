//! The effects added to widen the library (`docs/QUESTIONS.md`, "Effect
//! library"): their ranges and flat settings, kept apart from the older
//! kinds so each function stays short.

use super::VideoEffectKind;

impl VideoEffectKind {
    /// Whether a library effect's settings are finite and in range; false
    /// for other kinds.
    pub(super) fn library_is_valid(&self) -> bool {
        let within =
            |value: f32, low: f32, high: f32| value.is_finite() && (low..=high).contains(&value);
        match *self {
            Self::FindEdges | Self::Emboss => true,
            Self::Invert { amount } => within(amount, 0.0, 1.0),
            Self::Posterize { levels } => within(levels, 2.0, 32.0),
            Self::Mosaic { size } => within(size, 2.0, 200.0),
            Self::DirectionalBlur { angle, length } => {
                within(angle, 0.0, 360.0) && within(length, 0.0, 100.0)
            }
            Self::Tint {
                black,
                white,
                amount,
            } => black
                .iter()
                .chain(&white)
                .chain([&amount])
                .all(|&value| within(value, 0.0, 1.0)),
            Self::Flip {
                horizontal,
                vertical,
            } => within(horizontal, 0.0, 1.0) && within(vertical, 0.0, 1.0),
            Self::Crop {
                left,
                top,
                right,
                bottom,
            } => [left, top, right, bottom]
                .into_iter()
                .all(|value| within(value, 0.0, 1.0)),
            Self::LensDistortion { curvature } => within(curvature, -1.0, 1.0),
            Self::Gamma { gamma } => within(gamma, 0.1, 10.0),
            Self::CornerPin { corners } => corners.iter().all(|&value| within(value, -1.0, 2.0)),
            Self::Vibrance { amount } => within(amount, -2.0, 2.0),
            Self::ChromaticAberration { amount } => within(amount, 0.0, 50.0),
            Self::RefineEdge {
                choke,
                soften,
                contrast,
            } => {
                within(choke, -20.0, 20.0)
                    && within(soften, 0.0, 30.0)
                    && within(contrast, 0.0, 1.0)
            }
            Self::LumaMask {
                low,
                high,
                softness,
                invert,
            } => {
                [low, high, softness, invert]
                    .into_iter()
                    .all(|value| within(value, 0.0, 1.0))
                    && low <= high
            }
            Self::ColourMask { key, invert } => key.is_valid() && within(invert, 0.0, 1.0),
            Self::ChromaKey { key, spill } => key.is_valid() && within(spill, 0.0, 1.0),
            Self::Stabilise { smoothing, crop } => {
                within(smoothing, 0.0, 1.0) && within(crop, 0.0, 1.0)
            }
            _ => false,
        }
    }

    /// A library effect's settings as a flat list; empty for other kinds.
    pub(super) fn library_values(&self) -> Vec<f32> {
        match *self {
            Self::Invert { amount: value }
            | Self::Posterize { levels: value }
            | Self::Mosaic { size: value }
            | Self::LensDistortion { curvature: value }
            | Self::Gamma { gamma: value }
            | Self::Vibrance { amount: value }
            | Self::ChromaticAberration { amount: value } => vec![value],
            Self::DirectionalBlur { angle, length } => vec![angle, length],
            Self::Tint {
                black,
                white,
                amount,
            } => black
                .iter()
                .chain(&white)
                .chain([&amount])
                .copied()
                .collect(),
            Self::Flip {
                horizontal,
                vertical,
            } => vec![horizontal, vertical],
            Self::Crop {
                left,
                top,
                right,
                bottom,
            } => vec![left, top, right, bottom],
            Self::CornerPin { corners } => corners.to_vec(),
            Self::RefineEdge {
                choke,
                soften,
                contrast,
            } => vec![choke, soften, contrast],
            Self::LumaMask {
                low,
                high,
                softness,
                invert,
            } => vec![low, high, softness, invert],
            Self::ColourMask { key, invert } => vec![
                key.hue,
                key.saturation,
                key.lightness,
                key.range,
                key.softness,
                invert,
            ],
            Self::ChromaKey { key, spill } => vec![
                key.hue,
                key.saturation,
                key.lightness,
                key.range,
                key.softness,
                spill,
            ],
            Self::Stabilise { smoothing, crop } => vec![smoothing, crop],
            _ => Vec::new(),
        }
    }

    /// A library effect with its settings from `values`, which has the
    /// right length; `None` for other kinds.
    pub(super) fn library_with_values(&self, values: &[f32]) -> Option<Self> {
        Some(match *self {
            Self::FindEdges | Self::Emboss => *self,
            Self::Invert { .. } => Self::Invert { amount: values[0] },
            Self::Posterize { .. } => Self::Posterize { levels: values[0] },
            Self::Mosaic { .. } => Self::Mosaic { size: values[0] },
            Self::LensDistortion { .. } => Self::LensDistortion {
                curvature: values[0],
            },
            Self::Gamma { .. } => Self::Gamma { gamma: values[0] },
            Self::Vibrance { .. } => Self::Vibrance { amount: values[0] },
            Self::ChromaticAberration { .. } => Self::ChromaticAberration { amount: values[0] },
            Self::DirectionalBlur { .. } => Self::DirectionalBlur {
                angle: values[0],
                length: values[1],
            },
            Self::Tint { .. } => Self::Tint {
                black: [values[0], values[1], values[2]],
                white: [values[3], values[4], values[5]],
                amount: values[6],
            },
            Self::Flip { .. } => Self::Flip {
                horizontal: values[0],
                vertical: values[1],
            },
            Self::Crop { .. } => Self::Crop {
                left: values[0],
                top: values[1],
                right: values[2],
                bottom: values[3],
            },
            Self::CornerPin { .. } => {
                let mut corners = [0.0; 8];
                corners.copy_from_slice(values);
                Self::CornerPin { corners }
            }
            Self::RefineEdge { .. } => Self::RefineEdge {
                choke: values[0],
                soften: values[1],
                contrast: values[2],
            },
            Self::LumaMask { .. } => Self::LumaMask {
                low: values[0],
                high: values[1],
                softness: values[2],
                invert: values[3],
            },
            Self::ColourMask { .. } => Self::ColourMask {
                key: super::SecondaryKey {
                    hue: values[0],
                    saturation: values[1],
                    lightness: values[2],
                    range: values[3],
                    softness: values[4],
                },
                invert: values[5],
            },
            Self::ChromaKey { .. } => Self::ChromaKey {
                key: super::SecondaryKey {
                    hue: values[0],
                    saturation: values[1],
                    lightness: values[2],
                    range: values[3],
                    softness: values[4],
                },
                spill: values[5],
            },
            Self::Stabilise { .. } => Self::Stabilise {
                smoothing: values[0],
                crop: values[1],
            },
            _ => return None,
        })
    }
}
