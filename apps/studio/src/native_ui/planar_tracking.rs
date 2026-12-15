//! Planar tracking (`docs/QUESTIONS.md`, "Planar tracking"). Instead of one
//! or two points, up to [`MOST_POINTS`] detailed points inside the mask are
//! followed, and each frame the perspective transform (homography) that
//! best carries them from the first frame is fitted. That transform moves
//! the mask, so a path mask drawn on a flat surface (a sign, a screen, a
//! wall) keeps to it as the surface moves, turns and tilts away.
//!
//! Points the fit disagrees with by more than [`MOST_REPROJECTION`] pixels
//! (something passing in front, a reflection) are dropped, as are points
//! the tracker loses; tracking stops when fewer than four remain.

use super::mask_tracking::{Anchored, Motion, PATCH_RADIUS, Tracked};
use prism_project::VideoEffectKind;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};

/// Places in a picture.
type Points = Vec<(f64, f64)>;

/// A plane that does not move.
pub(super) const IDENTITY: [f64; 9] = [1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0];

/// Most points followed on the plane.
const MOST_POINTS: usize = 12;

/// Fewest points a perspective transform can be fitted to.
const LEAST_POINTS: usize = 4;

/// Candidate points are tried on a grid this many across and down the mask.
const GRID: (usize, usize) = (6, 5);

/// The least detail (the smaller eigenvalue of the patch's mean gradient
/// tensor, in grey levels squared) a point needs to be followed reliably.
const LEAST_DETAIL: f64 = 4.0;

/// Most a point may disagree with the fitted plane, in tracking pixels.
const MOST_REPROJECTION: f64 = 3.0;

/// Where the 3 by 3 transform `plane` carries `(x, y)`, unless it sends it
/// behind the viewer or to infinity.
#[must_use]
pub(super) fn apply(plane: &[f64; 9], (x, y): (f64, f64)) -> Option<(f64, f64)> {
    let w = plane[6] * x + plane[7] * y + plane[8];
    (w > 1e-9).then(|| {
        (
            (plane[0] * x + plane[1] * y + plane[2]) / w,
            (plane[3] * x + plane[4] * y + plane[5]) / w,
        )
    })
}

fn multiply(a: &[f64; 9], b: &[f64; 9]) -> [f64; 9] {
    let mut product = [0.0; 9];
    for row in 0..3 {
        for column in 0..3 {
            product[row * 3 + column] = (0..3).map(|k| a[row * 3 + k] * b[k * 3 + column]).sum();
        }
    }
    product
}

/// Moves `points` to their centroid and scales them to a mean distance of
/// √2 from it, for a well-conditioned fit: the transform, and its inverse.
fn normalizing(points: &[(f64, f64)]) -> Option<([f64; 9], [f64; 9])> {
    #[allow(clippy::cast_precision_loss)]
    let count = points.len() as f64;
    let (sum_x, sum_y) = points
        .iter()
        .fold((0.0, 0.0), |(x, y), point| (x + point.0, y + point.1));
    let (cx, cy) = (sum_x / count, sum_y / count);
    let mean = points
        .iter()
        .map(|point| (point.0 - cx).hypot(point.1 - cy))
        .sum::<f64>()
        / count;
    if mean <= 1e-12 {
        return None;
    }
    let scale = std::f64::consts::SQRT_2 / mean;
    Some((
        [
            scale,
            0.0,
            -scale * cx,
            0.0,
            scale,
            -scale * cy,
            0.0,
            0.0,
            1.0,
        ],
        [1.0 / scale, 0.0, cx, 0.0, 1.0 / scale, cy, 0.0, 0.0, 1.0],
    ))
}

