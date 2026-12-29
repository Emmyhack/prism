//! Timed text overlays owned by a sequence.

use prism_core::TitleId;
use prism_timeline::RationalTime;

/// Horizontal text alignment within the output frame.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TitleAlignment {
    /// Align text to the left edge.
    Left,
    /// Center text horizontally.
    Center,
    /// Align text to the right edge.
    Right,
}

/// Supported title font weights.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TitleFontWeight {
    /// Regular font face.
    Regular,
    /// Bold font face.
    Bold,
}

/// Normalized, non-premultiplied RGBA color.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RgbaColor {
    /// Red channel.
    pub red: f32,
    /// Green channel.
    pub green: f32,
    /// Blue channel.
    pub blue: f32,
    /// Alpha channel.
    pub alpha: f32,
}

impl RgbaColor {
    /// Returns whether all channels are finite and normalized.
    #[must_use]
    pub fn is_valid(self) -> bool {
        [self.red, self.green, self.blue, self.alpha]
            .into_iter()
            .all(|channel| channel.is_finite() && (0.0..=1.0).contains(&channel))
    }
}

/// Simple outline rendered around title glyphs.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TitleStroke {
    /// Outline color.
    pub color: RgbaColor,
    /// Outline width in output pixels.
    pub width: f32,
}

/// A timed text overlay owned by a sequence.
#[derive(Clone, Debug, PartialEq)]
pub struct Title {
    /// Stable title identifier.
    pub id: TitleId,
    /// Text displayed by the title.
    pub text: String,
    /// Font family requested at render time.
    pub font_family: String,
    /// Font size in output pixels.
    pub font_size: f32,
    /// Font weight.
    pub font_weight: TitleFontWeight,
    /// Horizontal alignment.
    pub alignment: TitleAlignment,
    /// Glyph fill color.
    pub fill: RgbaColor,
    /// Optional glyph outline.
    pub stroke: Option<TitleStroke>,
    /// Optional full text-box background color.
    pub background: Option<RgbaColor>,
    /// Exact start in sequence time.
    pub start: RationalTime,
    /// Exact visible duration.
    pub duration: RationalTime,
}

impl Title {
    /// Whether the title shows any text; a shape graphic shows none.
    #[must_use]
    pub fn has_text(&self) -> bool {
        !self.text.trim().is_empty()
    }

    /// Returns whether timing, typography, and colors are renderable. The
    /// text may be blank only in a shape graphic, which the project checks
    /// against the title's style (`docs/QUESTIONS.md`, "Shape graphics,
    /// polygons and gradients (#721)").
    #[must_use]
    pub fn is_valid(&self) -> bool {
        !self.font_family.trim().is_empty()
            && self.font_size.is_finite()
            && self.font_size > 0.0
            && self.start.is_non_negative()
            && self.duration.is_positive()
            && self.fill.is_valid()
            && self.stroke.is_none_or(|stroke| {
                stroke.color.is_valid() && stroke.width.is_finite() && stroke.width > 0.0
            })
            && self.background.is_none_or(RgbaColor::is_valid)
    }
}
