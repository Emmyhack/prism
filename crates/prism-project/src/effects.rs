//! Video clip effects (`docs/QUESTIONS.md`, "Video effects"): each video clip
//! may carry an ordered stack of effects, applied to the source picture
//! before the clip's motion transform. The stack lives beside the clip, like
//! keyframes and holds, so edits carry it by clip ID.

use super::{Project, ProjectError, ProjectValidationError, TrackKind};
use prism_core::ClipId;
use std::collections::{BTreeMap, BTreeSet};

/// Most effects one clip may carry.
pub const MAX_CLIP_EFFECTS: usize = 16;

/// One effect and its parameters. Parameters are static for the clip.
// A path mask's points make it the largest kind by far. Boxing them would
// lose `Copy`, which every edit of an effect stack relies on, for a saving
// of a few hundred bytes per effect on a clip.
#[allow(clippy::large_enum_variant)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum VideoEffectKind {
    /// Exposure, contrast, saturation and white balance.
    BasicColor {
        /// Exposure change in stops, -4 to 4.
        exposure: f32,
        /// Contrast change, -1 to 1; 0 is unchanged.
        contrast: f32,
        /// Saturation change, -1 (greyscale) to 1 (double); 0 is unchanged.
        saturation: f32,
        /// White balance, -1 (cooler) to 1 (warmer).
        temperature: f32,
        /// Green (-1) to magenta (1).
        tint: f32,
    },
    /// A Gaussian blur.
    GaussianBlur {
        /// Blur radius in sequence-frame pixels, 0 to 100.
        radius: f32,
    },
    /// An unsharp-mask sharpen.
    Sharpen {
        /// Sharpening strength, 0 to 3.
        amount: f32,
    },
    /// Removes all colour.
    BlackAndWhite,
    /// Darkens the corners.
    Vignette {
        /// Strength, 0 (none) to 1 (strongest).
        amount: f32,
    },
    /// Shadow, midtone and highlight colour balance, as three wheels.
    ColorWheels {
        /// Shadows, midtones and highlights in that order.
        wheels: [ColorWheel; 3],
    },
    /// Tone curves: a master curve and one per channel.
    Curves {
        /// Master, red, green and blue in that order.
        curves: [ToneCurve; 4],
    },
    /// Anti-flicker: a slight vertical-only blur that calms thin horizontal
    /// lines that shimmer.
    AntiFlicker {
        /// Strength, 0 (none) to 1 (a vertical blur of sigma 1 pixel).
        amount: f32,
    },
    /// Mask: the clip shows only inside a shape (or only outside it, when
    /// inverted), with a feathered edge; the tracks beneath show elsewhere.
    /// Positions and sizes are fractions of the clip's fitted picture, so
    /// the mask moves with the clip's transform.
    Mask {
        /// Centre, 0 (left) to 1 (right).
        center_x: f32,
        /// Centre, 0 (top) to 1 (bottom).
        center_y: f32,
        /// Width, 0 to 2 picture widths.
        width: f32,
        /// Height, 0 to 2 picture heights.
        height: f32,
        /// 0 is a rectangle, 1 an ellipse.
        roundness: f32,
        /// Soft edge, 0 (hard) to 1 (as wide as the shape's half size).
        feather: f32,
        /// 0 keeps the inside, 1 the outside; between mixes the two.
        invert: f32,
    },
    /// Path Mask: like Mask, but the shape is a closed path through bezier
    /// points (`super::path_mask`), in fractions of the fitted picture.
    PathMask {
        /// The points in order; only the first `count` are used, the rest
        /// are zero.
        points: super::MaskPoints,
        /// How many points the path has, 3 to 16.
        count: u8,
        /// Soft edge inside the path, 0 (hard) to 0.5 picture.
        feather: f32,
        /// Grows (positive) or shrinks (negative) the shape, -0.5 to 0.5
        /// picture.
        expansion: f32,
        /// 0 keeps the inside, 1 the outside; between mixes the two.
        invert: f32,
        /// How the points form shapes and how the shapes combine; one shape
        /// of every point unless the path holds several.
        shapes: super::MaskShapes,
    },
    /// Colour Match: each channel scaled and offset (`out = gain × in +
    /// offset`), set by matching a clip's colour statistics to a reference.
    ColourMatch {
        /// Red, green and blue gains, 0.25 to 4.
        gain: [f32; 3],
        /// Red, green and blue offsets, -1 to 1.
        offset: [f32; 3],
    },
    /// HSL Secondary: a correction applied only to colours near a key colour.
    HslSecondary {
        /// The key colour and how far from it a colour still counts.
        key: SecondaryKey,
        /// Hue shift in degrees, -180 to 180.
        hue: f32,
        /// Saturation change, -1 (grey) to 1 (twice as saturated).
        saturation: f32,
        /// Brightness change, -1 to 1.
        brightness: f32,
    },
    /// Hue, saturation and luminance changes for six colour ranges (reds,
    /// yellows, greens, cyans, blues and magentas, in that order).
    HueSaturation {
        /// One change per colour range.
        ranges: [HueRange; 6],
    },
    /// A vignette with full control: darkens towards the edges by `amount`,
    /// starting at `midpoint` of the way out, over a `feather`-wide edge, in a
    /// shape between the frame's (roundness 0) and a circle (1).
    ShapedVignette {
        /// How dark the edge gets, 0 (none) to 1 (black).
        amount: f32,
        /// Where darkening starts, 0 (centre) to 1 (edge).
        midpoint: f32,
        /// 0 follows the frame's shape; 1 is a circle.
        roundness: f32,
        /// How gradual the edge is, 0 (hard) to 1 (soft).
        feather: f32,
    },
    /// Tone: highlights and shadows move the 75% and 25% points of the
    /// tone curve; whites and blacks move the white and black points.
    Tone {
        /// Highlights, -1 (darker) to 1 (brighter).
        highlights: f32,
        /// Shadows, -1 (darker) to 1 (brighter).
        shadows: f32,
        /// White point, -1 (dimmer) to 1 (brighter, clipping sooner).
        whites: f32,
        /// Black point, -1 (crushed) to 1 (lifted).
        blacks: f32,
    },
    /// A 3D look-up table from a file the project lists (`Project::luts`).
    Lut {
        /// Which of the project's LUTs.
        lut: prism_core::LutId,
        /// How much of the LUT's look applies, 0 (none) to 1 (all).
        intensity: f32,
    },
    /// Inverts the colours, mixed with the original by `amount`.
    Invert {
        /// 0 (unchanged) to 1 (fully inverted).
        amount: f32,
    },
    /// Reduces each channel to a few levels.
    Posterize {
        /// Levels per channel, 2 to 32 (rounded).
        levels: f32,
    },
    /// Large square blocks of averaged colour.
    Mosaic {
        /// Block size in sequence-frame pixels, 2 to 200.
        size: f32,
    },
    /// A blur along one direction, like fast motion.
    DirectionalBlur {
        /// Direction in degrees, 0 to 360.
        angle: f32,
        /// Blur length in sequence-frame pixels, 0 to 100.
        length: f32,
    },
    /// Maps dark tones to one colour and light tones to another.
    Tint {
        /// The colour black becomes: red, green and blue, 0 to 1.
        black: [f32; 3],
        /// The colour white becomes: red, green and blue, 0 to 1.
        white: [f32; 3],
        /// How much of the tint applies, 0 to 1.
        amount: f32,
    },
    /// Mirrors the picture.
    Flip {
        /// 1 flips left to right; below 0.5 does not.
        horizontal: f32,
        /// 1 flips top to bottom; below 0.5 does not.
        vertical: f32,
    },
    /// Hides the picture's edges so the tracks beneath show there.
    Crop {
        /// Fraction hidden from the left, 0 to 1.
        left: f32,
        /// Fraction hidden from the top, 0 to 1.
        top: f32,
        /// Fraction hidden from the right, 0 to 1.
        right: f32,
        /// Fraction hidden from the bottom, 0 to 1.
        bottom: f32,
    },
    /// Draws the picture's edges as lines.
    FindEdges,
    /// Grey relief, as if pressed into metal.
    Emboss,
    /// Bends the picture like a wide (positive) or long (negative) lens.
    LensDistortion {
        /// Curvature, -1 to 1.
        curvature: f32,
    },
    /// Brightens (above 1) or darkens (below 1) the midtones.
    Gamma {
        /// Gamma, 0.1 to 10; 1 is unchanged.
        gamma: f32,
    },
    /// Moves the picture's four corners, for screens and signs.
    CornerPin {
        /// Top-left, top-right, bottom-left and bottom-right corners as x, y
        /// pairs in fractions of the picture, -1 to 2.
        corners: [f32; 8],
    },
    /// Raises the saturation of muted colours more than vivid ones.
    Vibrance {
        /// -2 to 2; 0 is unchanged.
        amount: f32,
    },
    /// Splits red and blue apart at the edges, like a cheap lens.
    ChromaticAberration {
        /// Separation in sequence-frame pixels, 0 to 50.
        amount: f32,
    },
    /// Refine Edge: tidies the transparent edge left by the masks and keys
    /// above it in the stack.
    RefineEdge {
        /// Shrinks (positive) or spreads (negative) the edge, in
        /// sequence-frame pixels, -20 to 20.
        choke: f32,
        /// Softens the edge, in sequence-frame pixels, 0 to 30.
        soften: f32,
        /// Hardens a soft edge, 0 (unchanged) to 1.
        contrast: f32,
    },
    /// Luma Mask: the clip shows only where its brightness is in a range.
    LumaMask {
        /// Darkest brightness kept, 0 to 1.
        low: f32,
        /// Brightest brightness kept, 0 to 1, at least `low`.
        high: f32,
        /// How gradually brightness outside the range fades, 0 to 1.
        softness: f32,
        /// 0 keeps the range, 1 everything else; between mixes the two.
        invert: f32,
    },
    /// Colour Mask: the clip shows only where its colour is near a key
    /// colour, chosen as HSL Secondary's is.
    ColourMask {
        /// The key colour and how far from it a colour still counts.
        key: SecondaryKey,
        /// 0 keeps the colour, 1 everything else; between mixes the two.
        invert: f32,
    },
    /// Chroma Key (`docs/QUESTIONS.md`, "Chroma key"): makes the key colour
    /// of a green or blue screen transparent, matching on colour rather
    /// than brightness, and takes the screen's colour out of what remains.
    ChromaKey {
        /// The screen colour; `range` is how close a colour must be to it,
        /// 0.01 to 1, and `softness` how gradual the edge is, 0 to 1.
        key: SecondaryKey,
        /// How much of the screen's colour spilt onto the subject is taken
        /// out, 0 to 1. Only for keys whose strongest channel is green or
        /// blue.
        spill: f32,
    },
    /// Stabilise (`docs/QUESTIONS.md`, "Stabilise"): steadies a shaky clip
    /// from an analysis of its source. It moves the picture rather than
    /// filtering it, on top of Motion, wherever it sits in the stack.
    Stabilise {
        /// How much of the camera's movement is smoothed away, 0 (none) to
        /// 1 (movement over about two seconds).
        smoothing: f32,
        /// 1 zooms in just enough that the edges never show, 0 leaves
        /// them; between counts as on from 0.5.
        crop: f32,
    },
}

