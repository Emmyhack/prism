//! Protocol shapes for video effects (`docs/QUESTIONS.md`, "Video effects").
//! An effect on the wire is `{"type": "gaussianBlur", "enabled": true,
//! "radius": 10}`; `enabled` defaults to true and Basic Colour settings to 0.

use super::{ClipId, Command, Deserialize, SequenceId, Serialize, TrackId, Uuid};
use prism_core::LutId;
use prism_project::{ColorWheel, IDENTITY_CURVE, ToneCurve, VideoEffect, VideoEffectKind};

/// An effect and its settings.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum VideoEffectKindDto {
    /// Vertical-only softening, 0 to 1.
    AntiFlicker {
        /// Strength.
        amount: f32,
    },
    /// A shape that keeps the clip inside it (or outside, inverted): centre
    /// 0 to 1 (default 0.5), width and height 0 to 2 (default 0.5), roundness
    /// 0 rectangle to 1 ellipse (default 1), feather 0 to 1 (default 0.1) and
    /// invert 0 to 1 (default 0).
    Mask(MaskDto),
    /// A closed path through 3 to 16 bezier points that keeps the clip
    /// inside it (or outside, inverted). Each point has `x` and `y` (picture
    /// fractions, -1 to 2) and optional handles `inX`, `inY`, `outX`, `outY`
    /// (offsets from the point, -2 to 2, default 0 for a corner). Feather 0
    /// to 0.5 (default 0.02), expansion -0.5 to 0.5 and invert 0 to 1 (both
    /// default 0). Optional `shapes` splits the points, in order, into up to
    /// 4 closed shapes of at least 3 points, each with a `mode` (`add`,
    /// `subtract` or `intersect`) for how it combines with those before it;
    /// the first must add. Without it every point is one shape.
    PathMask {
        /// The points in order.
        points: Vec<MaskPointDto>,
        /// Soft edge inside the path.
        #[serde(default = "path_feather")]
        feather: f32,
        /// Grows or shrinks the shape.
        #[serde(default)]
        expansion: f32,
        /// 0 keeps the inside, 1 the outside.
        #[serde(default)]
        invert: f32,
        /// The shapes the points form; one shape when left out.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        shapes: Option<Vec<MaskShapeDto>>,
    },
    /// Per-channel `out = gain × in + offset`: `gain` three values 0.25 to 4
    /// (default 1), `offset` three values -1 to 1 (default 0).
    ColourMatch {
        /// Red, green and blue gains.
        #[serde(default = "unit_gain")]
        gain: [f32; 3],
        /// Red, green and blue offsets.
        #[serde(default)]
        offset: [f32; 3],
    },
    /// A correction for colours near a key colour. The key defaults to a mid
    /// red (hue 0, saturation 0.6, lightness 0.5, range 0.2, softness 0.1);
    /// the correction defaults to none.
    HslSecondary {
        /// Key hue, 0 to 360.
        #[serde(default)]
        key_hue: f32,
        /// Key saturation, 0 to 1.
        #[serde(default = "key_saturation")]
        key_saturation: f32,
        /// Key lightness, 0 to 1.
        #[serde(default = "half")]
        key_lightness: f32,
        /// How far from the key a colour still counts, 0.01 to 1.
        #[serde(default = "key_range")]
        range: f32,
        /// How gradual the selection's edge is, 0 to 1.
        #[serde(default = "key_softness")]
        softness: f32,
        /// Hue shift, -180 to 180.
        #[serde(default)]
        hue: f32,
        /// Saturation change, -1 to 1.
        #[serde(default)]
        saturation: f32,
        /// Brightness change, -1 to 1.
        #[serde(default)]
        brightness: f32,
    },
    /// Hue, saturation and luminance per colour range; each range defaults
    /// to no change.
    HueSaturation {
        /// Reds.
        #[serde(default)]
        reds: HueRangeDto,
        /// Yellows.
        #[serde(default)]
        yellows: HueRangeDto,
        /// Greens.
        #[serde(default)]
        greens: HueRangeDto,
        /// Cyans.
        #[serde(default)]
        cyans: HueRangeDto,
        /// Blues.
        #[serde(default)]
        blues: HueRangeDto,
        /// Magentas.
        #[serde(default)]
        magentas: HueRangeDto,
    },
    /// A vignette with full control; each setting 0 to 1, default 0.5.
    ShapedVignette {
        /// How dark the edge gets.
        #[serde(default = "half")]
        amount: f32,
        /// Where darkening starts, 0 (centre) to 1 (edge).
        #[serde(default = "half")]
        midpoint: f32,
        /// 0 follows the frame's shape; 1 is a circle.
        #[serde(default = "half")]
        roundness: f32,
        /// How gradual the edge is.
        #[serde(default = "half")]
        feather: f32,
    },
    /// Highlights, shadows, whites and blacks (-1 to 1); each defaults to 0.
    Tone {
        /// Highlights.
        #[serde(default)]
        highlights: f32,
        /// Shadows.
        #[serde(default)]
        shadows: f32,
        /// White point.
        #[serde(default)]
        whites: f32,
        /// Black point.
        #[serde(default)]
        blacks: f32,
    },
    /// Exposure (stops, -4 to 4); contrast, saturation, temperature and tint
    /// (-1 to 1). Each defaults to 0.
    BasicColor {
        /// Exposure change in stops.
        #[serde(default)]
        exposure: f32,
        /// Contrast change.
        #[serde(default)]
        contrast: f32,
        /// Saturation change.
        #[serde(default)]
        saturation: f32,
        /// White balance: negative cooler, positive warmer.
        #[serde(default)]
        temperature: f32,
        /// Negative green, positive magenta.
        #[serde(default)]
        tint: f32,
    },
    /// Gaussian blur, radius 0 to 100 sequence-frame pixels.
    GaussianBlur {
        /// Blur radius.
        radius: f32,
    },
    /// Unsharp-mask sharpen, 0 to 3.
    Sharpen {
        /// Strength.
        amount: f32,
    },
    /// Removes all colour.
    BlackAndWhite,
    /// Inverts the colours; `amount` 0 to 1, default 1.
    Invert {
        /// How much.
        #[serde(default = "full")]
        amount: f32,
    },
    /// Few levels per channel; `levels` 2 to 32, default 6.
    Posterize {
        /// Levels per channel.
        #[serde(default = "six")]
        levels: f32,
    },
    /// Square blocks; `size` 2 to 200 sequence pixels, default 20.
    Mosaic {
        /// Block size.
        #[serde(default = "twenty")]
        size: f32,
    },
    /// A blur along one direction; `angle` 0 to 360 (default 0), `length` 0 to 100 sequence pixels (default 10).
    DirectionalBlur {
        /// Direction in degrees.
        #[serde(default)]
        angle: f32,
        /// Blur length.
        #[serde(default = "ten")]
        length: f32,
    },
    /// Maps black to `black` and white to `white` (red, green, blue, each 0 to 1; defaults black and white) by `amount` 0 to 1 (default 1).
    Tint {
        /// The colour black becomes.
        #[serde(default)]
        black: [f32; 3],
        /// The colour white becomes.
        #[serde(default = "white")]
        white: [f32; 3],
        /// How much.
        #[serde(default = "full")]
        amount: f32,
    },
    /// Mirrors the picture; `horizontal` and `vertical` 0 or 1 (defaults 1 and 0).
    Flip {
        /// Left to right.
        #[serde(default = "full")]
        horizontal: f32,
        /// Top to bottom.
        #[serde(default)]
        vertical: f32,
    },
    /// Hides the edges; `left`, `top`, `right`, `bottom` fractions 0 to 1, default 0.
    Crop {
        /// From the left.
        #[serde(default)]
        left: f32,
        /// From the top.
        #[serde(default)]
        top: f32,
        /// From the right.
        #[serde(default)]
        right: f32,
        /// From the bottom.
        #[serde(default)]
        bottom: f32,
    },
    /// Draws the edges as lines.
    FindEdges,
    /// Grey relief.
    Emboss,
    /// Wide or long lens bend; `curvature` -1 to 1, default 0.2.
    LensDistortion {
        /// Curvature.
        #[serde(default = "curvature")]
        curvature: f32,
    },
    /// Midtone brightness; `gamma` 0.1 to 10, default 1.
    Gamma {
        /// Gamma.
        #[serde(default = "full")]
        gamma: f32,
    },
    /// Moves the four corners; `corners` eight numbers -1 to 2 (top-left, top-right, bottom-left, bottom-right x, y pairs), default the picture's own corners.
    CornerPin {
        /// The corners.
        #[serde(default = "unpinned")]
        corners: [f32; 8],
    },
    /// Saturates muted colours more; `amount` -2 to 2, default 0.5.
    Vibrance {
        /// How much.
        #[serde(default = "half")]
        amount: f32,
    },
    /// Splits red and blue apart; `amount` 0 to 50 sequence pixels, default 5.
    ChromaticAberration {
        /// Separation.
        #[serde(default = "five")]
        amount: f32,
    },
    /// Tidies the transparent edge masks and keys above it left: `choke`
    /// -20 to 20 sequence pixels (positive shrinks), `soften` 0 to 30
    /// (default 2), `contrast` 0 to 1.
    RefineEdge {
        /// Shrinks or spreads the edge.
        #[serde(default)]
        choke: f32,
        /// Softens the edge.
        #[serde(default = "two")]
        soften: f32,
        /// Hardens a soft edge.
        #[serde(default)]
        contrast: f32,
    },
    /// Keeps a brightness range: `low` (default 0.5) to `high` (default 1),
    /// fading over `softness` (default 0.1); `invert` 0 to 1.
    LumaMask {
        /// Darkest kept.
        #[serde(default = "half")]
        low: f32,
        /// Brightest kept.
        #[serde(default = "full")]
        high: f32,
        /// Fade either side.
        #[serde(default = "key_softness")]
        softness: f32,
        /// Keeps everything else instead.
        #[serde(default)]
        invert: f32,
    },
    /// Keeps the colours near a key colour, chosen as HSL Secondary's is;
    /// `invert` 0 to 1.
    ColourMask {
        /// Key hue, 0 to 360.
        #[serde(default)]
        key_hue: f32,
        /// Key saturation, 0 to 1.
        #[serde(default = "key_saturation")]
        key_saturation: f32,
        /// Key lightness, 0 to 1.
        #[serde(default = "half")]
        key_lightness: f32,
        /// How far from the key a colour still counts, 0.01 to 1.
        #[serde(default = "key_range")]
        range: f32,
        /// How gradual the selection's edge is, 0 to 1.
        #[serde(default = "key_softness")]
        softness: f32,
        /// Keeps everything else instead.
        #[serde(default)]
        invert: f32,
    },
    /// Makes a green or blue screen transparent, matching on colour, and
    /// takes its colour out of what remains (`spill`, 0 to 1).
    ChromaKey {
        /// Key hue, 0 to 360; defaults to green.
        #[serde(default = "screen_hue")]
        key_hue: f32,
        /// Key saturation, 0 to 1.
        #[serde(default = "key_saturation")]
        key_saturation: f32,
        /// Key lightness, 0 to 1.
        #[serde(default = "screen_lightness")]
        key_lightness: f32,
        /// How close a colour must be to the key, 0.01 to 1.
        #[serde(default = "screen_range")]
        range: f32,
        /// How gradual the edge is, 0 to 1.
        #[serde(default = "screen_softness")]
        softness: f32,
        /// How much of the screen's colour is taken out, 0 to 1.
        #[serde(default = "half")]
        spill: f32,
    },
    /// Steadies a shaky clip from an analysis of its source
    /// (`docs/QUESTIONS.md`, "Stabilise"); export analyses a source that
    /// has none.
    Stabilise {
        /// How much movement is smoothed away, 0 to 1 (about two seconds).
        #[serde(default = "half")]
        smoothing: f32,
        /// 1 zooms in so the edges never show, 0 leaves them.
        #[serde(default = "full_crop")]
        crop: f32,
    },
    /// Darkens the corners, 0 to 1.
    Vignette {
        /// Strength.
        amount: f32,
    },
    /// Shadow, midtone and highlight colour balance; each wheel defaults to
    /// neutral.
    ColorWheels {
        /// Shadows.
        #[serde(default)]
        shadows: ColorWheelDto,
        /// Midtones.
        #[serde(default)]
        midtones: ColorWheelDto,
        /// Highlights.
        #[serde(default)]
        highlights: ColorWheelDto,
    },
    /// A 3D LUT the project lists (`addLut`).
    Lut {
        /// The LUT's ID.
        lut_id: Uuid,
        /// How much of the look applies, 0 to 1; defaults to 1.
        #[serde(default = "full")]
        intensity: f32,
    },
    /// Tone curves: five outputs (0 to 1) at inputs 0, 0.25, 0.5, 0.75 and
    /// 1; each curve defaults to straight.
    Curves {
        /// All channels.
        #[serde(default = "identity")]
        master: ToneCurve,
        /// Red.
        #[serde(default = "identity")]
        red: ToneCurve,
        /// Green.
        #[serde(default = "identity")]
        green: ToneCurve,
        /// Blue.
        #[serde(default = "identity")]
        blue: ToneCurve,
    },
}

