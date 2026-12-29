//! Protocol shape for titles: timed text overlays and their styling.

use super::protocol::{ProtocolError, RationalTimeDto};
use super::{
    Deserialize, RgbaColor, Serialize, Title, TitleAlignment, TitleFontWeight, TitleId,
    TitleStroke, Uuid,
};

/// Serialized normalized RGBA color.
#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RgbaColorDto {
    /// Red channel.
    pub red: f32,
    /// Green channel.
    pub green: f32,
    /// Blue channel.
    pub blue: f32,
    /// Alpha channel.
    pub alpha: f32,
}

/// Serialized title outline.
#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TitleStrokeDto {
    /// Outline color.
    pub color: RgbaColorDto,
    /// Outline width in output pixels.
    pub width: f32,
}

/// Serialized title alignment.
#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum TitleAlignmentDto {
    /// Left aligned.
    Left,
    /// Horizontally centered.
    Center,
    /// Right aligned.
    Right,
}

/// Serialized title font weight.
#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum TitleFontWeightDto {
    /// Regular face.
    Regular,
    /// Bold face.
    Bold,
}

/// Serialized timed text overlay.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TitleDto {
    /// Stable title identifier.
    pub id: Uuid,
    /// Displayed text.
    pub text: String,
    /// Requested font family.
    pub font_family: String,
    /// Font size in output pixels.
    pub font_size: f32,
    /// Font weight.
    pub font_weight: TitleFontWeightDto,
    /// Horizontal alignment.
    pub alignment: TitleAlignmentDto,
    /// Glyph fill.
    pub fill: RgbaColorDto,
    /// Optional glyph outline.
    pub stroke: Option<TitleStrokeDto>,
    /// Optional text-box background.
    pub background: Option<RgbaColorDto>,
    /// Exact sequence start.
    pub start: RationalTimeDto,
    /// Exact visible duration.
    pub duration: RationalTimeDto,
}

impl From<RgbaColorDto> for RgbaColor {
    fn from(value: RgbaColorDto) -> Self {
        Self {
            red: value.red,
            green: value.green,
            blue: value.blue,
            alpha: value.alpha,
        }
    }
}

impl From<TitleStrokeDto> for TitleStroke {
    fn from(value: TitleStrokeDto) -> Self {
        Self {
            color: value.color.into(),
            width: value.width,
        }
    }
}

impl From<TitleAlignmentDto> for TitleAlignment {
    fn from(value: TitleAlignmentDto) -> Self {
        match value {
            TitleAlignmentDto::Left => Self::Left,
            TitleAlignmentDto::Center => Self::Center,
            TitleAlignmentDto::Right => Self::Right,
        }
    }
}

impl From<TitleFontWeightDto> for TitleFontWeight {
    fn from(value: TitleFontWeightDto) -> Self {
        match value {
            TitleFontWeightDto::Regular => Self::Regular,
            TitleFontWeightDto::Bold => Self::Bold,
        }
    }
}

impl TryFrom<TitleDto> for Title {
    type Error = ProtocolError;

    fn try_from(value: TitleDto) -> Result<Self, Self::Error> {
        Ok(Self {
            id: TitleId::from_uuid(value.id),
            text: value.text,
            font_family: value.font_family,
            font_size: value.font_size,
            font_weight: value.font_weight.into(),
            alignment: value.alignment.into(),
            fill: value.fill.into(),
            stroke: value.stroke.map(Into::into),
            background: value.background.map(Into::into),
            start: value.start.try_into()?,
            duration: value.duration.try_into()?,
        })
    }
}

use super::clipboard_dtos::time;

const fn color(value: RgbaColor) -> RgbaColorDto {
    RgbaColorDto {
        red: value.red,
        green: value.green,
        blue: value.blue,
        alpha: value.alpha,
    }
}

impl From<&Title> for TitleDto {
    fn from(title: &Title) -> Self {
        Self {
            id: title.id.as_uuid(),
            text: title.text.clone(),
            font_family: title.font_family.clone(),
            font_size: title.font_size,
            font_weight: match title.font_weight {
                TitleFontWeight::Regular => TitleFontWeightDto::Regular,
                TitleFontWeight::Bold => TitleFontWeightDto::Bold,
            },
            alignment: match title.alignment {
                TitleAlignment::Left => TitleAlignmentDto::Left,
                TitleAlignment::Center => TitleAlignmentDto::Center,
                TitleAlignment::Right => TitleAlignmentDto::Right,
            },
            fill: color(title.fill),
            stroke: title.stroke.map(|stroke| TitleStrokeDto {
                color: color(stroke.color),
                width: stroke.width,
            }),
            background: title.background.map(color),
            start: time(title.start),
            duration: time(title.duration),
        }
    }
}

