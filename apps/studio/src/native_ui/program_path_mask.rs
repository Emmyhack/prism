//! Path masks on the Program monitor (`docs/QUESTIONS.md`, "Masks", step
//! 3). The selected clip's Path Mask is drawn over the paused picture with
//! its points and bezier handles. Dragging a point or handle, adding a point
//! on the edge, turning a point between corner and smooth, and removing a
//! point are each one undoable edit.
//!
//! Points and handles are in fractions of the fitted picture, as the effect
//! stores them; [`super::program_mask::PictureMap`] places them on screen.

use super::program_mask::PictureMap;
use super::{NativeExportRuntime, PrismStudio};
use prism_commands::ClipRef;
use prism_project::{MAX_MASK_POINTS, MIN_MASK_POINTS, MaskPoint, VideoEffectKind};

/// Which of a point's two handles.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Handle {
    /// Toward the previous point.
    In,
    /// Toward the next point.
    Out,
}

/// The selected clip's Path Mask at the playhead.
#[derive(Clone, Debug)]
pub(super) struct PathOverlay {
    clip: ClipRef,
    effect: usize,
    /// The points as the playhead shows them (keyframes evaluated).
    pub(super) points: Vec<MaskPoint>,
    pub(super) map: PictureMap,
    /// A point is keyframed: edits set keyframes at the playhead, and
    /// points cannot be added or removed.
    pub(super) keyframed: bool,
    /// Each shape's number of points and mode, in order; one shape of
    /// every point unless the path holds several.
    pub(super) shapes: super::path_shapes::Shapes,
}

impl PathOverlay {
    /// Whether points may be added or removed on the monitor.
    #[must_use]
    pub(super) fn can_change_count(&self) -> bool {
        !self.keyframed
    }

    /// Each shape's points, as ranges of `points`.
    #[must_use]
    pub(super) fn ranges(&self) -> Vec<std::ops::Range<usize>> {
        super::path_shapes::ranges(&self.shapes)
    }

    /// The range of the shape point `index` is in.
    #[must_use]
    pub(super) fn shape_of(&self, index: usize) -> std::ops::Range<usize> {
        self.ranges()
            .into_iter()
            .find(|shape| shape.contains(&index))
            .unwrap_or(0..self.points.len())
    }

    /// The clip and the mask's place in its effects.
    #[must_use]
    pub(super) fn target(&self) -> (ClipRef, usize) {
        (self.clip, self.effect)
    }
}

type Point = (f64, f64);

fn add(a: Point, b: Point) -> Point {
    (a.0 + b.0, a.1 + b.1)
}

fn sub(a: Point, b: Point) -> Point {
    (a.0 - b.0, a.1 - b.1)
}

fn scale(a: Point, by: f64) -> Point {
    (a.0 * by, a.1 * by)
}

fn length(a: Point) -> f64 {
    a.0.hypot(a.1)
}

fn position(point: &MaskPoint) -> Point {
    (f64::from(point.x), f64::from(point.y))
}

fn handle(point: &MaskPoint, which: Handle) -> Point {
    match which {
        Handle::In => (f64::from(point.in_x), f64::from(point.in_y)),
        Handle::Out => (f64::from(point.out_x), f64::from(point.out_y)),
    }
}

#[allow(clippy::cast_possible_truncation)]
fn set_handle(point: &mut MaskPoint, which: Handle, offset: Point) {
    let (x, y) = (offset.0 as f32, offset.1 as f32);
    match which {
        Handle::In => (point.in_x, point.in_y) = (x, y),
        Handle::Out => (point.out_x, point.out_y) = (x, y),
    }
}

/// The four control points of the curve from point `index` to the next.
fn segment(points: &[MaskPoint], index: usize) -> Option<[Point; 4]> {
    let from = points.get(index)?;
    let to = points.get((index + 1) % points.len())?;
    let (start, end) = (position(from), position(to));
    Some([
        start,
        add(start, handle(from, Handle::Out)),
        add(end, handle(to, Handle::In)),
        end,
    ])
}

fn lerp(a: Point, b: Point, t: f64) -> Point {
    add(a, scale(sub(b, a), t))
}

/// A curve cut in two at one place (de Casteljau): the new control points
/// beside each end, the two beside the cut, and the cut itself.
struct Split {
    after_start: Point,
    before_cut: Point,
    cut: Point,
    after_cut: Point,
    before_end: Point,
}