/// Chroma Key's starting key: a typical green screen.
pub const GREEN_SCREEN: SecondaryKey = SecondaryKey {
    hue: 120.0,
    saturation: 0.6,
    lightness: 0.45,
    range: 0.1,
    softness: 0.05,
};

/// Corner Pin's corners when nothing is moved.
pub const UNPINNED_CORNERS: [f32; 8] = [0.0, 0.0, 1.0, 0.0, 0.0, 1.0, 1.0, 1.0];

/// One colour wheel: a push toward `hue` by `amount`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ColorWheel {
    /// The hue pushed toward, in degrees from red (0) through green (120)
    /// and blue (240); 0 to 360.
    pub hue: f32,
    /// How far, 0 (neutral) to 1.
    pub amount: f32,
    /// Neutral brightness offset from -1 to 1.
    pub lightness: f32,
}

impl ColorWheel {
    /// A neutral wheel.
    pub const NEUTRAL: Self = Self {
        hue: 0.0,
        amount: 0.0,
        lightness: 0.0,
    };

    /// The red, green and blue offsets, each -1 to 1, this wheel applies.
    #[must_use]
    pub fn offsets(self) -> [f32; 3] {
        let hue = self.hue.to_radians();
        [0.0_f32, 120.0, 240.0].map(|channel| {
            let offset = (self.amount * (hue - channel.to_radians()).cos() + self.lightness)
                .clamp(-1.0, 1.0);
            // Clean up rounding so a neutral channel is exactly 0.
            if offset.abs() < 1e-6 { 0.0 } else { offset }
        })
    }
}