/// A title's drop shadow on the wire.
#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TitleShadowDto {
    /// Shadow colour.
    pub color: RgbaColorDto,
    /// Distance in output pixels, 0 to 200.
    pub distance: f32,
    /// Direction in degrees clockwise from right, 0 to 360.
    pub angle: f32,
    /// Edge softness in output pixels, 0 to 50.
    #[serde(default)]
    pub softness: f32,
}

/// A shape's outline on the wire.
#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum TitleShapeKindDto {
    /// A rectangle, optionally with rounded corners.
    Rectangle,
    /// An ellipse.
    Ellipse,
    /// A line across the box's width, drawn with the stroke.
    Line,
    /// A regular polygon of `sides` sides, a corner at the top.
    Polygon,
}

/// A fill that blends from the shape's fill colour into `color`.
#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TitleGradientDto {
    /// The colour at the far end, or the edge when radial.
    pub color: RgbaColorDto,
    /// Degrees clockwise from left to right, -360 to 360.
    #[serde(default)]
    pub angle: f32,
    /// Spreads out from the centre instead of across.
    #[serde(default)]
    pub radial: bool,
}

/// A rectangle, ellipse, polygon or line under a title's text, placed and
/// sized in fractions of the frame.
#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TitleShapeDto {
    /// Its outline.
    pub kind: TitleShapeKindDto,
    /// Centre from the frame's top left, each -0.5 to 1.5.
    pub center: [f32; 2],
    /// Width and height, each above 0 and up to 2.
    pub size: [f32; 2],
    /// Clockwise turn in degrees, -360 to 360.
    #[serde(default)]
    pub rotation: f32,
    /// Corner radius as a fraction of the shorter side, 0 to 0.5.
    #[serde(default)]
    pub corner_radius: f32,
    /// Inside colour.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fill: Option<RgbaColorDto>,
    /// A line just inside the edge (a line shape's own colour and width).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stroke: Option<TitleStrokeDto>,
    /// Opacity of the whole shape, 0 to 1; defaults to 1.
    #[serde(default = "unit")]
    pub opacity: f32,
    /// A polygon's sides, 3 to 12; other kinds leave it out.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub sides: u8,
    /// Blends the fill into a second colour.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gradient: Option<TitleGradientDto>,
}

#[allow(clippy::trivially_copy_pass_by_ref)]
const fn is_zero(value: &u8) -> bool {
    *value == 0
}

impl From<TitleShapeDto> for prism_project::TitleShape {
    fn from(value: TitleShapeDto) -> Self {
        Self {
            kind: match value.kind {
                TitleShapeKindDto::Rectangle => prism_project::TitleShapeKind::Rectangle,
                TitleShapeKindDto::Ellipse => prism_project::TitleShapeKind::Ellipse,
                TitleShapeKindDto::Line => prism_project::TitleShapeKind::Line,
                TitleShapeKindDto::Polygon => prism_project::TitleShapeKind::Polygon,
            },
            center: value.center,
            size: value.size,
            rotation: value.rotation,
            corner_radius: value.corner_radius,
            fill: value.fill.map(Into::into),
            stroke: value.stroke.map(Into::into),
            opacity: value.opacity,
            sides: value.sides,
            gradient: value.gradient.map(|gradient| prism_project::TitleGradient {
                color: gradient.color.into(),
                angle: gradient.angle,
                radial: gradient.radial,
            }),
        }
    }
}

impl From<&prism_project::TitleShape> for TitleShapeDto {
    fn from(shape: &prism_project::TitleShape) -> Self {
        Self {
            kind: match shape.kind {
                prism_project::TitleShapeKind::Rectangle => TitleShapeKindDto::Rectangle,
                prism_project::TitleShapeKind::Ellipse => TitleShapeKindDto::Ellipse,
                prism_project::TitleShapeKind::Line => TitleShapeKindDto::Line,
                prism_project::TitleShapeKind::Polygon => TitleShapeKindDto::Polygon,
            },
            center: shape.center,
            size: shape.size,
            rotation: shape.rotation,
            corner_radius: shape.corner_radius,
            fill: shape.fill.map(color),
            stroke: shape.stroke.map(|stroke| TitleStrokeDto {
                color: color(stroke.color),
                width: stroke.width,
            }),
            opacity: shape.opacity,
            sides: shape.sides,
            gradient: shape.gradient.map(|gradient| TitleGradientDto {
                color: color(gradient.color),
                angle: gradient.angle,
                radial: gradient.radial,
            }),
        }
    }
}

