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
            start: super::clipboard_dtos::time(title.start),
            duration: super::clipboard_dtos::time(title.duration),
        }
    }
}