/// A tone curve through five points at inputs 0, 25, 50, 75 and 100%.
pub type ToneCurve = [f32; 5];

/// The straight curve that changes nothing.
pub const IDENTITY_CURVE: ToneCurve = [0.0, 0.25, 0.5, 0.75, 1.0];

/// The inputs a curve's points sit at.
pub const CURVE_INPUTS: ToneCurve = IDENTITY_CURVE;

/// The wheels' names, in order.
pub const WHEEL_NAMES: [&str; 3] = ["Shadows", "Midtones", "Highlights"];

/// The curves' names, in order.
pub const CURVE_NAMES: [&str; 4] = ["Master", "Red", "Green", "Blue"];

/// The effects the browser offers, with their default parameters.
pub const VIDEO_EFFECTS: [VideoEffectKind; 34] = [
    VideoEffectKind::BasicColor {
        exposure: 0.0,
        contrast: 0.0,
        saturation: 0.0,
        temperature: 0.0,
        tint: 0.0,
    },
    VideoEffectKind::GaussianBlur { radius: 10.0 },
    VideoEffectKind::Sharpen { amount: 1.0 },
    VideoEffectKind::BlackAndWhite,
    VideoEffectKind::Vignette { amount: 0.5 },
    VideoEffectKind::ColorWheels {
        wheels: [ColorWheel::NEUTRAL; 3],
    },
    VideoEffectKind::Curves {
        curves: [IDENTITY_CURVE; 4],
    },
    VideoEffectKind::Tone {
        highlights: 0.0,
        shadows: 0.0,
        whites: 0.0,
        blacks: 0.0,
    },
    VideoEffectKind::ShapedVignette {
        amount: 0.5,
        midpoint: 0.5,
        roundness: 0.5,
        feather: 0.5,
    },
    VideoEffectKind::HueSaturation {
        ranges: [HueRange::NEUTRAL; 6],
    },
    VideoEffectKind::HslSecondary {
        key: SecondaryKey::DEFAULT,
        hue: 0.0,
        saturation: 0.0,
        brightness: 0.0,
    },
    VideoEffectKind::ColourMatch {
        gain: [1.0; 3],
        offset: [0.0; 3],
    },
    VideoEffectKind::AntiFlicker { amount: 0.5 },
    VideoEffectKind::Mask {
        center_x: 0.5,
        center_y: 0.5,
        width: 0.5,
        height: 0.5,
        roundness: 1.0,
        feather: 0.1,
        invert: 0.0,
    },
    VideoEffectKind::PathMask {
        points: super::DEFAULT_MASK_POINTS,
        count: 4,
        feather: 0.02,
        expansion: 0.0,
        invert: 0.0,
        shapes: super::MaskShapes::one(4),
    },
    VideoEffectKind::Invert { amount: 1.0 },
    VideoEffectKind::Posterize { levels: 6.0 },
    VideoEffectKind::Mosaic { size: 20.0 },
    VideoEffectKind::DirectionalBlur {
        angle: 0.0,
        length: 10.0,
    },
    VideoEffectKind::Tint {
        black: [0.0; 3],
        white: [1.0; 3],
        amount: 1.0,
    },
    VideoEffectKind::Flip {
        horizontal: 1.0,
        vertical: 0.0,
    },
    VideoEffectKind::Crop {
        left: 0.0,
        top: 0.0,
        right: 0.0,
        bottom: 0.0,
    },
    VideoEffectKind::FindEdges,
    VideoEffectKind::Emboss,
    VideoEffectKind::LensDistortion { curvature: 0.2 },
    VideoEffectKind::Gamma { gamma: 1.0 },
    VideoEffectKind::CornerPin {
        corners: UNPINNED_CORNERS,
    },
    VideoEffectKind::Vibrance { amount: 0.5 },
    VideoEffectKind::ChromaticAberration { amount: 5.0 },
    VideoEffectKind::RefineEdge {
        choke: 0.0,
        soften: 2.0,
        contrast: 0.0,
    },
    VideoEffectKind::LumaMask {
        low: 0.5,
        high: 1.0,
        softness: 0.1,
        invert: 0.0,
    },
    VideoEffectKind::ColourMask {
        key: SecondaryKey::DEFAULT,
        invert: 0.0,
    },
    VideoEffectKind::ChromaKey {
        key: GREEN_SCREEN,
        spill: 0.5,
    },
    VideoEffectKind::Stabilise {
        smoothing: 0.5,
        crop: 1.0,
    },
];

