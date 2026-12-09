//! Path masks (`docs/QUESTIONS.md`, "Masks", step 2): a closed shape drawn
//! with bezier points, kept as a video effect like the parametric Mask.
//! Positions are fractions of the clip's fitted picture, so the shape moves
//! with the clip's Motion.

/// Most points one path mask may have.
pub const MAX_MASK_POINTS: usize = 16;

/// Fewest points a path mask may have.
pub const MIN_MASK_POINTS: usize = 3;

/// Numbers before the points in [`super::VideoEffectKind::values`] for a
/// path mask: feather, expansion and invert.
pub const PATH_MASK_SETTINGS: usize = 3;

/// Numbers per point in [`super::VideoEffectKind::values`].
pub const MASK_POINT_VALUES: usize = 6;

/// One point of a path mask: where it is, and its two bezier handles as
/// offsets from it. Equal handles of zero make a sharp corner.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct MaskPoint {
    /// Position, 0 (left) to 1 (right); -1 to 2 reaches past the picture.
    pub x: f32,
    /// Position, 0 (top) to 1 (bottom); -1 to 2 reaches past the picture.
    pub y: f32,
    /// The handle toward the previous point, -2 to 2 from the point.
    pub in_x: f32,
    /// The handle toward the previous point, -2 to 2 from the point.
    pub in_y: f32,
    /// The handle toward the next point, -2 to 2 from the point.
    pub out_x: f32,
    /// The handle toward the next point, -2 to 2 from the point.
    pub out_y: f32,
}

impl MaskPoint {
    /// A sharp corner at (`x`, `y`).
    #[must_use]
    pub const fn corner(x: f32, y: f32) -> Self {
        Self {
            x,
            y,
            in_x: 0.0,
            in_y: 0.0,
            out_x: 0.0,
            out_y: 0.0,
        }
    }

    /// The point's six numbers, in [`super::VideoEffectKind::values`] order.
    #[must_use]
    pub const fn values(self) -> [f32; MASK_POINT_VALUES] {
        [self.x, self.y, self.in_x, self.in_y, self.out_x, self.out_y]
    }

    /// The point from its six numbers; `None` for the wrong count.
    #[must_use]
    pub fn from_values(values: &[f32]) -> Option<Self> {
        let &[x, y, in_x, in_y, out_x, out_y] = values else {
            return None;
        };
        Some(Self {
            x,
            y,
            in_x,
            in_y,
            out_x,
            out_y,
        })
    }

    /// Whether every number is finite and in range.
    #[must_use]
    pub fn is_valid(self) -> bool {
        let within =
            |value: f32, low: f32, high: f32| value.is_finite() && (low..=high).contains(&value);
        within(self.x, -1.0, 2.0)
            && within(self.y, -1.0, 2.0)
            && [self.in_x, self.in_y, self.out_x, self.out_y]
                .into_iter()
                .all(|value| within(value, -2.0, 2.0))
    }
}

/// A path's points in a fixed-size array, unused places zero.
pub type MaskPoints = [MaskPoint; MAX_MASK_POINTS];

/// `points` in a fixed-size array with the count; `None` for fewer than
/// [`MIN_MASK_POINTS`] or more than [`MAX_MASK_POINTS`].
#[must_use]
pub fn mask_points(points: &[MaskPoint]) -> Option<(MaskPoints, u8)> {
    if !(MIN_MASK_POINTS..=MAX_MASK_POINTS).contains(&points.len()) {
        return None;
    }
    let mut array = [MaskPoint::default(); MAX_MASK_POINTS];
    array[..points.len()].copy_from_slice(points);
    Some((array, u8::try_from(points.len()).ok()?))
}

impl super::VideoEffectKind {
    /// A path mask through `points` with the given edge; `None` for too few
    /// or too many points. Ranges are not checked (`is_valid` does).
    #[must_use]
    pub fn path_mask(
        points: &[MaskPoint],
        feather: f32,
        expansion: f32,
        invert: f32,
    ) -> Option<Self> {
        let (points, count) = mask_points(points)?;
        Some(Self::PathMask {
            points,
            count,
            feather,
            expansion,
            invert,
        })
    }

    /// Whether a path mask's count, settings and used points are in range
    /// and its unused points are zero.
    pub(super) fn path_mask_is_valid(
        points: &MaskPoints,
        count: u8,
        feather: f32,
        expansion: f32,
        invert: f32,
    ) -> bool {
        let within =
            |value: f32, low: f32, high: f32| value.is_finite() && (low..=high).contains(&value);
        let count = usize::from(count);
        (MIN_MASK_POINTS..=MAX_MASK_POINTS).contains(&count)
            && within(feather, 0.0, 0.5)
            && within(expansion, -0.5, 0.5)
            && within(invert, 0.0, 1.0)
            && points[..count].iter().all(|point| point.is_valid())
            && points[count..]
                .iter()
                .all(|point| *point == MaskPoint::default())
    }

    /// A path mask from its numbers as [`Self::values`] lists them: feather,
    /// expansion and invert, then six per point. `None` when the count does
    /// not make whole points.
    #[must_use]
    pub fn path_mask_from_values(values: &[f32]) -> Option<Self> {
        let (settings, numbers) = values.split_at_checked(PATH_MASK_SETTINGS)?;
        if numbers.len() % MASK_POINT_VALUES != 0 {
            return None;
        }
        let points: Vec<MaskPoint> = numbers
            .chunks(MASK_POINT_VALUES)
            .map(MaskPoint::from_values)
            .collect::<Option<_>>()?;
        Self::path_mask(&points, settings[0], settings[1], settings[2])
    }
}

/// The handle length that makes four points a circle: 4/3 · (√2 − 1).
const CIRCLE_HANDLE: f32 = 0.552_284_8;