impl From<&prism_project::TitleStyle> for TitleStyleDto {
    fn from(style: &prism_project::TitleStyle) -> Self {
        Self {
            italic: style.italic,
            all_caps: style.all_caps,
            underline: style.underline,
            tracking: style.tracking,
            leading: style.leading,
            offset: style.offset,
            shadow: style.shadow.map(|shadow| TitleShadowDto {
                color: color(shadow.color),
                distance: shadow.distance,
                angle: shadow.angle,
                softness: shadow.softness,
            }),
            shapes: style.shapes.iter().map(TitleShapeDto::from).collect(),
            animation: style
                .animation
                .is_animated()
                .then(|| style.animation.into()),
            keyframes: style.keyframes.iter().map(TitleKeyframeDto::from).collect(),
        }
    }
}

/// A title property keyframes animate (#714).
#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum TitlePropertyDto {
    /// Shift right in frame widths, -2 to 2.
    PositionX,
    /// Shift down in frame heights, -2 to 2.
    PositionY,
    /// Size, 0 to 10 (1 as set).
    Scale,
    /// Opacity, 0 to 1.
    Opacity,
}

/// One title keyframe on the wire, its time from the title's start.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TitleKeyframeDto {
    /// The animated property.
    pub property: TitlePropertyDto,
    /// Time from the title's start.
    pub time: RationalTimeDto,
    /// The value there.
    pub value: f32,
    /// How it moves to the next; linear when left out. Not a bezier.
    #[serde(default = "linear")]
    pub interpolation: super::keyframe_dtos::KeyframeInterpolationDto,
}

const fn linear() -> super::keyframe_dtos::KeyframeInterpolationDto {
    super::keyframe_dtos::KeyframeInterpolationDto::Linear
}

impl From<&prism_project::TitleKeyframe> for TitleKeyframeDto {
    fn from(key: &prism_project::TitleKeyframe) -> Self {
        use super::keyframe_dtos::KeyframeInterpolationDto as Ease;
        use prism_project::{KeyframeInterpolation, TitleProperty};
        Self {
            property: match key.property {
                TitleProperty::PositionX => TitlePropertyDto::PositionX,
                TitleProperty::PositionY => TitlePropertyDto::PositionY,
                TitleProperty::Scale => TitlePropertyDto::Scale,
                TitleProperty::Opacity => TitlePropertyDto::Opacity,
            },
            time: super::clipboard_dtos::time(key.time),
            value: key.value,
            interpolation: match key.interpolation {
                KeyframeInterpolation::Hold => Ease::Hold,
                KeyframeInterpolation::Linear => Ease::Linear,
                KeyframeInterpolation::EaseIn => Ease::EaseIn,
                KeyframeInterpolation::EaseOut => Ease::EaseOut,
                KeyframeInterpolation::EaseInOut | KeyframeInterpolation::Bezier(_) => {
                    Ease::EaseInOut
                }
            },
        }
    }
}

impl TryFrom<TitleKeyframeDto> for prism_project::TitleKeyframe {
    type Error = ProtocolError;

    fn try_from(value: TitleKeyframeDto) -> Result<Self, Self::Error> {
        use prism_project::TitleProperty;
        Ok(Self {
            property: match value.property {
                TitlePropertyDto::PositionX => TitleProperty::PositionX,
                TitlePropertyDto::PositionY => TitleProperty::PositionY,
                TitlePropertyDto::Scale => TitleProperty::Scale,
                TitlePropertyDto::Opacity => TitleProperty::Opacity,
            },
            time: value.time.try_into()?,
            value: value.value,
            interpolation: value.interpolation.into(),
        })
    }
}