/// The colour HSL Secondary selects, as hue, saturation and lightness.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SecondaryKey {
    /// Key hue in degrees, 0 to 360.
    pub hue: f32,
    /// Key saturation, 0 to 1.
    pub saturation: f32,
    /// Key lightness, 0 to 1.
    pub lightness: f32,
    /// How far from the key a colour still counts, 0.01 to 1, as a distance
    /// in RGB (`colorkey`'s similarity): 1 spans black to white.
    pub range: f32,
    /// How gradual the selection's edge is, 0 (hard) to 1.
    pub softness: f32,
}

impl SecondaryKey {
    /// Whether every setting is finite and in range.
    #[must_use]
    pub fn is_valid(self) -> bool {
        let within =
            |value: f32, low: f32, high: f32| value.is_finite() && (low..=high).contains(&value);
        within(self.hue, 0.0, 360.0)
            && within(self.saturation, 0.0, 1.0)
            && within(self.lightness, 0.0, 1.0)
            && within(self.range, 0.01, 1.0)
            && within(self.softness, 0.0, 1.0)
    }

    /// A mid red with a moderate range.
    pub const DEFAULT: Self = Self {
        hue: 0.0,
        saturation: 0.6,
        lightness: 0.5,
        range: 0.2,
        softness: 0.1,
    };

    /// The key colour as 8-bit red, green and blue.
    #[must_use]
    pub fn rgb(self) -> [u8; 3] {
        // HSL to RGB.
        let chroma = (1.0 - (2.0 * self.lightness - 1.0).abs()) * self.saturation;
        let sector = (self.hue.rem_euclid(360.0)) / 60.0;
        let second = chroma * (1.0 - (sector.rem_euclid(2.0) - 1.0).abs());
        let (red, green, blue) = match sector {
            sector if sector < 1.0 => (chroma, second, 0.0),
            sector if sector < 2.0 => (second, chroma, 0.0),
            sector if sector < 3.0 => (0.0, chroma, second),
            sector if sector < 4.0 => (0.0, second, chroma),
            sector if sector < 5.0 => (second, 0.0, chroma),
            _ => (chroma, 0.0, second),
        };
        let lift = self.lightness - chroma / 2.0;
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        [red, green, blue].map(|channel| ((channel + lift).clamp(0.0, 1.0) * 255.0).round() as u8)
    }
}

/// The colour ranges of [`VideoEffectKind::HueSaturation`], in order.
pub const HUE_RANGES: [&str; 6] = ["Reds", "Yellows", "Greens", "Cyans", "Blues", "Magentas"];

/// One colour range's change in [`VideoEffectKind::HueSaturation`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HueRange {
    /// Hue shift in degrees, -180 to 180.
    pub hue: f32,
    /// Saturation change, -1 (grey) to 1.
    pub saturation: f32,
    /// Luminance change, -1 (darker) to 1 (brighter).
    pub luminance: f32,
}