/// One colour wheel: `hue` in degrees (red 0, green 120, blue 240) and
/// `amount` 0 to 1.
#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ColorWheelDto {
    /// Hue pushed toward, 0 to 360.
    #[serde(default)]
    pub hue: f32,
    /// Strength, 0 to 1.
    #[serde(default)]
    pub amount: f32,
    /// Brightness offset, -1 to 1.
    #[serde(default, skip_serializing_if = "neutral_lightness")]
    pub lightness: f32,
}

#[allow(clippy::trivially_copy_pass_by_ref)] // Serde passes fields by reference.
fn neutral_lightness(value: &f32) -> bool {
    *value == 0.0
}

impl From<ColorWheelDto> for ColorWheel {
    fn from(value: ColorWheelDto) -> Self {
        Self {
            hue: value.hue,
            amount: value.amount,
            lightness: value.lightness,
        }
    }
}

impl From<ColorWheel> for ColorWheelDto {
    fn from(value: ColorWheel) -> Self {
        Self {
            hue: value.hue,
            amount: value.amount,
            lightness: value.lightness,
        }
    }
}

const fn identity() -> ToneCurve {
    IDENTITY_CURVE
}

/// One colour range's change: `hue` -180 to 180 degrees, `saturation` and
/// `luminance` -1 to 1; each defaults to 0.
#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct HueRangeDto {
    /// Hue shift in degrees.
    #[serde(default)]
    pub hue: f32,
    /// Saturation change.
    #[serde(default)]
    pub saturation: f32,
    /// Luminance change.
    #[serde(default)]
    pub luminance: f32,
}

