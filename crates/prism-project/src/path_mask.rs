//! Path masks (`docs/QUESTIONS.md`, "Masks", step 2): a closed shape drawn
//! with bezier points, kept as a video effect like the parametric Mask.
//! Positions are fractions of the clip's fitted picture, so the shape moves
//! with the clip's Motion.
//!
//! One path mask may hold several shapes (step 10): its points are split
//! into runs of at least [`MIN_MASK_POINTS`], each a closed shape that adds
//! to, cuts from or intersects the shapes before it ([`MaskShapes`]). The
//! split is structure, like the number of points, so it is not among the
//! keyframeable values.
//!
//! Each point may soften the edge further (`docs/QUESTIONS.md`,
//! "Compositing (#505)"): its feather adds to the mask's own, blended
//! along the edge to the next point's. The point feathers come after every
//! point's six numbers in [`super::VideoEffectKind::values`], so settings
//! keyframed by index before they existed keep their meaning.

/// Most points one path mask may have.
pub const MAX_MASK_POINTS: usize = 16;

/// Fewest points a path mask may have.
pub const MIN_MASK_POINTS: usize = 3;

/// Most shapes one path mask may hold.
pub const MAX_MASK_SHAPES: usize = 4;

/// How a shape combines with the shapes before it in a path mask.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum ShapeMode {
    /// Keeps what is inside this shape too.
    #[default]
    Add,
    /// Cuts this shape out of what is kept.
    Subtract,
    /// Keeps only what is inside this shape as well.
    Intersect,
}

impl ShapeMode {
    /// Every mode, in menu order.
    pub const ALL: [Self; 3] = [Self::Add, Self::Subtract, Self::Intersect];

    /// The mode's stored and scripted name.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Add => "add",
            Self::Subtract => "subtract",
            Self::Intersect => "intersect",
        }
    }

    /// The mode named `name`.
    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|mode| mode.name() == name)
    }

    /// `kept` (0 to 1) combined with a shape covering `shape` here.
    #[must_use]
    pub fn combine(self, kept: f64, shape: f64) -> f64 {
        match self {
            Self::Add => kept.max(shape),
            Self::Subtract => kept.min(1.0 - shape),
            Self::Intersect => kept.min(shape),
        }
    }
}

/// How a path mask's points form shapes: how many points each shape has,
/// in order, and how each combines with those before it. Unused places are
/// 0 and [`ShapeMode::Add`]; the first shape is always Add.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct MaskShapes {
    sizes: [u8; MAX_MASK_SHAPES],
    modes: [ShapeMode; MAX_MASK_SHAPES],
}

impl MaskShapes {
    /// All of a path's `count` points as one shape.
    #[must_use]
    pub const fn one(count: u8) -> Self {
        let mut sizes = [0; MAX_MASK_SHAPES];
        sizes[0] = count;
        Self {
            sizes,
            modes: [ShapeMode::Add; MAX_MASK_SHAPES],
        }
    }

    /// Shapes of the given sizes and modes, in order; `None` for none, too
    /// many, one of fewer than [`MIN_MASK_POINTS`], more than
    /// [`MAX_MASK_POINTS`] points in all, or a first shape that is not Add.
    #[must_use]
    pub fn new(shapes: &[(usize, ShapeMode)]) -> Option<Self> {
        let total: usize = shapes.iter().map(|(size, _)| size).sum();
        if shapes.is_empty()
            || shapes.len() > MAX_MASK_SHAPES
            || total > MAX_MASK_POINTS
            || shapes
                .first()
                .is_some_and(|(_, mode)| *mode != ShapeMode::Add)
            || shapes.iter().any(|(size, _)| *size < MIN_MASK_POINTS)
        {
            return None;
        }
        let mut sizes = [0; MAX_MASK_SHAPES];
        let mut modes = [ShapeMode::Add; MAX_MASK_SHAPES];
        for (index, (size, mode)) in shapes.iter().enumerate() {
            sizes[index] = u8::try_from(*size).ok()?;
            modes[index] = *mode;
        }
        Some(Self { sizes, modes })
    }

    /// How many shapes there are.
    #[must_use]
    pub fn len(&self) -> usize {
        self.sizes.iter().take_while(|size| **size > 0).count()
    }

    /// Whether there are no shapes, which no valid mask has.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// How many points the shapes have in all.
    #[must_use]
    pub fn points(&self) -> usize {
        self.sizes.iter().map(|size| usize::from(*size)).sum()
    }

    /// Each shape's points, as a range of the path's points, and its mode.
    #[must_use]
    pub fn shapes(&self) -> Vec<(std::ops::Range<usize>, ShapeMode)> {
        let mut start = 0;
        self.sizes
            .iter()
            .zip(self.modes)
            .take(self.len())
            .map(|(size, mode)| {
                let range = start..start + usize::from(*size);
                start = range.end;
                (range, mode)
            })
            .collect()
    }