impl HueRange {
    /// No change.
    pub const NEUTRAL: Self = Self {
        hue: 0.0,
        saturation: 0.0,
        luminance: 0.0,
    };
}

impl VideoEffectKind {
    /// The effect's display name.
    #[must_use]
    pub const fn name(&self) -> &'static str {
        match self {
            Self::BasicColor { .. } => "Basic Colour",
            Self::GaussianBlur { .. } => "Gaussian Blur",
            Self::Sharpen { .. } => "Sharpen",
            Self::BlackAndWhite => "Black & White",
            // The original lens-falloff vignette; "Vignette" has full control.
            Self::Vignette { .. } => "Lens Vignette",
            Self::ShapedVignette { .. } => "Vignette",
            Self::HueSaturation { .. } => "Hue/Saturation",
            Self::HslSecondary { .. } => "HSL Secondary",
            Self::ColourMatch { .. } => "Colour Match",
            Self::AntiFlicker { .. } => "Anti-flicker",
            Self::Mask { .. } => "Mask",
            Self::PathMask { .. } => "Path Mask",
            Self::ColorWheels { .. } => "Colour Wheels",
            Self::Curves { .. } => "Curves",
            Self::Tone { .. } => "Tone",
            Self::Lut { .. } => "LUT",
            Self::Invert { .. } => "Invert",
            Self::Posterize { .. } => "Posterize",
            Self::Mosaic { .. } => "Mosaic",
            Self::DirectionalBlur { .. } => "Directional Blur",
            Self::Tint { .. } => "Tint",
            Self::Flip { .. } => "Flip",
            Self::Crop { .. } => "Crop",
            Self::FindEdges => "Find Edges",
            Self::Emboss => "Emboss",
            Self::LensDistortion { .. } => "Lens Distortion",
            Self::Gamma { .. } => "Gamma Correction",
            Self::CornerPin { .. } => "Corner Pin",
            Self::Vibrance { .. } => "Vibrance",
            Self::ChromaticAberration { .. } => "Chromatic Aberration",
            Self::RefineEdge { .. } => "Refine Edge",
            Self::LumaMask { .. } => "Luma Mask",
            Self::ColourMask { .. } => "Colour Mask",
            Self::ChromaKey { .. } => "Chroma Key",
            Self::Stabilise { .. } => "Stabilise",
        }
    }

    /// The same effect with its default parameters.
    #[must_use]
    pub fn reset(&self) -> Self {
        VIDEO_EFFECTS
            .iter()
            .copied()
            .find(|effect| effect.name() == self.name())
            .unwrap_or(*self)
    }

    /// Whether every parameter is finite and in range.
    #[must_use]
    pub fn is_valid(&self) -> bool {
        let within =
            |value: f32, low: f32, high: f32| value.is_finite() && (low..=high).contains(&value);
        match *self {
            Self::BasicColor {
                exposure,
                contrast,
                saturation,
                temperature,
                tint,
            } => {
                within(exposure, -4.0, 4.0)
                    && within(contrast, -1.0, 1.0)
                    && within(saturation, -1.0, 1.0)
                    && within(temperature, -1.0, 1.0)
                    && within(tint, -1.0, 1.0)
            }
            Self::GaussianBlur { radius } => within(radius, 0.0, 100.0),
            Self::Sharpen { amount } => within(amount, 0.0, 3.0),
            Self::BlackAndWhite => true,
            Self::Lut { intensity, .. } => within(intensity, 0.0, 1.0),
            Self::Vignette { amount } | Self::AntiFlicker { amount } => within(amount, 0.0, 1.0),
            Self::Tone {
                highlights,
                shadows,
                whites,
                blacks,
            } => [highlights, shadows, whites, blacks]
                .into_iter()
                .all(|value| within(value, -1.0, 1.0)),
            Self::ShapedVignette {
                amount,
                midpoint,
                roundness,
                feather,
            } => [amount, midpoint, roundness, feather]
                .into_iter()
                .all(|value| within(value, 0.0, 1.0)),
            Self::Mask {
                center_x,
                center_y,
                width,
                height,
                roundness,
                feather,
                invert,
            } => {
                [center_x, center_y, roundness, feather, invert]
                    .into_iter()
                    .all(|value| within(value, 0.0, 1.0))
                    && within(width, 0.0, 2.0)
                    && within(height, 0.0, 2.0)
            }
            Self::PathMask {
                points,
                count,
                feather,
                expansion,
                invert,
                shapes,
            } => Self::path_mask_is_valid(&points, count, shapes, (feather, expansion, invert)),
            Self::ColourMatch { gain, offset } => {
                gain.iter().all(|value| within(*value, 0.25, 4.0))
                    && offset.iter().all(|value| within(*value, -1.0, 1.0))
            }
            Self::HslSecondary {
                key,
                hue,
                saturation,
                brightness,
            } => {
                key.is_valid()
                    && within(hue, -180.0, 180.0)
                    && within(saturation, -1.0, 1.0)
                    && within(brightness, -1.0, 1.0)
            }
            Self::HueSaturation { ranges } => ranges.iter().all(|range| {
                within(range.hue, -180.0, 180.0)
                    && within(range.saturation, -1.0, 1.0)
                    && within(range.luminance, -1.0, 1.0)
            }),
            Self::ColorWheels { wheels } => wheels.iter().all(|wheel| {
                within(wheel.hue, 0.0, 360.0)
                    && within(wheel.amount, 0.0, 1.0)
                    && within(wheel.lightness, -1.0, 1.0)
            }),
            Self::Curves { curves } => curves
                .iter()
                .flatten()
                .all(|&point| within(point, 0.0, 1.0)),
            _ => self.library_is_valid(),
        }
    }

    /// Every parameter as a flat list, in a fixed order per kind (storage and
    /// the generic settings rows use it).
    #[must_use]
    pub fn values(&self) -> Vec<f32> {
        match *self {
            Self::BasicColor {
                exposure,
                contrast,
                saturation,
                temperature,
                tint,
            } => vec![exposure, contrast, saturation, temperature, tint],
            Self::GaussianBlur { radius } => vec![radius],
            Self::Sharpen { amount } | Self::Vignette { amount } | Self::AntiFlicker { amount } => {
                vec![amount]
            }
            Self::BlackAndWhite => Vec::new(),
            Self::Lut { intensity, .. } => vec![intensity],
            Self::Tone {
                highlights,
                shadows,
                whites,
                blacks,
            } => vec![highlights, shadows, whites, blacks],
            Self::ShapedVignette {
                amount,
                midpoint,
                roundness,
                feather,
            } => vec![amount, midpoint, roundness, feather],
            Self::ColourMatch { gain, offset } => gain.iter().chain(&offset).copied().collect(),
            Self::Mask {
                center_x,
                center_y,
                width,
                height,
                roundness,
                feather,
                invert,
            } => vec![
                center_x, center_y, width, height, roundness, feather, invert,
            ],
            // The settings, each point's six numbers, then each point's
            // feather.
            Self::PathMask {
                points,
                count,
                feather,
                expansion,
                invert,
                ..
            } => super::path_mask_values(
                &[feather, expansion, invert],
                &points[..usize::from(count).min(points.len())],
            ),
            Self::HslSecondary {
                key,
                hue,
                saturation,
                brightness,
            } => vec![
                key.hue,
                key.saturation,
                key.lightness,
                key.range,
                key.softness,
                hue,
                saturation,
                brightness,
            ],
            // All six hues, then all six saturations, then all six luminances.
            Self::HueSaturation { ranges } => ranges
                .iter()
                .map(|range| range.hue)
                .chain(ranges.iter().map(|range| range.saturation))
                .chain(ranges.iter().map(|range| range.luminance))
                .collect(),
            Self::ColorWheels { wheels } => wheels
                .iter()
                .flat_map(|wheel| [wheel.hue, wheel.amount])
                .chain(wheels.iter().map(|wheel| wheel.lightness))
                .collect(),
            Self::Curves { curves } => curves.iter().flatten().copied().collect(),
            _ => self.library_values(),
        }
    }

    /// The same kind with its parameters taken from `values` (as `values`
    /// lists them); `None` when the count is wrong. Ranges are not checked.
    #[must_use]
    pub fn with_values(&self, values: &[f32]) -> Option<Self> {
        if values.len() != self.values().len() {
            return None;
        }
        Some(match *self {
            Self::BasicColor { .. } => Self::BasicColor {
                exposure: values[0],
                contrast: values[1],
                saturation: values[2],
                temperature: values[3],
                tint: values[4],
            },
            Self::GaussianBlur { .. } => Self::GaussianBlur { radius: values[0] },
            Self::Sharpen { .. } => Self::Sharpen { amount: values[0] },
            Self::Vignette { .. } => Self::Vignette { amount: values[0] },
            Self::AntiFlicker { .. } => Self::AntiFlicker { amount: values[0] },
            Self::Mask { .. } => Self::Mask {
                center_x: values[0],
                center_y: values[1],
                width: values[2],
                height: values[3],
                roundness: values[4],
                feather: values[5],
                invert: values[6],
            },
            Self::PathMask { count, shapes, .. } => {
                let mut points = [super::MaskPoint::default(); super::MAX_MASK_POINTS];
                for (point, from) in points.iter_mut().zip(super::points_from_values(
                    &values[super::PATH_MASK_SETTINGS..],
                )?) {
                    *point = from;
                }
                Self::PathMask {
                    points,
                    count,
                    feather: values[0],
                    expansion: values[1],
                    invert: values[2],
                    shapes,
                }
            }
            Self::BlackAndWhite => *self,
            Self::Lut { lut, .. } => Self::Lut {
                lut,
                intensity: values[0],
            },
            Self::Tone { .. } => Self::Tone {
                highlights: values[0],
                shadows: values[1],
                whites: values[2],
                blacks: values[3],
            },
            Self::ShapedVignette { .. } => Self::ShapedVignette {
                amount: values[0],
                midpoint: values[1],
                roundness: values[2],
                feather: values[3],
            },
            Self::ColourMatch { .. } => Self::ColourMatch {
                gain: [values[0], values[1], values[2]],
                offset: [values[3], values[4], values[5]],
            },
            Self::HslSecondary { .. } => Self::HslSecondary {
                key: SecondaryKey {
                    hue: values[0],
                    saturation: values[1],
                    lightness: values[2],
                    range: values[3],
                    softness: values[4],
                },
                hue: values[5],
                saturation: values[6],
                brightness: values[7],
            },
            Self::HueSaturation { .. } => Self::HueSaturation {
                ranges: [0, 1, 2, 3, 4, 5].map(|range| HueRange {
                    hue: values[range],
                    saturation: values[6 + range],
                    luminance: values[12 + range],
                }),
            },
            Self::ColorWheels { .. } => Self::ColorWheels {
                wheels: [0, 1, 2].map(|wheel| ColorWheel {
                    hue: values[wheel * 2],
                    amount: values[wheel * 2 + 1],
                    lightness: values[6 + wheel],
                }),
            },
            Self::Curves { .. } => Self::Curves {
                curves: [0, 1, 2, 3]
                    .map(|curve| [0, 1, 2, 3, 4].map(|point| values[curve * 5 + point])),
            },
            _ => self.library_with_values(values)?,
        })
    }
}

