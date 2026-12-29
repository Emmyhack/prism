//! Title text styles beyond the basics (`docs/QUESTIONS.md`, "Title text
//! styles and layers"): italic, capitals, underline, letter and line
//! spacing, a drop shadow, and an offset that places the title as a layer.
//! Kept beside the titles by ID, like clip effects, so a title without one
//! looks as it always did. The style also holds the title's shapes
//! (`title_shapes`), drawn under its text, and its animation
//! (`title_animation`).

use super::{
    MAX_TITLE_SHAPES, Project, ProjectError, ProjectValidationError, RgbaColor, TitleAnimation,
    TitleShape,
};
use prism_core::TitleId;
use prism_timeline::RationalTime;
use std::collections::{BTreeMap, BTreeSet};

/// A shadow cast by a title's letters.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TitleShadow {
    /// The shadow's colour and opacity.
    pub color: RgbaColor,
    /// How far the shadow falls, in output pixels, 0 to 200.
    pub distance: f32,
    /// The direction it falls, in degrees clockwise from right, 0 to 360.
    pub angle: f32,
    /// How soft its edge is, in output pixels, 0 to 50.
    pub softness: f32,
}

/// How a title's text is styled and placed, and the shapes under it.
#[derive(Clone, Debug, PartialEq)]
pub struct TitleStyle {
    /// Slanted letters.
    pub italic: bool,
    /// Every letter as a capital.
    pub all_caps: bool,
    /// A line under each line of text.
    pub underline: bool,
    /// Extra space between letters, in ems, -0.2 to 1.
    pub tracking: f32,
    /// Line height as a multiple of the font's, 0.5 to 3.
    pub leading: f32,
    /// Where the title sits, moved from its usual place at the bottom of
    /// the title-safe area, in fractions of the frame, each -1 to 1.
    pub offset: [f32; 2],
    /// An optional drop shadow.
    pub shadow: Option<TitleShadow>,
    /// Rectangles and ellipses drawn under the text, first at the back;
    /// at most [`MAX_TITLE_SHAPES`].
    pub shapes: Vec<TitleShape>,
    /// How the title moves in, out and across the frame.
    pub animation: TitleAnimation,
    /// Free keyframes of its position, scale and opacity (#714), in
    /// property then time order, on top of `animation`.
    pub keyframes: Vec<crate::TitleKeyframe>,
}

impl TitleStyle {
    /// Plain text where titles always sat.
    pub const DEFAULT: Self = Self {
        italic: false,
        all_caps: false,
        underline: false,
        tracking: 0.0,
        leading: 1.0,
        offset: [0.0, 0.0],
        shadow: None,
        shapes: Vec::new(),
        animation: TitleAnimation::NONE,
        keyframes: Vec::new(),
    };

    /// Whether the title changes over time: moves, a roll or crawl, or
    /// keyframes.
    #[must_use]
    pub fn is_animated(&self) -> bool {
        self.animation.is_animated() || !self.keyframes.is_empty()
    }

    /// How a title starting at `start` and lasting `duration` looks at
    /// `time`: its moves, with its keyframed position added and its
    /// keyframed scale and opacity multiplied in.
    #[must_use]
    pub fn state_at(
        &self,
        start: RationalTime,
        duration: RationalTime,
        time: RationalTime,
    ) -> crate::TitleAnimationState {
        let mut state = self.animation.state_at(start, duration, time);
        if self.keyframes.is_empty() {
            return state;
        }
        let local = time
            .checked_sub(start)
            .unwrap_or(RationalTime::ZERO)
            .max(RationalTime::ZERO)
            .min(duration);
        let value = |property| crate::title_keyframes::value_at(&self.keyframes, property, local);
        state.slide[0] += value(crate::TitleProperty::PositionX);
        state.slide[1] += value(crate::TitleProperty::PositionY);
        state.scale *= value(crate::TitleProperty::Scale);
        state.opacity = (state.opacity * value(crate::TitleProperty::Opacity)).clamp(0.0, 1.0);
        state
    }