impl From<HueRangeDto> for prism_project::HueRange {
    fn from(value: HueRangeDto) -> Self {
        Self {
            hue: value.hue,
            saturation: value.saturation,
            luminance: value.luminance,
        }
    }
}

impl From<prism_project::HueRange> for HueRangeDto {
    fn from(value: prism_project::HueRange) -> Self {
        Self {
            hue: value.hue,
            saturation: value.saturation,
            luminance: value.luminance,
        }
    }
}

const fn unit_gain() -> [f32; 3] {
    [1.0; 3]
}

const fn screen_hue() -> f32 {
    prism_project::GREEN_SCREEN.hue
}

const fn screen_lightness() -> f32 {
    prism_project::GREEN_SCREEN.lightness
}

const fn screen_range() -> f32 {
    prism_project::GREEN_SCREEN.range
}

const fn screen_softness() -> f32 {
    prism_project::GREEN_SCREEN.softness
}

const fn key_saturation() -> f32 {
    prism_project::SecondaryKey::DEFAULT.saturation
}

const fn key_range() -> f32 {
    prism_project::SecondaryKey::DEFAULT.range
}

const fn key_softness() -> f32 {
    prism_project::SecondaryKey::DEFAULT.softness
}

const fn full() -> f32 {
    1.0
}

/// The Mask effect's settings on the wire.
#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct MaskDto {
    /// Centre, 0 (left) to 1 (right).
    #[serde(default = "half")]
    center_x: f32,
    /// Centre, 0 (top) to 1 (bottom).
    #[serde(default = "half")]
    center_y: f32,
    /// Width in picture widths.
    #[serde(default = "half")]
    width: f32,
    /// Height in picture heights.
    #[serde(default = "half")]
    height: f32,
    /// 0 rectangle, 1 ellipse.
    #[serde(default = "full")]
    roundness: f32,
    /// Soft edge.
    #[serde(default = "mask_feather")]
    feather: f32,
    /// 0 keeps the inside, 1 the outside.
    #[serde(default)]
    invert: f32,
}

impl From<MaskDto> for VideoEffectKind {
    fn from(mask: MaskDto) -> Self {
        Self::Mask {
            center_x: mask.center_x,
            center_y: mask.center_y,
            width: mask.width,
            height: mask.height,
            roundness: mask.roundness,
            feather: mask.feather,
            invert: mask.invert,
        }
    }
}