/// One effect in a clip's stack.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct VideoEffect {
    /// Whether the effect is applied; a bypassed effect keeps its settings.
    pub enabled: bool,
    /// The effect and its parameters.
    pub kind: VideoEffectKind,
    /// For a Mask or Path Mask (`docs/QUESTIONS.md`, "Masks that limit an
    /// effect"): instead of cutting the clip, the mask limits the next
    /// effect below it that is not such a mask, which then applies only
    /// inside the mask. Masks in a row that limit the same effect combine.
    pub limits_next: bool,
}

impl VideoEffect {
    /// An enabled effect.
    #[must_use]
    pub const fn new(kind: VideoEffectKind) -> Self {
        Self {
            enabled: true,
            kind,
            limits_next: false,
        }
    }

    /// Whether the settings are in range and only a shape mask limits the
    /// next effect.
    #[must_use]
    pub fn is_valid(&self) -> bool {
        self.kind.is_valid() && (!self.limits_next || self.kind.can_limit_next())
    }
}

impl VideoEffectKind {
    /// Whether this effect can limit the next one: the shape masks (Mask
    /// and Path Mask).
    #[must_use]
    pub const fn can_limit_next(&self) -> bool {
        matches!(self, Self::Mask { .. } | Self::PathMask { .. })
    }
}