fn split(curve: [Point; 4], along: f64) -> Split {
    let [start, first, second, end] = curve;
    let after_start = lerp(start, first, along);
    let middle = lerp(first, second, along);
    let before_end = lerp(second, end, along);
    let before_cut = lerp(after_start, middle, along);
    let after_cut = lerp(middle, before_end, along);
    Split {
        after_start,
        before_cut,
        cut: lerp(before_cut, after_cut, along),
        after_cut,
        before_end,
    }
}

/// The point `along` (0 to 1) the curve from point `index` to the next.
#[must_use]
pub(super) fn segment_point(points: &[MaskPoint], index: usize, along: f64) -> Option<Point> {
    Some(split(segment(points, index)?, along).cut)
}

/// `points` with point `index` moved to `to`; its handles move with it.
#[must_use]
pub(super) fn move_point(points: &[MaskPoint], index: usize, to: Point) -> Vec<MaskPoint> {
    let mut points = points.to_vec();
    if let Some(point) = points.get_mut(index) {
        #[allow(clippy::cast_possible_truncation)]
        {
            point.x = to.0 as f32;
            point.y = to.1 as f32;
        }
    }
    points
}

/// `points` with each point in `moving` shifted by `by`; handles move with
/// their points, so the shape between moved points keeps its curve.
#[must_use]
pub(super) fn move_points(points: &[MaskPoint], moving: &[usize], by: Point) -> Vec<MaskPoint> {
    let mut points = points.to_vec();
    for index in moving {
        if let Some(point) = points.get_mut(*index) {
            let (x, y) = add(position(point), by);
            #[allow(clippy::cast_possible_truncation)]
            {
                point.x = x as f32;
                point.y = y as f32;
            }
        }
    }
    points
}

/// `points` with handle `which` of point `index` ending at picture point
/// `to`. The other handle turns to stay opposite, keeping its length, so a
/// smooth point stays smooth; a handle of zero length stays zero, so a
/// point with one handle keeps its corner on the other side.
#[must_use]
pub(super) fn drag_handle(
    points: &[MaskPoint],
    index: usize,
    which: Handle,
    to: Point,
) -> Vec<MaskPoint> {
    let mut points = points.to_vec();
    if let Some(point) = points.get_mut(index) {
        let offset = sub(to, position(point));
        set_handle(point, which, offset);
        let other = match which {
            Handle::In => Handle::Out,
            Handle::Out => Handle::In,
        };
        let kept = length(handle(point, other));
        let reach = length(offset);
        if kept > 0.0 && reach > 0.0 {
            set_handle(point, other, scale(offset, -kept / reach));
        }
    }
    points
}

/// `points` with point `index` turned from a corner to a smooth point
/// (handles along the line between its neighbours, a third of the way to
/// each), or from smooth back to a corner.
#[must_use]
pub(super) fn toggle_corner(points: &[MaskPoint], index: usize) -> Vec<MaskPoint> {
    let mut points = points.to_vec();
    let count = points.len();
    let Some(point) = points.get(index).copied() else {
        return points;
    };
    let corner =
        handle(&point, Handle::In) == (0.0, 0.0) && handle(&point, Handle::Out) == (0.0, 0.0);
    let mut changed = point;
    if corner {
        let previous = position(&points[(index + count - 1) % count]);
        let next = position(&points[(index + 1) % count]);
        let here = position(&point);
        let direction = sub(next, previous);
        let span = length(direction);
        if span > 0.0 {
            let unit = scale(direction, 1.0 / span);
            set_handle(
                &mut changed,
                Handle::Out,
                scale(unit, length(sub(next, here)) / 3.0),
            );
            set_handle(
                &mut changed,
                Handle::In,
                scale(unit, -length(sub(here, previous)) / 3.0),
            );
        }
    } else {
        set_handle(&mut changed, Handle::In, (0.0, 0.0));
        set_handle(&mut changed, Handle::Out, (0.0, 0.0));
    }
    points[index] = changed;
    points
}