/// Solves the square system `matrix` x = `values` by Gaussian elimination
/// with partial pivoting; `None` when it is singular.
fn solve<const N: usize>(mut matrix: [[f64; N]; N], mut values: [f64; N]) -> Option<[f64; N]> {
    for column in 0..N {
        let pivot = (column..N).max_by(|a, b| {
            matrix[*a][column]
                .abs()
                .total_cmp(&matrix[*b][column].abs())
        })?;
        if matrix[pivot][column].abs() < 1e-12 {
            return None;
        }
        matrix.swap(column, pivot);
        values.swap(column, pivot);
        for row in column + 1..N {
            let factor = matrix[row][column] / matrix[column][column];
            let source = matrix[column];
            for (cell, above) in matrix[row].iter_mut().zip(source).skip(column) {
                *cell -= factor * above;
            }
            values[row] -= factor * values[column];
        }
    }
    let mut solution = [0.0; N];
    for row in (0..N).rev() {
        let rest: f64 = (row + 1..N).map(|k| matrix[row][k] * solution[k]).sum();
        solution[row] = (values[row] - rest) / matrix[row][row];
    }
    Some(solution)
}

/// The perspective transform that best carries each of `from` to the same
/// place in `to`, by least squares on normalized points; `None` with fewer
/// than four pairs or when they do not fix a plane (three in a line).
#[must_use]
pub(super) fn homography(from: &[(f64, f64)], to: &[(f64, f64)]) -> Option<[f64; 9]> {
    if from.len() < LEAST_POINTS || from.len() != to.len() {
        return None;
    }
    let (into, _) = normalizing(from)?;
    let (onto, back) = normalizing(to)?;
    let mut normal = [[0.0; 8]; 8];
    let mut values = [0.0; 8];
    for (source, target) in from.iter().zip(to) {
        let (x, y) = apply(&into, *source)?;
        let (u, v) = apply(&onto, *target)?;
        for (row, value) in [
            ([x, y, 1.0, 0.0, 0.0, 0.0, -u * x, -u * y], u),
            ([0.0, 0.0, 0.0, x, y, 1.0, -v * x, -v * y], v),
        ] {
            for i in 0..8 {
                for j in 0..8 {
                    normal[i][j] += row[i] * row[j];
                }
                values[i] += row[i] * value;
            }
        }
    }
    let h = solve(normal, values)?;
    let fitted = [h[0], h[1], h[2], h[3], h[4], h[5], h[6], h[7], 1.0];
    let plane = multiply(&back, &multiply(&fitted, &into));
    (plane[8].abs() > 1e-12).then(|| plane.map(|value| value / plane[8]))
}

/// The plane through the pairs of `from` and `to` (tracking pixels), with
/// the pairs that most disagree with it dropped one at a time until every
/// one is within [`MOST_REPROJECTION`]: the plane, and which pairs it
/// keeps. `None` when fewer than four would be left.
#[must_use]
pub(super) fn fit(from: &[(f64, f64)], to: &[(f64, f64)]) -> Option<([f64; 9], Vec<bool>)> {
    let mut kept = vec![true; from.len()];
    loop {
        let (source, target): (Points, Points) = from
            .iter()
            .zip(to)
            .zip(&kept)
            .filter(|(_, keep)| **keep)
            .map(|(pair, _)| (*pair.0, *pair.1))
            .unzip();
        let plane = homography(&source, &target)?;
        let worst = from
            .iter()
            .zip(to)
            .enumerate()
            .filter(|(index, _)| kept[*index])
            .map(|(index, (source, target))| {
                let miss = apply(&plane, *source)
                    .map_or(f64::INFINITY, |at| (at.0 - target.0).hypot(at.1 - target.1));
                (index, miss)
            })
            .max_by(|a, b| a.1.total_cmp(&b.1));
        match worst {
            Some((index, miss)) if miss > MOST_REPROJECTION => {
                if source.len() <= LEAST_POINTS {
                    return None;
                }
                kept[index] = false;
            }
            _ => return Some((plane, kept)),
        }
    }
}