/// The path mask the Effects browser adds: a circle a quarter of the
/// picture across, in the middle, drawn clockwise from the right.
pub const DEFAULT_PATH_POINTS: [MaskPoint; 4] = {
    let (centre, radius) = (0.5, 0.25);
    let handle = CIRCLE_HANDLE * radius;
    [
        MaskPoint {
            x: centre + radius,
            y: centre,
            in_x: 0.0,
            in_y: -handle,
            out_x: 0.0,
            out_y: handle,
        },
        MaskPoint {
            x: centre,
            y: centre + radius,
            in_x: handle,
            in_y: 0.0,
            out_x: -handle,
            out_y: 0.0,
        },
        MaskPoint {
            x: centre - radius,
            y: centre,
            in_x: 0.0,
            in_y: handle,
            out_x: 0.0,
            out_y: -handle,
        },
        MaskPoint {
            x: centre,
            y: centre - radius,
            in_x: -handle,
            in_y: 0.0,
            out_x: handle,
            out_y: 0.0,
        },
    ]
};

/// [`DEFAULT_PATH_POINTS`] in a fixed-size array.
pub const DEFAULT_MASK_POINTS: MaskPoints = {
    let mut array = [MaskPoint::corner(0.0, 0.0); MAX_MASK_POINTS];
    let mut index = 0;
    while index < DEFAULT_PATH_POINTS.len() {
        array[index] = DEFAULT_PATH_POINTS[index];
        index += 1;
    }
    array
};

/// The closed outline of `points` as straight segments, `steps` per bezier
/// curve, in picture fractions.
#[must_use]
pub fn flatten_path(points: &[MaskPoint], steps: u32) -> Vec<(f64, f64)> {
    let steps = steps.max(1);
    let mut outline = Vec::with_capacity(points.len() * steps as usize);
    for (index, from) in points.iter().enumerate() {
        let Some(to) = points.get((index + 1) % points.len()) else {
            break;
        };
        let p0 = (f64::from(from.x), f64::from(from.y));
        let p1 = (p0.0 + f64::from(from.out_x), p0.1 + f64::from(from.out_y));
        let p3 = (f64::from(to.x), f64::from(to.y));
        let p2 = (p3.0 + f64::from(to.in_x), p3.1 + f64::from(to.in_y));
        let straight = from.out_x == 0.0 && from.out_y == 0.0 && to.in_x == 0.0 && to.in_y == 0.0;
        let segments = if straight { 1 } else { steps };
        for step in 0..segments {
            let along = f64::from(step) / f64::from(segments);
            let rest = 1.0 - along;
            // The cubic bezier's weights for its four control points.
            let weights = [
                rest * rest * rest,
                3.0 * rest * rest * along,
                3.0 * rest * along * along,
                along * along * along,
            ];
            let blend = |coordinates: [f64; 4]| -> f64 {
                weights
                    .iter()
                    .zip(coordinates)
                    .map(|(weight, coordinate)| weight * coordinate)
                    .sum()
            };
            outline.push((
                blend([p0.0, p1.0, p2.0, p3.0]),
                blend([p0.1, p1.1, p2.1, p3.1]),
            ));
        }
    }
    outline
}

#[cfg(test)]
mod tests {
    use super::{
        DEFAULT_MASK_POINTS, DEFAULT_PATH_POINTS, MAX_MASK_POINTS, MaskPoint, flatten_path,
        mask_points,
    };

    #[test]
    fn the_default_path_is_a_circle() {
        let outline = flatten_path(&DEFAULT_PATH_POINTS, 16);
        assert_eq!(outline.len(), 64);
        for (x, y) in outline {
            let radius = (x - 0.5).hypot(y - 0.5);
            assert!((radius - 0.25).abs() < 0.001, "{radius}");
        }
        assert_eq!(DEFAULT_MASK_POINTS[..4], DEFAULT_PATH_POINTS);
        assert!(DEFAULT_MASK_POINTS.iter().all(|point| point.is_valid()));
    }

    #[test]
    fn a_path_mask_round_trips_through_its_values() {
        let kind = super::super::VideoEffectKind::path_mask(&DEFAULT_PATH_POINTS, 0.1, -0.05, 1.0);
        let values = kind.map(|kind| kind.values()).unwrap_or_default();
        assert_eq!(values.len(), 3 + 4 * 6);
        let back = super::super::VideoEffectKind::path_mask_from_values(&values);
        assert_eq!(back, kind);
        assert!(back.is_some_and(|kind| kind.is_valid()));
        assert!(super::super::VideoEffectKind::path_mask_from_values(&values[..10]).is_none());
        assert!(super::super::VideoEffectKind::path_mask_from_values(&values[..15]).is_none());
    }

    #[test]
    fn corners_are_straight_and_counts_are_bounded() {
        let triangle = [
            MaskPoint::corner(0.0, 0.0),
            MaskPoint::corner(1.0, 0.0),
            MaskPoint::corner(0.0, 1.0),
        ];
        assert_eq!(
            flatten_path(&triangle, 16),
            vec![(0.0, 0.0), (1.0, 0.0), (0.0, 1.0)]
        );
        assert!(mask_points(&triangle[..2]).is_none());
        assert!(mask_points(&[MaskPoint::default(); MAX_MASK_POINTS + 1]).is_none());
        let (array, count) = mask_points(&triangle).unwrap_or_default();
        assert_eq!(
            (count, array[2], array[3]),
            (3, triangle[2], MaskPoint::default())
        );
        assert!(!MaskPoint::corner(2.5, 0.0).is_valid());
        assert_eq!(
            MaskPoint::from_values(&triangle[1].values()),
            Some(triangle[1])
        );
    }
}
