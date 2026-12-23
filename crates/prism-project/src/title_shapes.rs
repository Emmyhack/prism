//! Shapes in a title (`docs/QUESTIONS.md`, "Shapes in titles"): rectangles,
//! ellipses and lines drawn under the title's text, in order, each placed
//! and sized in fractions of the frame so they keep their place at any
//! resolution.

use super::{RgbaColor, TitleStroke};

/// The most shapes one title holds.
pub const MAX_TITLE_SHAPES: usize = 8;

/// A shape's outline.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TitleShapeKind {
    /// A rectangle, with optionally rounded corners.
    Rectangle,
    /// An ellipse filling the shape's box.
    Ellipse,
    /// A straight line across the box's width through its centre, drawn
    /// with the shape's stroke; the box's height and any fill are unused.
    Line,
}

impl TitleShapeKind {
    /// The stored and scripted name.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Rectangle => "rectangle",
            Self::Ellipse => "ellipse",
            Self::Line => "line",
        }
    }

    /// The kind called `name` by [`Self::name`].
    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        [Self::Rectangle, Self::Ellipse, Self::Line]
            .into_iter()
            .find(|kind| kind.name() == name)
    }
}

/// A rectangle, ellipse or line in a title.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TitleShape {
    /// Its outline.
    pub kind: TitleShapeKind,
    /// The centre, in fractions of the frame from its top left, each -0.5
    /// to 1.5 (so a shape may sit partly off frame).
    pub center: [f32; 2],
    /// Width and height, in fractions of the frame's, each above 0 and up
    /// to 2.
    pub size: [f32; 2],
    /// Turned clockwise about its centre, in degrees, -360 to 360.
    pub rotation: f32,
    /// A rectangle's corner radius as a fraction of its shorter side, 0 to
    /// 0.5 (0.5 makes the short ends round). Ellipses ignore it.
    pub corner_radius: f32,
    /// The inside colour; none leaves it empty.
    pub fill: Option<RgbaColor>,
    /// A line just inside the edge, its width in output pixels up to 200.
    pub stroke: Option<TitleStroke>,
    /// Opacity of the whole shape, fill and stroke together, 0 to 1.
    pub opacity: f32,
}

impl TitleShape {
    /// A white bar across the lower third, a usual place for one.
    pub const BAR: Self = Self {
        kind: TitleShapeKind::Rectangle,
        center: [0.5, 0.82],
        size: [0.6, 0.12],
        rotation: 0.0,
        corner_radius: 0.0,
        fill: Some(RgbaColor {
            red: 1.0,
            green: 1.0,
            blue: 1.0,
            alpha: 1.0,
        }),
        stroke: None,
        opacity: 1.0,
    };

    /// Whether every setting is finite and in range, and the shape draws
    /// something (a fill, a stroke or both; a line needs its stroke).
    #[must_use]
    pub fn is_valid(&self) -> bool {
        let within =
            |value: f32, low: f32, high: f32| value.is_finite() && (low..=high).contains(&value);
        self.center.iter().all(|&value| within(value, -0.5, 1.5))
            && self
                .size
                .iter()
                .all(|&value| within(value, 0.0, 2.0) && value > 0.0)
            && within(self.rotation, -360.0, 360.0)
            && within(self.corner_radius, 0.0, 0.5)
            && within(self.opacity, 0.0, 1.0)
            && (self.fill.is_some() || self.stroke.is_some())
            && (self.kind != TitleShapeKind::Line || self.stroke.is_some())
            && self.fill.is_none_or(RgbaColor::is_valid)
            && self.stroke.is_none_or(|stroke| {
                stroke.color.is_valid() && within(stroke.width, 0.0, 200.0) && stroke.width > 0.0
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shapes_check_their_ranges_and_names() {
        assert!(TitleShape::BAR.is_valid());
        for broken in [
            TitleShape {
                size: [0.0, 0.1],
                ..TitleShape::BAR
            },
            TitleShape {
                center: [2.0, 0.5],
                ..TitleShape::BAR
            },
            TitleShape {
                corner_radius: 0.8,
                ..TitleShape::BAR
            },
            TitleShape {
                rotation: f32::NAN,
                ..TitleShape::BAR
            },
            TitleShape {
                fill: None,
                ..TitleShape::BAR
            },
        ] {
            assert!(!broken.is_valid(), "{broken:?}");
        }
        let outlined = TitleShape {
            kind: TitleShapeKind::Ellipse,
            fill: None,
            stroke: Some(TitleStroke {
                color: RgbaColor {
                    red: 1.0,
                    green: 0.0,
                    blue: 0.0,
                    alpha: 1.0,
                },
                width: 4.0,
            }),
            ..TitleShape::BAR
        };
        assert!(outlined.is_valid());
        assert!(
            !TitleShape {
                kind: TitleShapeKind::Line,
                ..TitleShape::BAR
            }
            .is_valid(),
            "a line needs a stroke"
        );
        assert!(
            !TitleShape {
                opacity: 1.5,
                ..TitleShape::BAR
            }
            .is_valid()
        );
        for kind in [
            TitleShapeKind::Rectangle,
            TitleShapeKind::Ellipse,
            TitleShapeKind::Line,
        ] {
            assert_eq!(TitleShapeKind::from_name(kind.name()), Some(kind));
        }
        assert_eq!(TitleShapeKind::from_name("star"), None);
    }
}