/// The box the mask covers on its first frame, left, top, right and
/// bottom, in picture fractions.
#[must_use]
pub(super) fn plane_region(kind: &VideoEffectKind) -> Option<[f64; 4]> {
    match *kind {
        VideoEffectKind::Mask {
            center_x,
            center_y,
            width,
            height,
            ..
        } => {
            let (x, y) = (f64::from(center_x), f64::from(center_y));
            let (half_x, half_y) = (f64::from(width) / 2.0, f64::from(height) / 2.0);
            Some([x - half_x, y - half_y, x + half_x, y + half_y])
        }
        VideoEffectKind::PathMask { points, count, .. } => {
            let used = &points[..usize::from(count).min(points.len())];
            (!used.is_empty()).then(|| {
                used.iter().fold(
                    [f64::MAX, f64::MAX, f64::MIN, f64::MIN],
                    |[left, top, right, bottom], point| {
                        let (x, y) = (f64::from(point.x), f64::from(point.y));
                        [left.min(x), top.min(y), right.max(x), bottom.max(y)]
                    },
                )
            })
        }
        _ => None,
    }
}

/// How much detail the patch around (`x`, `y`) has for tracking: the
/// smaller eigenvalue of its mean gradient tensor, so an edge, which can
/// slide along itself, scores low and a corner or texture high.
#[allow(clippy::cast_precision_loss)]
fn detail(frame: &[u8], width: usize, (x, y): (usize, usize)) -> f64 {
    let at = |column: usize, row: usize| f64::from(frame[row * width + column]);
    let (mut xx, mut yy, mut xy) = (0.0, 0.0, 0.0);
    for row in y - PATCH_RADIUS..=y + PATCH_RADIUS {
        for column in x - PATCH_RADIUS..=x + PATCH_RADIUS {
            let gx = (at(column + 1, row) - at(column - 1, row)) / 2.0;
            let gy = (at(column, row + 1) - at(column, row - 1)) / 2.0;
            xx += gx * gx;
            yy += gy * gy;
            xy += gx * gy;
        }
    }
    let samples = ((2 * PATCH_RADIUS + 1) * (2 * PATCH_RADIUS + 1)) as f64;
    let (xx, yy, xy) = (xx / samples, yy / samples, xy / samples);
    let half_trace = f64::midpoint(xx, yy);
    half_trace - (((xx - yy) / 2.0).powi(2) + xy * xy).sqrt()
}

/// The points to follow inside `region` (picture fractions) of the first
/// `frame` of `width` by `height`: the most detailed of a grid across it,
/// kept clear of the picture's edges.
#[must_use]
pub(super) fn plane_points(
    frame: &[u8],
    (width, height): (usize, usize),
    region: [f64; 4],
) -> Vec<(usize, usize)> {
    let margin = PATCH_RADIUS + 2;
    if width <= 2 * margin || height <= 2 * margin || frame.len() < width * height {
        return Vec::new();
    }
    #[allow(clippy::cast_precision_loss)]
    let span = |low: f64, high: f64, size: usize| {
        let size = size as f64;
        let edge = margin as f64;
        ((low * size).max(edge), (high * size).min(size - 1.0 - edge))
    };
    let (left, right) = span(region[0], region[2], width);
    let (top, bottom) = span(region[1], region[3], height);
    if right <= left || bottom <= top {
        return Vec::new();
    }
    let mut scored: Vec<(f64, (usize, usize))> = Vec::new();
    for row in 0..GRID.1 {
        for column in 0..GRID.0 {
            #[allow(
                clippy::cast_precision_loss,
                clippy::cast_possible_truncation,
                clippy::cast_sign_loss
            )]
            let at = (
                (left + (right - left) * (column as f64 + 0.5) / GRID.0 as f64).round() as usize,
                (top + (bottom - top) * (row as f64 + 0.5) / GRID.1 as f64).round() as usize,
            );
            let score = detail(frame, width, at);
            if score >= LEAST_DETAIL {
                scored.push((score, at));
            }
        }
    }
    scored.sort_by(|a, b| b.0.total_cmp(&a.0));
    scored
        .into_iter()
        .take(MOST_POINTS)
        .map(|(_, at)| at)
        .collect()
}