    /// Whether the shapes fit a path of `count` points: each has at least
    /// [`MIN_MASK_POINTS`], they use every point, the first is Add, and the
    /// unused places are empty.
    #[must_use]
    pub fn fits(&self, count: u8) -> bool {
        let used = self.len();
        used > 0
            && self.points() == usize::from(count)
            && self.modes[0] == ShapeMode::Add
            && self.sizes[..used]
                .iter()
                .all(|size| usize::from(*size) >= MIN_MASK_POINTS)
            && self.sizes[used..].iter().all(|size| *size == 0)
            && self.modes[used..]
                .iter()
                .all(|mode| *mode == ShapeMode::Add)
    }
}

impl Default for MaskShapes {
    fn default() -> Self {
        Self::one(0)
    }
}

/// Numbers before the points in [`super::VideoEffectKind::values`] for a
/// path mask: feather, expansion and invert.
pub const PATH_MASK_SETTINGS: usize = 3;

/// Numbers per point in [`super::VideoEffectKind::values`], before the
/// point feathers: position and handles.
pub const MASK_POINT_VALUES: usize = 6;

/// Most feather one point may add to the mask's own, in picture fractions.
pub const MAX_POINT_FEATHER: f32 = 0.5;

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
    /// Feather added to the mask's own at this point, 0 to
    /// [`MAX_POINT_FEATHER`] picture; between points it blends along the
    /// edge.
    pub feather: f32,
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
            feather: 0.0,
        }
    }

    /// The point's six numbers, in [`super::VideoEffectKind::values`] order.
    #[must_use]
    pub const fn values(self) -> [f32; MASK_POINT_VALUES] {
        [self.x, self.y, self.in_x, self.in_y, self.out_x, self.out_y]
    }

    /// The point from its six numbers, with no feather of its own; `None`
    /// for the wrong count.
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
            feather: 0.0,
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
            && within(self.feather, 0.0, MAX_POINT_FEATHER)
    }
}

/// A path mask's numbers in [`super::VideoEffectKind::values`] order:
/// `settings` (feather, expansion, invert), each point's six numbers, then
/// each point's feather.
#[must_use]
pub fn path_mask_values(settings: &[f32], points: &[MaskPoint]) -> Vec<f32> {
    settings
        .iter()
        .copied()
        .chain(points.iter().flat_map(|point| point.values()))
        .chain(points.iter().map(|point| point.feather))
        .collect()
}

/// The points from a path mask's numbers after its settings: six per
/// point, then a feather per point. `None` when they do not make whole
/// points.
#[must_use]
pub fn points_from_values(numbers: &[f32]) -> Option<Vec<MaskPoint>> {
    if !numbers.len().is_multiple_of(MASK_POINT_VALUES + 1) {
        return None;
    }
    let count = numbers.len() / (MASK_POINT_VALUES + 1);
    let (geometry, feathers) = numbers.split_at(count * MASK_POINT_VALUES);
    geometry
        .chunks(MASK_POINT_VALUES)
        .zip(feathers)
        .map(|(values, &feather)| {
            MaskPoint::from_values(values).map(|point| MaskPoint { feather, ..point })
        })
        .collect()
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
            shapes: MaskShapes::one(count),
        })
    }

    /// A path mask of several shapes through `points`, split by `shapes`;
    /// `None` when the shapes do not fit the points.
    #[must_use]
    pub fn path_mask_with_shapes(
        points: &[MaskPoint],
        shapes: MaskShapes,
        (feather, expansion, invert): (f32, f32, f32),
    ) -> Option<Self> {
        let (points, count) = mask_points(points)?;
        shapes.fits(count).then_some(Self::PathMask {
            points,
            count,
            feather,
            expansion,
            invert,
            shapes,
        })
    }

    /// Whether a path mask's count, settings and used points are in range
    /// and its unused points are zero.
    pub(super) fn path_mask_is_valid(
        points: &MaskPoints,
        count: u8,
        shapes: MaskShapes,
        (feather, expansion, invert): (f32, f32, f32),
    ) -> bool {
        let within =
            |value: f32, low: f32, high: f32| value.is_finite() && (low..=high).contains(&value);
        let count = usize::from(count);
        (MIN_MASK_POINTS..=MAX_MASK_POINTS).contains(&count)
            && u8::try_from(count).is_ok_and(|count| shapes.fits(count))
            && within(feather, 0.0, 0.5)
            && within(expansion, -0.5, 0.5)
            && within(invert, 0.0, 1.0)
            && points[..count].iter().all(|point| point.is_valid())
            && points[count..]
                .iter()
                .all(|point| *point == MaskPoint::default())
    }

    /// A one-shape path mask from its numbers as [`Self::values`] lists
    /// them: feather, expansion and invert, then six per point, then a
    /// feather per point. `None` when the count does not make whole points.
    #[must_use]
    pub fn path_mask_from_values(values: &[f32]) -> Option<Self> {
        let (settings, numbers) = values.split_at_checked(PATH_MASK_SETTINGS)?;
        let points = points_from_values(numbers)?;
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
            feather: 0.0,
        },
        MaskPoint {
            x: centre,
            y: centre + radius,
            in_x: handle,
            in_y: 0.0,
            out_x: -handle,
            out_y: 0.0,
            feather: 0.0,
        },
        MaskPoint {
            x: centre - radius,
            y: centre,
            in_x: 0.0,
            in_y: handle,
            out_x: 0.0,
            out_y: -handle,
            feather: 0.0,
        },
        MaskPoint {
            x: centre,
            y: centre - radius,
            in_x: -handle,
            in_y: 0.0,
            out_x: handle,
            out_y: 0.0,
            feather: 0.0,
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
    flatten_feathered_path(points, steps)
        .into_iter()
        .map(|(x, y, _)| (x, y))
        .collect()
}