/// `points` with a point added at `t` along the curve after point `index`,
/// splitting the curve so the shape does not change; `None` at the most
/// points a path may have.
#[must_use]
pub(super) fn insert_point(
    points: &[MaskPoint],
    index: usize,
    along: f64,
) -> Option<Vec<MaskPoint>> {
    if points.len() >= MAX_MASK_POINTS {
        return None;
    }
    let curve = segment(points, index)?;
    let parts = split(curve, along);
    let mut points = points.to_vec();
    let next = (index + 1) % points.len();
    set_handle(
        &mut points[index],
        Handle::Out,
        sub(parts.after_start, curve[0]),
    );
    set_handle(
        &mut points[next],
        Handle::In,
        sub(parts.before_end, curve[3]),
    );
    let mut added = move_point(&[MaskPoint::default()], 0, parts.cut)[0];
    set_handle(&mut added, Handle::In, sub(parts.before_cut, parts.cut));
    set_handle(&mut added, Handle::Out, sub(parts.after_cut, parts.cut));
    points.insert(index + 1, added);
    Some(points)
}

/// `points` without point `index`; `None` at the fewest points a path may
/// have.
#[must_use]
pub(super) fn remove_point(points: &[MaskPoint], index: usize) -> Option<Vec<MaskPoint>> {
    if points.len() <= MIN_MASK_POINTS || index >= points.len() {
        return None;
    }
    let mut points = points.to_vec();
    points.remove(index);
    Some(points)
}

/// Points kept within the effect's ranges.
pub(super) fn clamped(points: &[MaskPoint]) -> Vec<MaskPoint> {
    points
        .iter()
        .map(|point| MaskPoint {
            x: point.x.clamp(-1.0, 2.0),
            y: point.y.clamp(-1.0, 2.0),
            in_x: point.in_x.clamp(-2.0, 2.0),
            in_y: point.in_y.clamp(-2.0, 2.0),
            out_x: point.out_x.clamp(-2.0, 2.0),
            out_y: point.out_y.clamp(-2.0, 2.0),
            feather: point.feather.clamp(0.0, prism_project::MAX_POINT_FEATHER),
        })
        .collect()
}

impl PathOverlay {
    /// Which path this is: its clip, its place in the effects and its
    /// number of points. A selection of points belongs to one of these.
    #[must_use]
    pub(super) fn identity(&self) -> (prism_core::ClipId, usize, usize) {
        (self.clip.clip_id, self.effect, self.points.len())
    }
}

impl NativeExportRuntime {
    /// The selected video clip's Path Mask, under the same conditions as
    /// [`Self::program_mask`].
    pub(super) fn program_path_mask(&self, ui: &PrismStudio) -> Option<PathOverlay> {
        let target = self.mask_target(ui)?;
        let VideoEffectKind::PathMask {
            points,
            count,
            shapes,
            ..
        } = target.kind
        else {
            return None;
        };
        Some(PathOverlay {
            clip: target.clip,
            effect: target.effect,
            points: points[..usize::from(count).min(points.len())].to_vec(),
            map: target.map,
            // Feather, expansion and invert are 0 to 2; points follow.
            keyframed: target
                .keyed
                .iter()
                .any(|setting| *setting >= prism_project::PATH_MASK_SETTINGS),
            shapes: super::path_shapes::shape_list(shapes),
        })
    }

