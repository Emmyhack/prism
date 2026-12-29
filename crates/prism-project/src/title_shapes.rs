//! Shapes in a title (`docs/QUESTIONS.md`, "Shapes in titles"): rectangles,
//! ellipses, lines and regular polygons drawn under the title's text, in
//! order, each placed and sized in fractions of the frame so they keep
//! their place at any resolution. A fill may be a gradient
//! (`docs/QUESTIONS.md`, "Shape graphics, polygons and gradients (#721)").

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
    /// A regular polygon of [`TitleShape::sides`] sides with a corner at
    /// the top, its corners on the ellipse that fills the box.
    Polygon,
}

impl TitleShapeKind {
    /// Every kind, in menu order.
    pub const ALL: [Self; 4] = [Self::Rectangle, Self::Ellipse, Self::Polygon, Self::Line];

    /// The stored and scripted name.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Rectangle => "rectangle",
            Self::Ellipse => "ellipse",
            Self::Line => "line",
            Self::Polygon => "polygon",
        }
    }

    /// The kind called `name` by [`Self::name`].
    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|kind| kind.name() == name)
    }
}

/// The fewest and most sides a polygon has.
pub const POLYGON_SIDES: std::ops::RangeInclusive<u8> = 3..=12;

/// A fill that blends from the shape's fill colour to [`Self::color`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TitleGradient {
    /// The colour at the far end (or the edge, for a radial gradient).
    pub color: RgbaColor,
    /// Which way a linear gradient runs, in degrees clockwise from left to
    /// right (90 runs top to bottom), -360 to 360, turning with the shape.
    /// A radial gradient ignores it.
    pub angle: f32,
    /// Whether it spreads out from the centre instead of across.
    pub radial: bool,
}

impl TitleGradient {
    /// How far (0 to 1) toward the gradient's colour the point `local`
    /// lies, `local` measured from the shape's centre in its own turned
    /// axes and `half` its half-size, both in pixels.
    #[must_use]
    pub fn amount(&self, local: [f32; 2], half: [f32; 2]) -> f32 {
        let unit = [
            local[0] / half[0].max(f32::EPSILON),
            local[1] / half[1].max(f32::EPSILON),
        ];
        let along = if self.radial {
            unit[0].hypot(unit[1])
        } else {
            let (sin, cos) = self.angle.to_radians().sin_cos();
            // Corner to corner of the box along the direction.
            let reach = cos.abs() + sin.abs();
            ((unit[0] * cos + unit[1] * sin) / reach.max(f32::EPSILON) + 1.0) * 0.5
        };
        along.clamp(0.0, 1.0)
    }

    /// The colour `amount` of the way from `from` to this gradient's.
    #[must_use]
    pub fn mix(&self, from: RgbaColor, amount: f32) -> RgbaColor {
        let blend = |a: f32, b: f32| a + (b - a) * amount;
        RgbaColor {
            red: blend(from.red, self.color.red),
            green: blend(from.green, self.color.green),
            blue: blend(from.blue, self.color.blue),
            alpha: blend(from.alpha, self.color.alpha),
        }
    }
}

/// A rectangle, ellipse, polygon or line in a title.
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
    /// A polygon's number of sides, in [`POLYGON_SIDES`]; other kinds keep
    /// 0.
    pub sides: u8,
    /// Blends the fill into a second colour; needs a fill, and lines have
    /// none.
    pub gradient: Option<TitleGradient>,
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
        sides: 0,
        gradient: None,
    };

    /// The corners of a polygon of `sides` sides with half-size `half`,
    /// about its centre, the first at the top.
    #[must_use]
    pub fn polygon_corners(sides: u8, half: [f32; 2]) -> Vec<[f32; 2]> {
        (0..sides)
            .map(|corner| {
                let angle = std::f32::consts::TAU * f32::from(corner) / f32::from(sides)
                    - std::f32::consts::FRAC_PI_2;
                [half[0] * angle.cos(), half[1] * angle.sin()]
            })
            .collect()
    }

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
            && if self.kind == TitleShapeKind::Polygon {
                POLYGON_SIDES.contains(&self.sides)
            } else {
                self.sides == 0
            }
            && self.gradient.is_none_or(|gradient| {
                self.fill.is_some()
                    && self.kind != TitleShapeKind::Line
                    && gradient.color.is_valid()
                    && within(gradient.angle, -360.0, 360.0)
            })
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
        for kind in TitleShapeKind::ALL {
            assert_eq!(TitleShapeKind::from_name(kind.name()), Some(kind));
        }
        let hexagon = TitleShape {
            kind: TitleShapeKind::Polygon,
            sides: 6,
            ..TitleShape::BAR
        };
        assert!(hexagon.is_valid());
        for sides in [0, 2, 13] {
            assert!(!TitleShape { sides, ..hexagon }.is_valid(), "{sides} sides");
        }
        assert!(
            !TitleShape {
                sides: 5,
                ..TitleShape::BAR
            }
            .is_valid(),
            "only polygons have sides"
        );
        assert_eq!(TitleShapeKind::from_name("star"), None);
    }

    #[test]
    fn gradients_blend_across_or_out_from_the_centre() {
        let white = RgbaColor {
            red: 1.0,
            green: 1.0,
            blue: 1.0,
            alpha: 1.0,
        };
        let gradient = TitleGradient {
            color: RgbaColor {
                red: 0.0,
                green: 0.0,
                blue: 0.0,
                alpha: 1.0,
            },
            angle: 0.0,
            radial: false,
        };
        let half = [100.0, 50.0];
        assert!(
            (gradient.amount([-100.0, 0.0], half)).abs() < 1e-5,
            "left is the fill"
        );
        assert!((gradient.amount([100.0, 0.0], half) - 1.0).abs() < 1e-5);
        assert!((gradient.amount([0.0, 40.0], half) - 0.5).abs() < 1e-5);
        let down = TitleGradient {
            angle: 90.0,
            ..gradient
        };
        assert!(
            (down.amount([0.0, -50.0], half)).abs() < 1e-5,
            "top is the fill"
        );
        assert!((down.amount([0.0, 50.0], half) - 1.0).abs() < 1e-5);
        let radial = TitleGradient {
            radial: true,
            ..gradient
        };
        assert!(radial.amount([0.0, 0.0], half).abs() < 1e-5);
        assert!((radial.amount([0.0, 50.0], half) - 1.0).abs() < 1e-5);
        assert!((gradient.mix(white, 0.25).red - 0.75).abs() < 1e-5);

        let shaded = TitleShape {
            gradient: Some(gradient),
            ..TitleShape::BAR
        };
        assert!(shaded.is_valid());
        assert!(
            !TitleShape {
                fill: None,
                stroke: Some(TitleStroke {
                    color: white,
                    width: 2.0
                }),
                ..shaded
            }
            .is_valid(),
            "a gradient needs a fill"
        );
        assert!(
            !TitleShape {
                gradient: Some(TitleGradient {
                    angle: f32::NAN,
                    ..gradient
                }),
                ..shaded
            }
            .is_valid()
        );

        let corners = TitleShape::polygon_corners(4, [10.0, 20.0]);
        assert!(
            (corners[0][1] + 20.0).abs() < 1e-4,
            "the first corner is at the top"
        );
        assert!((corners[1][0] - 10.0).abs() < 1e-4);
    }
}