/// Whether `value` is allowed for setting `setting` of `kind`.
fn setting_allows(kind: &VideoEffectKind, setting: usize, value: f32) -> bool {
    let mut values = kind.values();
    match values.get_mut(setting) {
        Some(slot) => {
            *slot = value;
            kind.with_values(&values)
                .is_some_and(|kind| kind.is_valid())
        }
        None => false,
    }
}

impl Project {
    /// A clip's effects with every keyframed setting evaluated at clip-local
    /// `local_time`; unkeyframed settings keep their stored values.
    #[must_use]
    pub fn evaluate_clip_effects(
        &self,
        clip: &super::Clip,
        local_time: prism_timeline::RationalTime,
    ) -> Vec<VideoEffect> {
        let keyed: BTreeSet<(u8, u8)> = self
            .clip_keyframes(clip.id)
            .iter()
            .filter_map(|keyframe| match keyframe.property {
                super::AnimatedProperty::Effect { effect, setting } => Some((effect, setting)),
                _ => None,
            })
            .collect();
        let mut effects = self.clip_effects(clip.id).to_vec();
        for (index, effect) in effects.iter_mut().enumerate() {
            let Ok(position) = u8::try_from(index) else {
                break;
            };
            let mut values = effect.kind.values();
            let mut changed = false;
            for (setting, value) in values.iter_mut().enumerate() {
                let Ok(setting) = u8::try_from(setting) else {
                    break;
                };
                if keyed.contains(&(position, setting)) {
                    *value = self.evaluate_clip_property(
                        clip,
                        super::AnimatedProperty::Effect {
                            effect: position,
                            setting,
                        },
                        local_time,
                    );
                    changed = true;
                }
            }
            if changed
                && let Some(kind) = effect
                    .kind
                    .with_values(&values)
                    .filter(VideoEffectKind::is_valid)
            {
                effect.kind = kind;
            }
        }
        effects
    }

    /// Whether any of a clip's keyframes animate an effect setting.
    #[must_use]
    pub fn has_effect_keyframes(&self, clip_id: ClipId) -> bool {
        self.clip_keyframes(clip_id)
            .iter()
            .any(|keyframe| matches!(keyframe.property, super::AnimatedProperty::Effect { .. }))
    }

    /// Whether keyframe `property` = `value` fits the clip's effect stack: the
    /// effect and setting exist and the value is in range.
    #[must_use]
    pub fn effect_keyframe_fits(
        &self,
        clip_id: ClipId,
        effect: u8,
        setting: u8,
        value: f32,
    ) -> bool {
        self.clip_effects(clip_id)
            .get(usize::from(effect))
            .is_some_and(|effect| setting_allows(&effect.kind, usize::from(setting), value))
            || self
                .clip_audio_effects(clip_id)
                .get(usize::from(effect))
                .and_then(|effect| effect.kind.ranges().get(usize::from(setting)))
                .is_some_and(|(_, low, high)| (*low..=*high).contains(&value))
    }