    /// Whether every setting is finite and in range.
    #[must_use]
    pub fn is_valid(&self) -> bool {
        let within =
            |value: f32, low: f32, high: f32| value.is_finite() && (low..=high).contains(&value);
        within(self.tracking, -0.2, 1.0)
            && within(self.leading, 0.5, 3.0)
            && self.offset.iter().all(|&value| within(value, -1.0, 1.0))
            && self.shadow.is_none_or(|shadow| {
                shadow.color.is_valid()
                    && within(shadow.distance, 0.0, 200.0)
                    && within(shadow.angle, 0.0, 360.0)
                    && within(shadow.softness, 0.0, 50.0)
            })
            && self.shapes.len() <= MAX_TITLE_SHAPES
            && self.shapes.iter().all(TitleShape::is_valid)
            && self.animation.is_valid()
            && crate::title_keyframes::keyframes_valid(&self.keyframes)
    }

    /// The text as drawn: in capitals when `all_caps` is set.
    #[must_use]
    pub fn shown_text(&self, text: &str) -> String {
        if self.all_caps {
            text.to_uppercase()
        } else {
            text.to_owned()
        }
    }
}

impl Default for TitleStyle {
    fn default() -> Self {
        Self::DEFAULT
    }
}

impl Project {
    /// A title's style; the default when none is set.
    #[must_use]
    pub fn title_style(&self, title_id: TitleId) -> TitleStyle {
        self.title_styles
            .get(&title_id)
            .cloned()
            .unwrap_or_default()
    }

    /// Every title with a style other than the default.
    #[must_use]
    pub const fn title_styles(&self) -> &BTreeMap<TitleId, TitleStyle> {
        &self.title_styles
    }

    /// Sets a title's style; the default removes it. Commands validate first.
    pub fn set_title_style(&mut self, title_id: TitleId, style: TitleStyle) {
        if style == TitleStyle::DEFAULT {
            self.title_styles.remove(&title_id);
        } else {
            self.title_styles.insert(title_id, style);
        }
    }

    /// Drops styles of titles no sequence has any longer.
    pub fn retain_live_title_styles(&mut self) {
        let live: BTreeSet<TitleId> = self
            .sequences
            .values()
            .flat_map(|sequence| &sequence.titles)
            .map(|title| title.id)
            .collect();
        self.title_styles
            .retain(|title_id, _| live.contains(title_id));
    }

    pub(super) fn validate_title_styles(&self) -> Result<(), ProjectError> {
        let live: BTreeSet<TitleId> = self
            .sequences
            .values()
            .flat_map(|sequence| &sequence.titles)
            .map(|title| title.id)
            .collect();
        // A title without text is a shape graphic: it needs shapes.
        for title in self
            .sequences
            .values()
            .flat_map(|sequence| &sequence.titles)
        {
            if !title.has_text()
                && self
                    .title_styles
                    .get(&title.id)
                    .is_none_or(|style| style.shapes.is_empty())
            {
                return Err(ProjectValidationError::InvalidTitle {
                    title_id: title.id.as_uuid().to_string(),
                }
                .into());
            }
        }
        for (title_id, style) in &self.title_styles {
            if !live.contains(title_id) || !style.is_valid() {
                return Err(ProjectValidationError::InvalidClipEffects {
                    reason: "a title style references a missing title or is out of range",
                }
                .into());
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn styles_check_their_ranges() {
        assert!(TitleStyle::DEFAULT.is_valid());
        let shadow = TitleShadow {
            color: RgbaColor {
                red: 0.0,
                green: 0.0,
                blue: 0.0,
                alpha: 0.6,
            },
            distance: 6.0,
            angle: 45.0,
            softness: 4.0,
        };
        let styled = TitleStyle {
            italic: true,
            tracking: 0.1,
            leading: 1.4,
            offset: [0.0, -0.4],
            shadow: Some(shadow),
            ..TitleStyle::DEFAULT
        };
        assert!(styled.is_valid());
        assert!(
            !TitleStyle {
                leading: 0.1,
                ..styled.clone()
            }
            .is_valid()
        );
        assert!(
            !TitleStyle {
                shadow: Some(TitleShadow {
                    angle: 400.0,
                    ..shadow
                }),
                ..styled.clone()
            }
            .is_valid()
        );
        let mut crowded = styled;
        crowded.shapes = vec![crate::TitleShape::BAR; MAX_TITLE_SHAPES];
        assert!(crowded.is_valid());
        crowded.shapes.push(crate::TitleShape::BAR);
        assert!(!crowded.is_valid(), "too many shapes");
        let caps = TitleStyle {
            all_caps: true,
            ..TitleStyle::DEFAULT
        };
        assert_eq!(caps.shown_text("Hello, ça va"), "HELLO, ÇA VA");
    }
}