/// One point of a path mask on the wire.
#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct MaskPointDto {
    /// Position, 0 (left) to 1 (right).
    x: f32,
    /// Position, 0 (top) to 1 (bottom).
    y: f32,
    /// Handle toward the previous point, from the point.
    #[serde(default)]
    in_x: f32,
    /// Handle toward the previous point, from the point.
    #[serde(default)]
    in_y: f32,
    /// Handle toward the next point, from the point.
    #[serde(default)]
    out_x: f32,
    /// Handle toward the next point, from the point.
    #[serde(default)]
    out_y: f32,
    /// Feather added to the mask's own at this point, 0 to 0.5 picture;
    /// left out, and not sent back, for none.
    #[serde(default, skip_serializing_if = "no_feather")]
    feather: f32,
}

/// Whether a point adds no feather of its own (by reference, for serde).
#[allow(clippy::trivially_copy_pass_by_ref)]
fn no_feather(feather: &f32) -> bool {
    *feather == 0.0
}

impl From<MaskPointDto> for prism_project::MaskPoint {
    fn from(point: MaskPointDto) -> Self {
        Self {
            x: point.x,
            y: point.y,
            in_x: point.in_x,
            in_y: point.in_y,
            out_x: point.out_x,
            out_y: point.out_y,
            feather: point.feather,
        }
    }
}

impl From<prism_project::MaskPoint> for MaskPointDto {
    fn from(point: prism_project::MaskPoint) -> Self {
        Self {
            x: point.x,
            y: point.y,
            in_x: point.in_x,
            in_y: point.in_y,
            out_x: point.out_x,
            out_y: point.out_y,
            feather: point.feather,
        }
    }
}

/// How one shape of a path mask combines with those before it, on the wire.
#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum ShapeModeDto {
    /// Keeps what is inside this shape too.
    Add,
    /// Cuts this shape out.
    Subtract,
    /// Keeps only what is inside this shape as well.
    Intersect,
}

impl From<ShapeModeDto> for prism_project::ShapeMode {
    fn from(mode: ShapeModeDto) -> Self {
        match mode {
            ShapeModeDto::Add => Self::Add,
            ShapeModeDto::Subtract => Self::Subtract,
            ShapeModeDto::Intersect => Self::Intersect,
        }
    }
}

impl From<prism_project::ShapeMode> for ShapeModeDto {
    fn from(mode: prism_project::ShapeMode) -> Self {
        match mode {
            prism_project::ShapeMode::Add => Self::Add,
            prism_project::ShapeMode::Subtract => Self::Subtract,
            prism_project::ShapeMode::Intersect => Self::Intersect,
        }
    }
}

/// One shape of a path mask on the wire: how many of the points, in order,
/// it takes, and how it combines with the shapes before it.
#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct MaskShapeDto {
    /// How many points the shape has, at least 3.
    points: usize,
    /// How it combines with the shapes before it.
    mode: ShapeModeDto,
}

/// A path mask from the wire. Too few or too many points, or shapes that do
/// not fit them, give a path the engine refuses as invalid, as an
/// out-of-range setting is refused.
fn path_mask(
    points: &[MaskPointDto],
    shapes: Option<&[MaskShapeDto]>,
    (feather, expansion, invert): (f32, f32, f32),
) -> VideoEffectKind {
    let points: Vec<prism_project::MaskPoint> = points.iter().copied().map(Into::into).collect();
    let built = match shapes {
        None => VideoEffectKind::path_mask(&points, feather, expansion, invert),
        Some(shapes) => {
            let shapes: Vec<(usize, prism_project::ShapeMode)> = shapes
                .iter()
                .map(|shape| (shape.points, shape.mode.into()))
                .collect();
            prism_project::MaskShapes::new(&shapes).and_then(|shapes| {
                VideoEffectKind::path_mask_with_shapes(
                    &points,
                    shapes,
                    (feather, expansion, invert),
                )
            })
        }
    };
    built.unwrap_or(VideoEffectKind::PathMask {
        points: [prism_project::MaskPoint::default(); prism_project::MAX_MASK_POINTS],
        count: 0,
        feather,
        expansion,
        invert,
        shapes: prism_project::MaskShapes::default(),
    })
}

const fn path_feather() -> f32 {
    0.02
}

const fn mask_feather() -> f32 {
    0.1
}

const fn six() -> f32 {
    6.0
}

const fn twenty() -> f32 {
    20.0
}

const fn ten() -> f32 {
    10.0
}

const fn two() -> f32 {
    2.0
}

const fn five() -> f32 {
    5.0
}

const fn white() -> [f32; 3] {
    [1.0; 3]
}

const fn curvature() -> f32 {
    0.2
}

const fn unpinned() -> [f32; 8] {
    prism_project::UNPINNED_CORNERS
}

const fn half() -> f32 {
    0.5
}

/// Stabilise crops by default, so its edges never show.
const fn full_crop() -> f32 {
    1.0
}

const fn enabled() -> bool {
    true
}

/// One effect in a clip's stack.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct VideoEffectDto {
    /// Whether the effect applies; false bypasses it. Defaults to true.
    #[serde(default = "enabled")]
    pub enabled: bool,
    /// For a Mask or Path Mask: limit the next effect to the mask's inside
    /// instead of cutting the clip. Defaults to false.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub limits_next: bool,
    /// The effect and its settings.
    #[serde(flatten)]
    pub kind: VideoEffectKindDto,
}