/// The plane (in tracking pixels) turned into picture fractions of a
/// `width` by `height` picture.
fn in_fractions(plane: &[f64; 9], (width, height): (f64, f64)) -> [f64; 9] {
    let shrink = [1.0 / width, 0.0, 0.0, 0.0, 1.0 / height, 0.0, 0.0, 0.0, 1.0];
    let grow = [width, 0.0, 0.0, 0.0, height, 0.0, 0.0, 0.0, 1.0];
    let plane = multiply(&shrink, &multiply(plane, &grow));
    plane.map(|value| value / plane[8])
}

/// The corners of `region`, in picture fractions.
fn corners(region: [f64; 4]) -> [(f64, f64); 4] {
    let [left, top, right, bottom] = region;
    [(left, top), (right, top), (right, bottom), (left, bottom)]
}

/// Follows the plane under `region` (picture fractions) through `frames`
/// of `width` by `height` grey pixels; the first frame is where it starts.
/// Each motion carries the plane in picture fractions. Stops early when
/// `cancel` is set, or when the plane is lost. `progress` hears each frame
/// done.
///
/// # Errors
///
/// When the first frame has too little detail inside `region`.
pub(super) fn follow_plane(
    frames: impl IntoIterator<Item = Vec<u8>>,
    (width, height): (usize, usize),
    region: [f64; 4],
    cancel: &AtomicBool,
    mut progress: impl FnMut(usize),
) -> Result<Tracked, String> {
    #[allow(clippy::cast_precision_loss)]
    let size = (width as f64, height as f64);
    let pixel = |at: (usize, usize)| {
        #[allow(clippy::cast_precision_loss)]
        let at = (at.0 as f64, at.1 as f64);
        at
    };
    let mut tracked = Tracked::default();
    // Each point: where it started, and where it is now while followed.
    let mut points: Vec<((f64, f64), Option<Anchored>)> = Vec::new();
    let mut previous: Option<Rc<Vec<u8>>> = None;
    for (index, frame) in frames.into_iter().enumerate() {
        if cancel.load(Ordering::Relaxed) {
            break;
        }
        let frame = Rc::new(frame);
        let plane = if let Some(previous) = &previous {
            for (_, point) in &mut points {
                *point = point
                    .as_ref()
                    .and_then(|point| point.step((width, height), previous, &frame));
            }
            let (mut live, mut from, mut to) = (Vec::new(), Points::new(), Points::new());
            for (index, (first, point)) in points.iter().enumerate() {
                if let Some(point) = point {
                    live.push(index);
                    from.push(*first);
                    to.push(pixel(point.at));
                }
            }
            let fitted = fit(&from, &to).map(|(plane, kept)| (in_fractions(&plane, size), kept));
            let Some((plane, kept)) = fitted.filter(|(plane, _)| {
                corners(region)
                    .iter()
                    .all(|corner| apply(plane, *corner).is_some())
            }) else {
                tracked.lost = true;
                break;
            };
            for (index, keep) in live.into_iter().zip(kept) {
                if !keep {
                    points[index].1 = None;
                }
            }
            plane
        } else {
            points = plane_points(&frame, (width, height), region)
                .into_iter()
                .map(|at| (pixel(at), Some(Anchored::new(at, &frame))))
                .collect();
            if points.len() < LEAST_POINTS {
                return Err(
                    "There is not enough detail inside the mask to track its perspective"
                        .to_owned(),
                );
            }
            IDENTITY
        };
        let centre = (
            f64::midpoint(region[0], region[2]),
            f64::midpoint(region[1], region[3]),
        );
        let moved = apply(&plane, centre).unwrap_or(centre);
        tracked.motions.push(Motion {
            offset: (moved.0 - centre.0, moved.1 - centre.1),
            plane: Some(plane),
            ..Motion::STILL
        });
        previous = Some(frame);
        progress(index + 1);
    }
    Ok(tracked)
}