    /// Drops effect keyframes that no longer match their clip's stack (the
    /// effect was removed, or another kind now sits at that position).
    fn retain_matching_effect_keyframes(&mut self) {
        let clips: Vec<ClipId> = self.clip_keyframes.keys().copied().collect();
        for clip_id in clips {
            let keep: Vec<super::PropertyKeyframe> = self
                .clip_keyframes(clip_id)
                .iter()
                .copied()
                .filter(|keyframe| match keyframe.property {
                    super::AnimatedProperty::Effect { effect, setting } => {
                        self.effect_keyframe_fits(clip_id, effect, setting, keyframe.value)
                    }
                    _ => true,
                })
                .collect();
            if keep.len() != self.clip_keyframes(clip_id).len() {
                self.set_clip_keyframes(clip_id, keep);
            }
        }
    }

    /// A clip's effects in the order they apply; empty when it has none.
    #[must_use]
    pub fn clip_effects(&self, clip_id: ClipId) -> &[VideoEffect] {
        self.clip_effects.get(&clip_id).map_or(&[], Vec::as_slice)
    }

    /// Every clip's effects, for persistence and inspection.
    #[must_use]
    pub const fn all_clip_effects(&self) -> &BTreeMap<ClipId, Vec<VideoEffect>> {
        &self.clip_effects
    }

    /// Replaces a clip's effects; an empty list removes them. Commands
    /// validate before commit.
    pub fn set_clip_effects(&mut self, clip_id: ClipId, effects: Vec<VideoEffect>) {
        if effects.is_empty() {
            self.clip_effects.remove(&clip_id);
        } else {
            self.clip_effects.insert(clip_id, effects);
        }
    }

    /// Gives `to` the same video and audio effects, blend mode, audio type,
    /// frame sampling, pitch setting and enabled state as `from` (a split's
    /// other half, a copy).
    pub fn copy_clip_effects(&mut self, from: ClipId, to: ClipId) {
        let effects = self.clip_effects(from).to_vec();
        self.set_clip_effects(to, effects);
        let mut audio = self.clip_audio_effects(from).to_vec();
        self.copy_audio_plugins(to.as_uuid(), &mut audio);
        self.set_clip_audio_effects(to, audio);
        let mode = self.clip_blend_mode(from);
        self.set_clip_blend_mode(to, mode);
        let kind = self.clip_audio_type(from);
        self.set_clip_audio_type(to, kind);
        // Frame sampling and pitch were left behind on a split (#682).
        let sampling = self.clip_frame_sampling(from);
        self.set_clip_frame_sampling(to, sampling);
        let maintain = self.clip_maintains_pitch(from);
        self.set_clip_maintain_pitch(to, maintain);
        let enabled = self.clip_enabled(from);
        self.set_clip_enabled(to, enabled);
    }

    /// Drops effects of clips no longer on any timeline. The command engine
    /// calls this before validating each transaction.
    pub fn retain_live_clip_effects(&mut self) {
        let live: BTreeSet<ClipId> = self
            .sequences
            .values()
            .flat_map(|sequence| &sequence.tracks)
            .flat_map(|track| &track.clips)
            .map(|clip| clip.id)
            .collect();
        self.clip_effects
            .retain(|clip_id, _| live.contains(clip_id));
        self.retain_live_clip_audio_effects(&live);
        self.retain_live_clip_blend_modes(&live);
        self.retain_live_clip_frame_sampling(&live);
        self.retain_live_clip_pitch(&live);
        self.retain_live_clip_enable(&live);
        self.retain_live_clip_groups(&live);
        self.retain_live_track_names();
        self.retain_live_transition_settings();
        self.retain_live_clip_audio_types(&live);
        self.retain_matching_effect_keyframes();
        self.retain_used_luts();
        self.retain_used_audio_plugins();
    }

    pub(super) fn validate_clip_effects(&self) -> Result<(), ProjectError> {
        let video: BTreeSet<ClipId> = self
            .sequences
            .values()
            .flat_map(|sequence| &sequence.tracks)
            .filter(|track| track.kind == TrackKind::Video)
            .flat_map(|track| &track.clips)
            .map(|clip| clip.id)
            .collect();
        for (clip_id, effects) in &self.clip_effects {
            let reason = if !video.contains(clip_id) {
                Some("effects reference a missing or non-video clip")
            } else if effects.is_empty() || effects.len() > MAX_CLIP_EFFECTS {
                Some("a clip has no effects or too many")
            } else if effects.iter().any(|effect| !effect.is_valid()) {
                Some("an effect parameter is out of range")
            } else {
                None
            };
            if let Some(reason) = reason {
                return Err(ProjectValidationError::InvalidClipEffects { reason }.into());
            }
        }
        Ok(())
    }
}