impl From<VideoEffectDto> for VideoEffect {
    // One flat arm per effect kind.
    #[allow(clippy::too_many_lines)]
    fn from(value: VideoEffectDto) -> Self {
        let kind = match value.kind {
            VideoEffectKindDto::AntiFlicker { amount } => VideoEffectKind::AntiFlicker { amount },
            VideoEffectKindDto::Mask(mask) => mask.into(),
            VideoEffectKindDto::PathMask {
                points,
                feather,
                expansion,
                invert,
                shapes,
            } => path_mask(&points, shapes.as_deref(), (feather, expansion, invert)),
            VideoEffectKindDto::ColourMatch { gain, offset } => {
                VideoEffectKind::ColourMatch { gain, offset }
            }
            VideoEffectKindDto::HslSecondary {
                key_hue,
                key_saturation,
                key_lightness,
                range,
                softness,
                hue,
                saturation,
                brightness,
            } => VideoEffectKind::HslSecondary {
                key: prism_project::SecondaryKey {
                    hue: key_hue,
                    saturation: key_saturation,
                    lightness: key_lightness,
                    range,
                    softness,
                },
                hue,
                saturation,
                brightness,
            },
            VideoEffectKindDto::HueSaturation {
                reds,
                yellows,
                greens,
                cyans,
                blues,
                magentas,
            } => VideoEffectKind::HueSaturation {
                ranges: [reds, yellows, greens, cyans, blues, magentas].map(Into::into),
            },
            VideoEffectKindDto::ShapedVignette {
                amount,
                midpoint,
                roundness,
                feather,
            } => VideoEffectKind::ShapedVignette {
                amount,
                midpoint,
                roundness,
                feather,
            },
            VideoEffectKindDto::Tone {
                highlights,
                shadows,
                whites,
                blacks,
            } => VideoEffectKind::Tone {
                highlights,
                shadows,
                whites,
                blacks,
            },
            VideoEffectKindDto::BasicColor {
                exposure,
                contrast,
                saturation,
                temperature,
                tint,
            } => VideoEffectKind::BasicColor {
                exposure,
                contrast,
                saturation,
                temperature,
                tint,
            },
            VideoEffectKindDto::GaussianBlur { radius } => VideoEffectKind::GaussianBlur { radius },
            VideoEffectKindDto::Sharpen { amount } => VideoEffectKind::Sharpen { amount },
            VideoEffectKindDto::BlackAndWhite => VideoEffectKind::BlackAndWhite,
            VideoEffectKindDto::Invert { amount } => VideoEffectKind::Invert { amount },
            VideoEffectKindDto::Posterize { levels } => VideoEffectKind::Posterize { levels },
            VideoEffectKindDto::Mosaic { size } => VideoEffectKind::Mosaic { size },
            VideoEffectKindDto::DirectionalBlur { angle, length } => {
                VideoEffectKind::DirectionalBlur { angle, length }
            }
            VideoEffectKindDto::Tint {
                black,
                white,
                amount,
            } => VideoEffectKind::Tint {
                black,
                white,
                amount,
            },
            VideoEffectKindDto::Flip {
                horizontal,
                vertical,
            } => VideoEffectKind::Flip {
                horizontal,
                vertical,
            },
            VideoEffectKindDto::Crop {
                left,
                top,
                right,
                bottom,
            } => VideoEffectKind::Crop {
                left,
                top,
                right,
                bottom,
            },
            VideoEffectKindDto::FindEdges => VideoEffectKind::FindEdges,
            VideoEffectKindDto::Emboss => VideoEffectKind::Emboss,
            VideoEffectKindDto::LensDistortion { curvature } => {
                VideoEffectKind::LensDistortion { curvature }
            }
            VideoEffectKindDto::Gamma { gamma } => VideoEffectKind::Gamma { gamma },
            VideoEffectKindDto::CornerPin { corners } => VideoEffectKind::CornerPin { corners },
            VideoEffectKindDto::Vibrance { amount } => VideoEffectKind::Vibrance { amount },
            VideoEffectKindDto::ChromaticAberration { amount } => {
                VideoEffectKind::ChromaticAberration { amount }
            }
            VideoEffectKindDto::RefineEdge {
                choke,
                soften,
                contrast,
            } => VideoEffectKind::RefineEdge {
                choke,
                soften,
                contrast,
            },
            VideoEffectKindDto::LumaMask {
                low,
                high,
                softness,
                invert,
            } => VideoEffectKind::LumaMask {
                low,
                high,
                softness,
                invert,
            },
            VideoEffectKindDto::ColourMask {
                key_hue,
                key_saturation,
                key_lightness,
                range,
                softness,
                invert,
            } => VideoEffectKind::ColourMask {
                key: prism_project::SecondaryKey {
                    hue: key_hue,
                    saturation: key_saturation,
                    lightness: key_lightness,
                    range,
                    softness,
                },
                invert,
            },
            VideoEffectKindDto::ChromaKey {
                key_hue,
                key_saturation,
                key_lightness,
                range,
                softness,
                spill,
            } => VideoEffectKind::ChromaKey {
                key: prism_project::SecondaryKey {
                    hue: key_hue,
                    saturation: key_saturation,
                    lightness: key_lightness,
                    range,
                    softness,
                },
                spill,
            },
            VideoEffectKindDto::Stabilise { smoothing, crop } => {
                VideoEffectKind::Stabilise { smoothing, crop }
            }
            VideoEffectKindDto::Vignette { amount } => VideoEffectKind::Vignette { amount },
            VideoEffectKindDto::ColorWheels {
                shadows,
                midtones,
                highlights,
            } => VideoEffectKind::ColorWheels {
                wheels: [shadows.into(), midtones.into(), highlights.into()],
            },
            VideoEffectKindDto::Curves {
                master,
                red,
                green,
                blue,
            } => VideoEffectKind::Curves {
                curves: [master, red, green, blue],
            },
            VideoEffectKindDto::Lut { lut_id, intensity } => VideoEffectKind::Lut {
                lut: LutId::from_uuid(lut_id),
                intensity,
            },
        };
        Self {
            enabled: value.enabled,
            kind,
            limits_next: value.limits_next,
        }
    }
}