/// A title's text style on the wire; every setting may be left out.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TitleStyleDto {
    /// Slanted letters.
    #[serde(default)]
    pub italic: bool,
    /// Every letter as a capital.
    #[serde(default)]
    pub all_caps: bool,
    /// A line under the text.
    #[serde(default)]
    pub underline: bool,
    /// Extra letter spacing in ems, -0.2 to 1.
    #[serde(default)]
    pub tracking: f32,
    /// Line height multiple, 0.5 to 3; defaults to 1.
    #[serde(default = "unit")]
    pub leading: f32,
    /// Offset from the usual place, in frame fractions, each -1 to 1.
    #[serde(default)]
    pub offset: [f32; 2],
    /// Optional drop shadow.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shadow: Option<TitleShadowDto>,
    /// Shapes under the text, first at the back; at most 8.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub shapes: Vec<TitleShapeDto>,
    /// How the title moves in, out and across; none when left out.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub animation: Option<super::title_animation_dtos::TitleAnimationDto>,
    /// Keyframes of position, scale and opacity; none when left out.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub keyframes: Vec<TitleKeyframeDto>,
}

const fn unit() -> f32 {
    1.0
}

impl TryFrom<TitleStyleDto> for prism_project::TitleStyle {
    type Error = ProtocolError;

    fn try_from(value: TitleStyleDto) -> Result<Self, Self::Error> {
        Ok(Self {
            italic: value.italic,
            all_caps: value.all_caps,
            underline: value.underline,
            tracking: value.tracking,
            leading: value.leading,
            offset: value.offset,
            shadow: value.shadow.map(|shadow| prism_project::TitleShadow {
                color: shadow.color.into(),
                distance: shadow.distance,
                angle: shadow.angle,
                softness: shadow.softness,
            }),
            shapes: value.shapes.into_iter().map(Into::into).collect(),
            animation: value
                .animation
                .map(TryInto::try_into)
                .transpose()?
                .unwrap_or_default(),
            keyframes: value
                .keyframes
                .into_iter()
                .map(TryInto::try_into)
                .collect::<Result<_, _>>()?,
        })
    }
}

#[cfg(test)]
mod style_tests {
    use super::TitleStyleDto;

    #[test]
    fn a_bare_style_is_the_default_and_settings_read() -> Result<(), Box<dyn std::error::Error>> {
        let bare: TitleStyleDto = serde_json::from_str("{}")?;
        assert_eq!(
            prism_project::TitleStyle::try_from(bare)?,
            prism_project::TitleStyle::DEFAULT
        );
        let styled: TitleStyleDto = serde_json::from_str(
            r#"{"italic": true, "leading": 1.5, "offset": [0, -0.5],
                "shadow": {"color": {"red": 0, "green": 0, "blue": 0, "alpha": 0.5},
                           "distance": 4, "angle": 45}}"#,
        )?;
        let style = prism_project::TitleStyle::try_from(styled)?;
        assert!(style.italic && style.is_valid());
        assert_eq!(
            style.offset.map(f32::to_bits),
            [0.0, -0.5_f32].map(f32::to_bits)
        );
        assert_eq!(style.shadow.map(|shadow| shadow.softness), Some(0.0));
        Ok(())
    }

    #[test]
    fn shapes_read_with_their_defaults() -> Result<(), Box<dyn std::error::Error>> {
        let styled: TitleStyleDto = serde_json::from_str(
            r#"{"shapes": [
                {"kind": "rectangle", "center": [0.5, 0.8], "size": [0.6, 0.1],
                 "cornerRadius": 0.25,
                 "fill": {"red": 1, "green": 1, "blue": 1, "alpha": 0.8}},
                {"kind": "ellipse", "center": [0.2, 0.2], "size": [0.1, 0.1],
                 "rotation": 15,
                 "stroke": {"color": {"red": 1, "green": 0, "blue": 0, "alpha": 1},
                            "width": 3}}]}"#,
        )?;
        let style = prism_project::TitleStyle::try_from(styled)?;
        assert!(style.is_valid());
        assert_eq!(style.shapes.len(), 2);
        assert_eq!(
            style.shapes[0].kind,
            prism_project::TitleShapeKind::Rectangle
        );
        assert_eq!(style.shapes[0].rotation.to_bits(), 0.0_f32.to_bits());
        assert_eq!(style.shapes[1].kind, prism_project::TitleShapeKind::Ellipse);
        assert!(style.shapes[1].fill.is_none() && style.shapes[1].stroke.is_some());
        // Back to the wire and in again, unchanged.
        let again = prism_project::TitleStyle::try_from(TitleStyleDto::from(&style))?;
        assert_eq!(again, style);
        Ok(())
    }
}
