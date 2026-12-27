//! Protocol shape for caption styles (`docs/QUESTIONS.md`, "Caption style
//! scripting"): a sequence's style and a caption track's own style.

use super::title_dtos::{RgbaColorDto, TitleAlignmentDto};
use super::{Deserialize, RgbaColor, Serialize, TitleAlignment, Uuid};
use prism_commands::{CaptionCommand, Command};
use prism_core::SequenceId;
use prism_project::{CaptionOutline, CaptionPlacement, CaptionStyle, FontFamily};

/// Where captions sit in the picture.
#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum CaptionPlacementDto {
    /// Near the bottom (the usual place).
    Bottom,
    /// Centred vertically.
    Middle,
    /// Near the top.
    Top,
}

/// A packaged font family, by its name (`docs/QUESTIONS.md`, "Caption and
/// title fonts").
#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
pub enum FontFamilyDto {
    /// Inter, the default.
    Inter,
    /// Montserrat.
    Montserrat,
    /// Oswald.
    Oswald,
    /// Merriweather.
    Merriweather,
    /// `JetBrains Mono`.
    #[serde(rename = "JetBrains Mono")]
    JetBrainsMono,
}

impl From<FontFamily> for FontFamilyDto {
    fn from(family: FontFamily) -> Self {
        match family {
            FontFamily::Inter => Self::Inter,
            FontFamily::Montserrat => Self::Montserrat,
            FontFamily::Oswald => Self::Oswald,
            FontFamily::Merriweather => Self::Merriweather,
            FontFamily::JetBrainsMono => Self::JetBrainsMono,
        }
    }
}

impl From<FontFamilyDto> for FontFamily {
    fn from(dto: FontFamilyDto) -> Self {
        match dto {
            FontFamilyDto::Inter => Self::Inter,
            FontFamilyDto::Montserrat => Self::Montserrat,
            FontFamilyDto::Oswald => Self::Oswald,
            FontFamilyDto::Merriweather => Self::Merriweather,
            FontFamilyDto::JetBrainsMono => Self::JetBrainsMono,
        }
    }
}

/// A caption outline: colour and width as a fraction of the text size.
#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CaptionOutlineDto {
    /// Outline colour.
    pub color: RgbaColorDto,
    /// Width as a fraction of the text size, 0.01 to 0.3.
    pub width: f32,
}

/// A caption style. Every field is optional when sent: a missing one takes
/// the Standard preset's value, and `null` turns an outline, box or shadow
/// off.
#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields, default)]
pub struct CaptionStyleDto {
    /// Text height as a fraction of the picture height, 0.02 to 0.12.
    pub size: f32,
    /// Bold text.
    pub bold: bool,
    /// Italic text.
    pub italic: bool,
    /// Capital letters.
    pub all_caps: bool,
    /// Text colour.
    pub fill: RgbaColorDto,
    /// Outline, or none.
    pub outline: Option<CaptionOutlineDto>,
    /// Box behind the text, or none.
    pub background: Option<RgbaColorDto>,
    /// Drop shadow colour, or none.
    pub shadow: Option<RgbaColorDto>,
    /// Horizontal alignment.
    pub alignment: TitleAlignmentDto,
    /// Vertical placement.
    pub placement: CaptionPlacementDto,
    /// Font family.
    pub font: FontFamilyDto,
}

fn color_dto(color: RgbaColor) -> RgbaColorDto {
    RgbaColorDto {
        red: color.red,
        green: color.green,
        blue: color.blue,
        alpha: color.alpha,
    }
}

impl From<CaptionStyle> for CaptionStyleDto {
    fn from(style: CaptionStyle) -> Self {
        Self {
            size: style.size,
            bold: style.bold,
            italic: style.italic,
            all_caps: style.all_caps,
            fill: color_dto(style.fill),
            outline: style.outline.map(|outline| CaptionOutlineDto {
                color: color_dto(outline.color),
                width: outline.width,
            }),
            background: style.background.map(color_dto),
            shadow: style.shadow.map(color_dto),
            alignment: match style.alignment {
                TitleAlignment::Left => TitleAlignmentDto::Left,
                TitleAlignment::Center => TitleAlignmentDto::Center,
                TitleAlignment::Right => TitleAlignmentDto::Right,
            },
            placement: match style.placement {
                CaptionPlacement::Bottom => CaptionPlacementDto::Bottom,
                CaptionPlacement::Middle => CaptionPlacementDto::Middle,
                CaptionPlacement::Top => CaptionPlacementDto::Top,
            },
            font: style.font.into(),
        }
    }
}

impl Default for CaptionStyleDto {
    fn default() -> Self {
        CaptionStyle::STANDARD.into()
    }
}

impl From<CaptionStyleDto> for CaptionStyle {
    fn from(dto: CaptionStyleDto) -> Self {
        Self {
            size: dto.size,
            bold: dto.bold,
            italic: dto.italic,
            all_caps: dto.all_caps,
            fill: dto.fill.into(),
            outline: dto.outline.map(|outline| CaptionOutline {
                color: outline.color.into(),
                width: outline.width,
            }),
            background: dto.background.map(Into::into),
            shadow: dto.shadow.map(Into::into),
            alignment: dto.alignment.into(),
            placement: match dto.placement {
                CaptionPlacementDto::Bottom => CaptionPlacement::Bottom,
                CaptionPlacementDto::Middle => CaptionPlacement::Middle,
                CaptionPlacementDto::Top => CaptionPlacement::Top,
            },
            font: dto.font.into(),
        }
    }
}

/// `setCaptionStyle`: a sequence's caption style, or null for the
/// standard look.
#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SetCaptionStyleDto {
    /// The sequence.
    pub sequence_id: Uuid,
    /// The style, or null.
    pub style: Option<CaptionStyleDto>,
}

/// `setCaptionTrackStyle`: a caption track's own style, or null to use the
/// sequence's.
#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SetCaptionTrackStyleDto {
    /// Owning sequence.
    pub sequence_id: Uuid,
    /// Position of the track.
    pub index: usize,
    /// The style, or null.
    pub style: Option<CaptionStyleDto>,
}

impl SetCaptionStyleDto {
    pub(super) fn into_command(self) -> Command {
        Command::Caption(CaptionCommand::SetStyle {
            sequence_id: SequenceId::from_uuid(self.sequence_id),
            style: self.style.map(Into::into),
        })
    }
}

impl SetCaptionTrackStyleDto {
    pub(super) fn into_command(self) -> Command {
        Command::Caption(CaptionCommand::SetTrackStyle {
            sequence_id: SequenceId::from_uuid(self.sequence_id),
            index: self.index,
            style: self.style.map(Into::into),
        })
    }
}