impl From<VideoEffect> for VideoEffectDto {
    // One flat arm per effect kind.
    #[allow(clippy::too_many_lines)]
    fn from(value: VideoEffect) -> Self {
        let kind = match value.kind {
            VideoEffectKind::AntiFlicker { amount } => VideoEffectKindDto::AntiFlicker { amount },
            VideoEffectKind::PathMask {
                points,
                count,
                feather,
                expansion,
                invert,
                shapes,
            } => VideoEffectKindDto::PathMask {
                points: points
                    .iter()
                    .take(usize::from(count))
                    .copied()
                    .map(Into::into)
                    .collect(),
                feather,
                expansion,
                invert,
                // One shape is left out, as scripts written before shapes
                // expect.
                shapes: (shapes.len() > 1).then(|| {
                    shapes
                        .shapes()
                        .into_iter()
                        .map(|(range, mode)| MaskShapeDto {
                            points: range.len(),
                            mode: mode.into(),
                        })
                        .collect()
                }),
            },
            VideoEffectKind::Mask {
                center_x,
                center_y,
                width,
                height,
                roundness,
                feather,
                invert,
            } => VideoEffectKindDto::Mask(MaskDto {
                center_x,
                center_y,
                width,
                height,
                roundness,
                feather,
                invert,
            }),
            VideoEffectKind::ColourMatch { gain, offset } => {
                VideoEffectKindDto::ColourMatch { gain, offset }
            }
            VideoEffectKind::HslSecondary {
                key,
                hue,
                saturation,
                brightness,
            } => VideoEffectKindDto::HslSecondary {
                key_hue: key.hue,
                key_saturation: key.saturation,
                key_lightness: key.lightness,
                range: key.range,
                softness: key.softness,
                hue,
                saturation,
                brightness,
            },
            VideoEffectKind::HueSaturation {
                ranges: [reds, yellows, greens, cyans, blues, magentas],
            } => VideoEffectKindDto::HueSaturation {
                reds: reds.into(),
                yellows: yellows.into(),
                greens: greens.into(),
                cyans: cyans.into(),
                blues: blues.into(),
                magentas: magentas.into(),
            },
            VideoEffectKind::ShapedVignette {
                amount,
                midpoint,
                roundness,
                feather,
            } => VideoEffectKindDto::ShapedVignette {
                amount,
                midpoint,
                roundness,
                feather,
            },
            VideoEffectKind::Tone {
                highlights,
                shadows,
                whites,
                blacks,
            } => VideoEffectKindDto::Tone {
                highlights,
                shadows,
                whites,
                blacks,
            },
            VideoEffectKind::BasicColor {
                exposure,
                contrast,
                saturation,
                temperature,
                tint,
            } => VideoEffectKindDto::BasicColor {
                exposure,
                contrast,
                saturation,
                temperature,
                tint,
            },
            VideoEffectKind::GaussianBlur { radius } => VideoEffectKindDto::GaussianBlur { radius },
            VideoEffectKind::Sharpen { amount } => VideoEffectKindDto::Sharpen { amount },
            VideoEffectKind::BlackAndWhite => VideoEffectKindDto::BlackAndWhite,
            VideoEffectKind::Invert { amount } => VideoEffectKindDto::Invert { amount },
            VideoEffectKind::Posterize { levels } => VideoEffectKindDto::Posterize { levels },
            VideoEffectKind::Mosaic { size } => VideoEffectKindDto::Mosaic { size },
            VideoEffectKind::DirectionalBlur { angle, length } => {
                VideoEffectKindDto::DirectionalBlur { angle, length }
            }
            VideoEffectKind::Tint {
                black,
                white,
                amount,
            } => VideoEffectKindDto::Tint {
                black,
                white,
                amount,
            },
            VideoEffectKind::Flip {
                horizontal,
                vertical,
            } => VideoEffectKindDto::Flip {
                horizontal,
                vertical,
            },
            VideoEffectKind::Crop {
                left,
                top,
                right,
                bottom,
            } => VideoEffectKindDto::Crop {
                left,
                top,
                right,
                bottom,
            },
            VideoEffectKind::FindEdges => VideoEffectKindDto::FindEdges,
            VideoEffectKind::Emboss => VideoEffectKindDto::Emboss,
            VideoEffectKind::LensDistortion { curvature } => {
                VideoEffectKindDto::LensDistortion { curvature }
            }
            VideoEffectKind::Gamma { gamma } => VideoEffectKindDto::Gamma { gamma },
            VideoEffectKind::CornerPin { corners } => VideoEffectKindDto::CornerPin { corners },
            VideoEffectKind::Vibrance { amount } => VideoEffectKindDto::Vibrance { amount },
            VideoEffectKind::ChromaticAberration { amount } => {
                VideoEffectKindDto::ChromaticAberration { amount }
            }
            VideoEffectKind::RefineEdge {
                choke,
                soften,
                contrast,
            } => VideoEffectKindDto::RefineEdge {
                choke,
                soften,
                contrast,
            },
            VideoEffectKind::LumaMask {
                low,
                high,
                softness,
                invert,
            } => VideoEffectKindDto::LumaMask {
                low,
                high,
                softness,
                invert,
            },
            VideoEffectKind::ColourMask { key, invert } => VideoEffectKindDto::ColourMask {
                key_hue: key.hue,
                key_saturation: key.saturation,
                key_lightness: key.lightness,
                range: key.range,
                softness: key.softness,
                invert,
            },
            VideoEffectKind::ChromaKey { key, spill } => VideoEffectKindDto::ChromaKey {
                key_hue: key.hue,
                key_saturation: key.saturation,
                key_lightness: key.lightness,
                range: key.range,
                softness: key.softness,
                spill,
            },
            VideoEffectKind::Stabilise { smoothing, crop } => {
                VideoEffectKindDto::Stabilise { smoothing, crop }
            }
            VideoEffectKind::Vignette { amount } => VideoEffectKindDto::Vignette { amount },
            VideoEffectKind::ColorWheels {
                wheels: [shadows, midtones, highlights],
            } => VideoEffectKindDto::ColorWheels {
                shadows: shadows.into(),
                midtones: midtones.into(),
                highlights: highlights.into(),
            },
            VideoEffectKind::Curves {
                curves: [master, red, green, blue],
            } => VideoEffectKindDto::Curves {
                master,
                red,
                green,
                blue,
            },
            VideoEffectKind::Lut { lut, intensity } => VideoEffectKindDto::Lut {
                lut_id: lut.as_uuid(),
                intensity,
            },
        };
        Self {
            enabled: value.enabled,
            limits_next: value.limits_next,
            kind,
        }
    }
}