    /// Saves edited `points` for the Path Mask `overlay` shows, as one
    /// undoable edit named `label`: keyframes at the playhead for keyframed
    /// numbers, stored values otherwise.
    pub(super) fn apply_program_path(
        &self,
        ui: &PrismStudio,
        overlay: &PathOverlay,
        points: &[MaskPoint],
        label: &str,
    ) -> Result<(), String> {
        let points = clamped(points);
        self.save_mask_values(
            ui,
            (overlay.clip, overlay.effect),
            |shown| {
                prism_project::path_mask_values(
                    shown
                        .get(..prism_project::PATH_MASK_SETTINGS)
                        .unwrap_or_default(),
                    &points,
                )
            },
            label,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::{
        Handle, drag_handle, insert_point, move_point, move_points, remove_point, segment_point,
        toggle_corner,
    };
    use prism_project::{DEFAULT_PATH_POINTS, MAX_MASK_POINTS, MaskPoint};

    fn close(a: (f64, f64), b: (f64, f64)) -> bool {
        (a.0 - b.0).abs() < 1e-5 && (a.1 - b.1).abs() < 1e-5
    }

    fn square() -> Vec<MaskPoint> {
        vec![
            MaskPoint::corner(0.25, 0.25),
            MaskPoint::corner(0.75, 0.25),
            MaskPoint::corner(0.75, 0.75),
            MaskPoint::corner(0.25, 0.75),
        ]
    }

    #[test]
    fn a_moved_point_carries_its_handles() {
        let moved = move_point(&DEFAULT_PATH_POINTS, 0, (0.9, 0.4));
        assert_eq!((moved[0].x, moved[0].y), (0.9, 0.4));
        assert_eq!(moved[0].values()[2..], DEFAULT_PATH_POINTS[0].values()[2..]);
        assert_eq!(moved[1], DEFAULT_PATH_POINTS[1]);
    }

    #[test]
    fn several_points_move_together() {
        let moved = move_points(&square(), &[1, 2], (0.1, -0.05));
        assert_eq!((moved[1].x, moved[1].y), (0.85, 0.2));
        assert_eq!((moved[2].x, moved[2].y), (0.85, 0.7));
        assert_eq!((moved[0], moved[3]), (square()[0], square()[3]));
        // A smooth point keeps its handles as it moves.
        let smooth = move_points(&DEFAULT_PATH_POINTS, &[0, 9], (0.1, 0.0));
        assert_eq!(
            smooth[0].values()[2..],
            DEFAULT_PATH_POINTS[0].values()[2..]
        );
        assert_eq!(smooth[1..], DEFAULT_PATH_POINTS[1..]);
    }

    #[test]
    fn a_dragged_handle_keeps_a_smooth_point_smooth() {
        // The right point's out handle swung to point right and down.
        let dragged = drag_handle(&DEFAULT_PATH_POINTS, 0, Handle::Out, (0.85, 0.6));
        let point = dragged[0];
        assert!((point.out_x - 0.1).abs() < 1e-6 && (point.out_y - 0.1).abs() < 1e-6);
        // The in handle is opposite, with its old length.
        let old = f64::from(DEFAULT_PATH_POINTS[0].in_y.abs());
        let kept = f64::from(point.in_x).hypot(f64::from(point.in_y));
        assert!((kept - old).abs() < 1e-6);
        assert!(point.in_x < 0.0 && point.in_y < 0.0);
        // A corner's other handle stays at zero.
        let one_sided = drag_handle(&square(), 1, Handle::Out, (0.85, 0.3));
        assert_eq!((one_sided[1].in_x, one_sided[1].in_y), (0.0, 0.0));
        assert!((one_sided[1].out_x - 0.1).abs() < 1e-6);
    }

    #[test]
    fn corners_turn_smooth_and_back() {
        let smooth = toggle_corner(&square(), 1);
        // Neighbours (0.25, 0.25) and (0.75, 0.75): handles along that line.
        let point = smooth[1];
        assert!(point.out_x > 0.0 && point.out_y > 0.0);
        assert!((point.out_x - point.out_y).abs() < 1e-6);
        assert!((point.in_x + point.out_x).abs() < 1e-6);
        assert_eq!(toggle_corner(&smooth, 1), square());
    }

    #[test]
    fn adding_a_point_keeps_the_shape() -> Result<(), Box<dyn std::error::Error>> {
        let before: Vec<(f64, f64)> = [0.1, 0.3, 0.5]
            .into_iter()
            .map(|t| segment_point(&DEFAULT_PATH_POINTS, 0, t))
            .collect::<Option<_>>()
            .ok_or("no segment")?;
        let added = insert_point(&DEFAULT_PATH_POINTS, 0, 0.5).ok_or("not added")?;
        assert_eq!(added.len(), 5);
        assert!(close(
            (f64::from(added[1].x), f64::from(added[1].y)),
            before[2]
        ));
        // The first half of the old curve is now the whole first curve.
        let after = segment_point(&added, 0, 0.2).ok_or("no segment")?;
        assert!(close(after, before[0]));
        let after = segment_point(&added, 0, 0.6).ok_or("no segment")?;
        assert!(close(after, before[1]));
        // On the last curve, the new point lands between the last and first.
        let closing = insert_point(&square(), 3, 0.5).ok_or("not added")?;
        assert_eq!((closing[4].x, closing[4].y), (0.25, 0.5));
        let full = vec![MaskPoint::corner(0.5, 0.5); MAX_MASK_POINTS];
        assert!(insert_point(&full, 0, 0.5).is_none());
        Ok(())
    }

    #[test]
    fn removing_stops_at_three_points() {
        let fewer = remove_point(&square(), 0);
        assert_eq!(fewer.as_ref().map(Vec::len), Some(3));
        assert!(fewer.and_then(|three| remove_point(&three, 0)).is_none());
        assert!(remove_point(&square(), 9).is_none());
    }
}
