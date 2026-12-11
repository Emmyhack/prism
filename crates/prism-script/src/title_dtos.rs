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

/// A title's text style on the wire; every setting may be left out.
#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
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
}

const fn unit() -> f32 {
    1.0
}

impl From<TitleStyleDto> for prism_project::TitleStyle {
    fn from(value: TitleStyleDto) -> Self {
        Self {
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
        }
    }
}

#[cfg(test)]
mod style_tests {
    use super::TitleStyleDto;

    #[test]
    fn a_bare_style_is_the_default_and_settings_read() -> Result<(), serde_json::Error> {
        let bare: TitleStyleDto = serde_json::from_str("{}")?;
        assert_eq!(
            prism_project::TitleStyle::from(bare),
            prism_project::TitleStyle::DEFAULT
        );
        let styled: TitleStyleDto = serde_json::from_str(
            r#"{"italic": true, "leading": 1.5, "offset": [0, -0.5],
                "shadow": {"color": {"red": 0, "green": 0, "blue": 0, "alpha": 0.5},
                           "distance": 4, "angle": 45}}"#,
        )?;
        let style = prism_project::TitleStyle::from(styled);
        assert!(style.italic && style.is_valid());
        assert_eq!(
            style.offset.map(f32::to_bits),
            [0.0, -0.5_f32].map(f32::to_bits)
        );
        assert_eq!(style.shadow.map(|shadow| shadow.softness), Some(0.0));
        Ok(())
    }
}