/// The `setClipEffects` operation: replaces a video clip's effect stack (an
/// empty list removes it).
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ClipEffectsDto {
    /// Owning sequence.
    pub sequence_id: Uuid,
    /// Owning video track.
    pub track_id: Uuid,
    /// Clip to update.
    pub clip_id: Uuid,
    /// Effects in the order they apply.
    pub effects: Vec<VideoEffectDto>,
}

impl ClipEffectsDto {
    pub(super) fn into_command(self) -> Command {
        Command::SetClipEffects {
            sequence_id: SequenceId::from_uuid(self.sequence_id),
            track_id: TrackId::from_uuid(self.track_id),
            clip_id: ClipId::from_uuid(self.clip_id),
            effects: self.effects.into_iter().map(Into::into).collect(),
        }
    }
}

/// The `addLut` and `relinkLut` operations: list a LUT file under `id`, or
/// point a listed LUT at another file. A LUT no effect uses is dropped when
/// the transaction commits, so add it with the `setClipEffects` that uses it.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LutDto {
    /// The LUT's ID.
    pub id: Uuid,
    /// The LUT file (`.cube` or `.3dl`).
    pub source_path: String,
}

impl LutDto {
    pub(super) fn into_add(self) -> Command {
        Command::AddLut {
            id: LutId::from_uuid(self.id),
            source_path: self.source_path,
        }
    }

