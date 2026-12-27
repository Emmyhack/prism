//! Caption styles (`docs/QUESTIONS.md`, "Caption styles"): how a
//! sequence's captions look, kept with the sequence so Program preview,
//! burn-in export and every editor of the project agree. Sizes and widths
//! are relative to the frame and the text, so a style looks the same at
//! any resolution. A sequence without one uses [`CaptionStyle::STANDARD`].

use super::{FontFamily, Project, ProjectError, ProjectValidationError, RgbaColor, TitleAlignment};
use prism_core::SequenceId;
use std::collections::BTreeMap;

/// Where captions sit in the title-safe area.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum CaptionPlacement {
    /// Along the bottom, the usual place.
    #[default]
    Bottom,
    /// Centred top to bottom.
    Middle,
    /// Along the top, clear of lower thirds.
    Top,
}

/// An outline around the letters.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CaptionOutline {
    /// The outline's colour and opacity.
    pub color: RgbaColor,
    /// Its width as a share of the text height, 0.01 to 0.3.
    pub width: f32,
}

/// How a sequence's captions look.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CaptionStyle {
    /// Text height as a share of the frame height, 0.02 to 0.12.
    pub size: f32,
    /// Bold letters.
    pub bold: bool,
    /// Slanted letters.
    pub italic: bool,
    /// Every letter as a capital.
    pub all_caps: bool,
    /// The letters' colour.
    pub fill: RgbaColor,
    /// An optional outline.
    pub outline: Option<CaptionOutline>,
    /// An optional box behind the text.
    pub background: Option<RgbaColor>,
    /// An optional soft shadow below and right of the letters.
    pub shadow: Option<RgbaColor>,
    /// Left, centre or right within the title-safe area.
    pub alignment: TitleAlignment,
    /// Bottom, middle or top of the title-safe area.
    pub placement: CaptionPlacement,
    /// The packaged font family the letters are drawn in.
    pub font: FontFamily,
}

const WHITE: RgbaColor = RgbaColor {
    red: 1.0,
    green: 1.0,
    blue: 1.0,
    alpha: 1.0,
};

const fn black(alpha: f32) -> RgbaColor {
    RgbaColor {
        red: 0.0,
        green: 0.0,
        blue: 0.0,
        alpha,
    }
}

impl CaptionStyle {
    /// White bold text on a translucent black box along the bottom: how
    /// captions have always looked.
    pub const STANDARD: Self = Self {
        size: 0.05,
        bold: true,
        italic: false,
        all_caps: false,
        fill: WHITE,
        outline: None,
        background: Some(black(0.6)),
        shadow: None,
        alignment: TitleAlignment::Center,
        placement: CaptionPlacement::Bottom,
        font: FontFamily::Inter,
    };

    /// The built-in styles, by name, offered in the Captions panel.
    pub const PRESETS: [(&'static str, Self); 4] = [
        ("Standard", Self::STANDARD),
        (
            "Broadcast",
            Self {
                size: 0.045,
                bold: false,
                background: Some(black(0.85)),
                ..Self::STANDARD
            },
        ),
        (
            "Outline",
            Self {
                outline: Some(CaptionOutline {
                    color: black(1.0),
                    width: 0.12,
                }),
                background: None,
                shadow: Some(black(0.6)),
                ..Self::STANDARD
            },
        ),
        (
            "Social",
            Self {
                size: 0.08,
                all_caps: true,
                fill: RgbaColor {
                    red: 1.0,
                    green: 0.86,
                    blue: 0.2,
                    alpha: 1.0,
                },
                outline: Some(CaptionOutline {
                    color: black(1.0),
                    width: 0.16,
                }),
                background: None,
                placement: CaptionPlacement::Middle,
                ..Self::STANDARD
            },
        ),
    ];

    /// Whether every setting is finite and in range.
    #[must_use]
    pub fn is_valid(&self) -> bool {
        let within =
            |value: f32, low: f32, high: f32| value.is_finite() && (low..=high).contains(&value);
        within(self.size, 0.02, 0.12)
            && self.fill.is_valid()
            && self
                .outline
                .is_none_or(|outline| outline.color.is_valid() && within(outline.width, 0.01, 0.3))
            && self.background.is_none_or(RgbaColor::is_valid)
            && self.shadow.is_none_or(RgbaColor::is_valid)
    }
}

impl Default for CaptionStyle {
    fn default() -> Self {
        Self::STANDARD
    }
}

impl Project {
    /// The style set on a sequence's captions, if any.
    #[must_use]
    pub fn caption_style(&self, sequence_id: SequenceId) -> Option<CaptionStyle> {
        self.caption_styles.get(&sequence_id).copied()
    }

    /// Every sequence's caption style, for persistence.
    #[must_use]
    pub const fn caption_styles(&self) -> &BTreeMap<SequenceId, CaptionStyle> {
        &self.caption_styles
    }

    /// Sets or clears a sequence's caption style. Commands validate first.
    pub fn set_caption_style(&mut self, sequence_id: SequenceId, style: Option<CaptionStyle>) {
        match style {
            Some(style) => self.caption_styles.insert(sequence_id, style),
            None => self.caption_styles.remove(&sequence_id),
        };
    }

    pub(super) fn validate_caption_styles(&self) -> Result<(), ProjectError> {
        for (sequence_id, style) in &self.caption_styles {
            let reason = if !self.sequences.contains_key(sequence_id) {
                "a caption style references a missing sequence"
            } else if !style.is_valid() {
                "a caption style is out of range"
            } else {
                continue;
            };
            return Err(ProjectValidationError::InvalidCaption { reason }.into());
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn presets_are_valid_and_ranges_are_checked() {
        assert!(
            CaptionStyle::PRESETS
                .iter()
                .all(|(_, style)| style.is_valid())
        );
        assert_eq!(CaptionStyle::default(), CaptionStyle::STANDARD);
        let tiny = CaptionStyle {
            size: 0.01,
            ..CaptionStyle::STANDARD
        };
        assert!(!tiny.is_valid());
        let thick = CaptionStyle {
            outline: Some(CaptionOutline {
                color: black(1.0),
                width: 0.5,
            }),
            ..CaptionStyle::STANDARD
        };
        assert!(!thick.is_valid());
    }
}