/// As [`flatten_path`], each corner of the outline with its point feather,
/// blended linearly along each curve from one point's to the next's.
#[must_use]
pub fn flatten_feathered_path(points: &[MaskPoint], steps: u32) -> Vec<(f64, f64, f64)> {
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
                f64::from(from.feather) * rest + f64::from(to.feather) * along,
            ));
        }
    }
    outline
}

#[cfg(test)]
mod tests {
    use super::{
        DEFAULT_MASK_POINTS, DEFAULT_PATH_POINTS, MAX_MASK_POINTS, MaskPoint, MaskShapes,
        ShapeMode, flatten_path, mask_points,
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
        assert_eq!(values.len(), 3 + 4 * 7);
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

    #[test]
    fn shapes_split_the_points_in_order() -> Result<(), &'static str> {
        let shapes = MaskShapes::new(&[(4, ShapeMode::Add), (3, ShapeMode::Subtract)])
            .ok_or("two shapes")?;
        assert_eq!(shapes.len(), 2);
        assert_eq!(shapes.points(), 7);
        assert_eq!(
            shapes.shapes(),
            vec![(0..4, ShapeMode::Add), (4..7, ShapeMode::Subtract)]
        );
        assert!(shapes.fits(7));
        assert!(!shapes.fits(8), "every point is in a shape");
        assert!(MaskShapes::one(5).fits(5));
        // A shape needs three points, the first adds, and there are at most
        // four shapes and sixteen points.
        assert!(MaskShapes::new(&[(4, ShapeMode::Add), (2, ShapeMode::Add)]).is_none());
        assert!(MaskShapes::new(&[(4, ShapeMode::Subtract)]).is_none());
        assert!(MaskShapes::new(&[(3, ShapeMode::Add); 5]).is_none());
        assert!(MaskShapes::new(&[(9, ShapeMode::Add), (8, ShapeMode::Add)]).is_none());
        assert!(MaskShapes::new(&[]).is_none());
        for mode in ShapeMode::ALL {
            assert_eq!(ShapeMode::from_name(mode.name()), Some(mode));
        }
        Ok(())
    }

    #[test]
    fn modes_combine_coverage() {
        assert!((ShapeMode::Add.combine(0.25, 0.75) - 0.75).abs() < 1e-12);
        assert!((ShapeMode::Subtract.combine(1.0, 0.75) - 0.25).abs() < 1e-12);
        assert!((ShapeMode::Subtract.combine(0.0, 0.0)).abs() < 1e-12);
        assert!((ShapeMode::Intersect.combine(1.0, 0.25) - 0.25).abs() < 1e-12);
    }

    #[test]
    fn a_path_with_a_hole_keeps_its_shapes_through_its_values() -> Result<(), &'static str> {
        let outer = [
            MaskPoint::corner(0.1, 0.1),
            MaskPoint::corner(0.9, 0.1),
            MaskPoint::corner(0.9, 0.9),
            MaskPoint::corner(0.1, 0.9),
        ];
        let inner = [
            MaskPoint::corner(0.4, 0.4),
            MaskPoint::corner(0.6, 0.4),
            MaskPoint::corner(0.5, 0.6),
        ];
        let points: Vec<MaskPoint> = outer.iter().chain(&inner).copied().collect();
        let shapes = MaskShapes::new(&[(4, ShapeMode::Add), (3, ShapeMode::Subtract)])
            .ok_or("two shapes")?;
        let kind =
            super::super::VideoEffectKind::path_mask_with_shapes(&points, shapes, (0.0, 0.0, 0.0))
                .ok_or("a path mask")?;
        assert!(kind.is_valid());
        let moved = kind.with_values(&kind.values());
        assert_eq!(moved, Some(kind), "the split survives keyframed values");
        assert!(
            super::super::VideoEffectKind::path_mask_with_shapes(
                &points[..6],
                shapes,
                (0.0, 0.0, 0.0)
            )
            .is_none(),
            "shapes must use every point"
        );
        Ok(())
    }
}