    pub(super) fn into_relink(self) -> Command {
        Command::RelinkLut {
            id: LutId::from_uuid(self.id),
            source_path: self.source_path,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::VideoEffectDto;
    use crate::{API_VERSION, Request};
    use prism_commands::Command;
    use prism_project::AnimatedProperty;
    use prism_project::VideoEffect;

    /// Each effect added to widen the library reads with only its type, as the
    /// catalogue's default, and survives a round trip.
    #[test]
    fn library_effects_default_and_round_trip() -> Result<(), Box<dyn std::error::Error>> {
        for kind in prism_project::VIDEO_EFFECTS.iter().skip(15) {
            let dto = VideoEffectDto::from(VideoEffect::new(*kind));
            let json = serde_json::to_value(&dto)?;
            let kind_name = json["type"].as_str().ok_or("no type")?.to_owned();
            let bare: VideoEffectDto =
                serde_json::from_value(serde_json::json!({ "type": kind_name }))?;
            assert_eq!(VideoEffect::from(bare).kind, *kind, "{kind_name}");
            let back: VideoEffectDto = serde_json::from_value(json)?;
            assert_eq!(VideoEffect::from(back).kind, *kind);
        }
        let crop: VideoEffectDto = serde_json::from_value(
            serde_json::json!({"type": "crop", "left": 0.25, "enabled": false}),
        )?;
        let effect = VideoEffect::from(crop);
        assert!(!effect.enabled);
        assert_eq!(effect.kind.values(), vec![0.25, 0.0, 0.0, 0.0]);
        Ok(())
    }

    #[test]
    fn a_mask_reads_and_writes_whether_it_limits_the_next_effect()
    -> Result<(), Box<dyn std::error::Error>> {
        let limiting: VideoEffectDto =
            serde_json::from_value(serde_json::json!({"type": "mask", "limitsNext": true}))?;
        let effect = VideoEffect::from(limiting);
        assert!(effect.limits_next && effect.is_valid());
        let json = serde_json::to_value(VideoEffectDto::from(effect))?;
        assert_eq!(json["limitsNext"], serde_json::json!(true));
        // Left out, it is false, and false is not written.
        let plain: VideoEffectDto = serde_json::from_value(serde_json::json!({"type": "mask"}))?;
        let effect = VideoEffect::from(plain);
        assert!(!effect.limits_next);
        let json = serde_json::to_value(VideoEffectDto::from(effect))?;
        assert!(json.get("limitsNext").is_none());
        Ok(())
    }

    #[test]
    fn set_clip_keyframe_can_name_an_effect_setting() -> Result<(), Box<dyn std::error::Error>> {
        let id = "00000000-0000-0000-0000-000000000001";
        let request: Request = serde_json::from_value(serde_json::json!({
            "requestId": "key", "apiVersion": API_VERSION,
            "operation": {"type": "setClipKeyframe", "sequenceId": id, "trackId": id, "clipId": id,
                "property": {"effect": {"index": 1, "setting": 3}},
                "time": {"value": 1, "timescale": 2}, "value": 0.25, "interpolation": "linear"}
        }))?;
        assert!(matches!(
            request.into_command()?,
            Command::SetClipKeyframe {
                property: AnimatedProperty::Effect {
                    effect: 1,
                    setting: 3
                },
                ..
            }
        ));
        // Named properties still read as before.
        let named: Request = serde_json::from_value(serde_json::json!({
            "requestId": "key", "apiVersion": API_VERSION,
            "operation": {"type": "deleteClipKeyframe", "sequenceId": id, "trackId": id, "clipId": id,
                "property": "opacity", "time": {"value": 0, "timescale": 1}}
        }))?;
        assert!(named.into_command().is_ok());
        Ok(())
    }

    #[test]
    fn a_mask_reads_with_defaults_and_writes_back_flat() -> Result<(), Box<dyn std::error::Error>> {
        use super::VideoEffectDto;
        use prism_project::{VideoEffect, VideoEffectKind};
        let dto: VideoEffectDto =
            serde_json::from_value(serde_json::json!({"type": "mask", "width": 1.5, "invert": 1}))?;
        let effect = VideoEffect::from(dto);
        assert_eq!(
            effect.kind,
            VideoEffectKind::Mask {
                center_x: 0.5,
                center_y: 0.5,
                width: 1.5,
                height: 0.5,
                roundness: 1.0,
                feather: 0.1,
                invert: 1.0,
            }
        );
        let json = serde_json::to_value(VideoEffectDto::from(effect))?;
        assert_eq!(json["type"], "mask");
        assert_eq!(json["centerX"], 0.5);
        assert_eq!(json["roundness"], 1.0);
        Ok(())
    }

    #[test]
    fn a_path_mask_carries_its_points() -> Result<(), Box<dyn std::error::Error>> {
        use super::VideoEffectDto;
        use prism_project::{MaskPoint, VideoEffect, VideoEffectKind};
        let dto: VideoEffectDto = serde_json::from_value(serde_json::json!({
            "type": "pathMask",
            "points": [{"x": 0.1, "y": 0.1}, {"x": 0.9, "y": 0.1, "outY": 0.25}, {"x": 0.5, "y": 0.9}],
        }))?;
        let effect = VideoEffect::from(dto);
        let expected = VideoEffectKind::path_mask(
            &[
                MaskPoint::corner(0.1, 0.1),
                MaskPoint {
                    out_y: 0.25,
                    ..MaskPoint::corner(0.9, 0.1)
                },
                MaskPoint::corner(0.5, 0.9),
            ],
            0.02,
            0.0,
            0.0,
        );
        assert_eq!(Some(effect.kind), expected);
        assert!(effect.kind.is_valid());
        let json = serde_json::to_value(VideoEffectDto::from(effect))?;
        assert_eq!(json["type"], "pathMask");
        assert_eq!(json["points"].as_array().map(Vec::len), Some(3));
        assert_eq!(json["points"][1]["outY"], 0.25);
        // Two points are not a shape; the engine refuses it as invalid.
        let short: VideoEffectDto = serde_json::from_value(serde_json::json!({
            "type": "pathMask", "points": [{"x": 0, "y": 0}, {"x": 1, "y": 1}],
        }))?;
        assert!(!VideoEffect::from(short).kind.is_valid());
        Ok(())
    }

    #[test]
    fn a_path_mask_carries_its_shapes() -> Result<(), Box<dyn std::error::Error>> {
        use super::VideoEffectDto;
        use prism_project::{MaskShapes, ShapeMode, VideoEffect, VideoEffectKind};
        let square = |left: f64| {
            serde_json::json!([
                {"x": left, "y": 0.1}, {"x": left + 0.3, "y": 0.1},
                {"x": left + 0.3, "y": 0.4}, {"x": left, "y": 0.4},
            ])
        };
        let mut points = square(0.1).as_array().cloned().unwrap_or_default();
        points.extend(square(0.5).as_array().cloned().unwrap_or_default());
        let dto: VideoEffectDto = serde_json::from_value(serde_json::json!({
            "type": "pathMask",
            "points": points,
            "shapes": [{"points": 4, "mode": "add"}, {"points": 4, "mode": "subtract"}],
        }))?;
        let effect = VideoEffect::from(dto);
        assert!(effect.kind.is_valid());
        let VideoEffectKind::PathMask { shapes, .. } = effect.kind else {
            return Err("not a path mask".into());
        };
        assert_eq!(
            Some(shapes),
            MaskShapes::new(&[(4, ShapeMode::Add), (4, ShapeMode::Subtract)])
        );
        let json = serde_json::to_value(VideoEffectDto::from(effect))?;
        assert_eq!(json["shapes"][1]["mode"], "subtract");
        assert_eq!(json["shapes"][0]["points"], 4);
        // One shape is not written, and shapes that miss points are refused.
        let single: VideoEffectDto = serde_json::from_value(serde_json::json!({
            "type": "pathMask", "points": square(0.1),
        }))?;
        let json = serde_json::to_value(VideoEffectDto::from(VideoEffect::from(single)))?;
        assert!(json.get("shapes").is_none());
        let short: VideoEffectDto = serde_json::from_value(serde_json::json!({
            "type": "pathMask", "points": points,
            "shapes": [{"points": 4, "mode": "add"}, {"points": 3, "mode": "intersect"}],
        }))?;
        assert!(!VideoEffect::from(short).kind.is_valid());
        Ok(())
    }

    /// A point's own feather is read and sent back, and left out when 0.
    #[test]
    fn path_mask_points_carry_their_feather() -> Result<(), Box<dyn std::error::Error>> {
        let dto: VideoEffectDto = serde_json::from_value(serde_json::json!({
            "type": "pathMask",
            "points": [{"x": 0.1, "y": 0.1, "feather": 0.2}, {"x": 0.9, "y": 0.1}, {"x": 0.5, "y": 0.9}],
        }))?;
        let effect = VideoEffect::from(dto);
        assert!(effect.kind.is_valid());
        let prism_project::VideoEffectKind::PathMask { points, .. } = effect.kind else {
            return Err("not a path mask".into());
        };
        assert!((points[0].feather - 0.2).abs() < 1e-6);
        let json = serde_json::to_value(VideoEffectDto::from(effect))?;
        assert_eq!(json["points"][0]["feather"], serde_json::json!(0.2_f32));
        assert!(json["points"][1].get("feather").is_none());
        let too_soft: VideoEffectDto = serde_json::from_value(serde_json::json!({
            "type": "pathMask",
            "points": [{"x": 0.1, "y": 0.1, "feather": 0.6}, {"x": 0.9, "y": 0.1}, {"x": 0.5, "y": 0.9}],
        }))?;
        assert!(!VideoEffect::from(too_soft).kind.is_valid());
        Ok(())
    }
}