/// Each motion as the movement of `region`'s corners in tracking pixels of
/// a `size` picture, for thinning.
#[must_use]
pub(super) fn plane_marks(
    motions: &[Motion],
    region: [f64; 4],
    size: (usize, usize),
) -> Vec<[f64; 8]> {
    #[allow(clippy::cast_precision_loss)]
    let (width, height) = (size.0 as f64, size.1 as f64);
    motions
        .iter()
        .map(|motion| {
            let plane = motion.plane.unwrap_or(IDENTITY);
            let mut marks = [0.0; 8];
            for (index, corner) in corners(region).into_iter().enumerate() {
                let moved = apply(&plane, corner).unwrap_or(corner);
                marks[index * 2] = (moved.0 - corner.0) * width;
                marks[index * 2 + 1] = (moved.1 - corner.1) * height;
            }
            marks
        })
        .collect()
}

/// The keyframes that carry `kind` (as it is on the first frame) by the
/// perspective transform `plane` (picture fractions), in a picture
/// `aspect` (width over height) wide: a path's points and handles, or a
/// Mask's centre and the size its middle lines are drawn to.
#[must_use]
pub(super) fn planar_settings(
    kind: &VideoEffectKind,
    plane: &[f64; 9],
    aspect: f64,
) -> Vec<(u8, f32)> {
    #[allow(clippy::cast_possible_truncation)]
    let within = |value: f64, low: f32, high: f32| (value as f32).clamp(low, high);
    let carry = |at: (f64, f64)| apply(plane, at).unwrap_or(at);
    match *kind {
        VideoEffectKind::Mask {
            center_x,
            center_y,
            width,
            height,
            ..
        } => {
            let centre = (f64::from(center_x), f64::from(center_y));
            let (half_x, half_y) = (f64::from(width) / 2.0, f64::from(height) / 2.0);
            let across = |(a, b): ((f64, f64), (f64, f64))| {
                let (a, b) = (carry(a), carry(b));
                (a.0 - b.0, a.1 - b.1)
            };
            let wide = across(((centre.0 + half_x, centre.1), (centre.0 - half_x, centre.1)));
            let tall = across(((centre.0, centre.1 + half_y), (centre.0, centre.1 - half_y)));
            let moved = carry(centre);
            vec![
                (0, within(moved.0, 0.0, 1.0)),
                (1, within(moved.1, 0.0, 1.0)),
                (2, within(wide.0.hypot(wide.1 / aspect), 0.0, 2.0)),
                (3, within((tall.0 * aspect).hypot(tall.1), 0.0, 2.0)),
            ]
        }
        VideoEffectKind::PathMask { points, count, .. } => points
            .iter()
            .take(usize::from(count))
            .zip(0_u8..)
            .flat_map(|(point, index)| {
                let first = 3 + index * 6;
                let at = (f64::from(point.x), f64::from(point.y));
                let moved = carry(at);
                let handle = |(x, y): (f32, f32)| {
                    let end = carry((at.0 + f64::from(x), at.1 + f64::from(y)));
                    (end.0 - moved.0, end.1 - moved.1)
                };
                let handle_in = handle((point.in_x, point.in_y));
                let handle_out = handle((point.out_x, point.out_y));
                [
                    (first, within(moved.0, -1.0, 2.0)),
                    (first + 1, within(moved.1, -1.0, 2.0)),
                    (first + 2, within(handle_in.0, -2.0, 2.0)),
                    (first + 3, within(handle_in.1, -2.0, 2.0)),
                    (first + 4, within(handle_out.0, -2.0, 2.0)),
                    (first + 5, within(handle_out.1, -2.0, 2.0)),
                ]
            })
            .collect(),
        _ => Vec::new(),
    }
}

#[cfg(test)]
#[path = "planar_tracking_tests.rs"]
mod tests;
