//! Stabilisation (`docs/QUESTIONS.md`, "Stabilise"): Prism's own block
//! matching measures how the picture moves from frame to frame, the
//! movement adds up to a camera path, and a smoothed copy of that path says
//! where the picture should have been. The difference is the correction.
//!
//! Coordinates are pixels of the analysed picture with y down, measured
//! from its centre. A positive angle turns clockwise on screen, as Motion's
//! rotation does.

use crate::{GrayFrame, TrackingError};

/// How the picture moved from one frame to the next: its content shifted
/// by `dx`, `dy` analysed pixels and turned `angle` radians clockwise about
/// the centre.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct FrameMotion {
    /// Horizontal shift in analysed pixels, right positive.
    pub dx: f32,
    /// Vertical shift in analysed pixels, down positive.
    pub dy: f32,
    /// Clockwise turn in radians.
    pub angle: f32,
}

/// The largest crop-zoom Stabilise applies; past it the edges show.
pub const MAX_CROP_ZOOM: f32 = 2.0;

/// Block centres across and down the picture.
const GRID: (usize, usize) = (8, 6);
/// Patch radius at full analysed size.
const PATCH: i64 = 8;
/// Search radius at quarter size, so up to 32 analysed pixels a frame.
const COARSE_SEARCH: i64 = 8;
/// A block needs at least this corner strength (the smaller eigenvalue of
/// its gradients' structure, per pixel) to be matched: an edge alone slides
/// along itself and would match anywhere on it.
const MIN_CORNER: f64 = 20.0;
/// Two blocks agree when their movements are this close, in pixels, plus
/// [`TURN_ALLOWANCE`] of their distance apart for a small turn.
const AGREE: f32 = 1.5;
const TURN_ALLOWANCE: f32 = 0.01;

/// One level of the matching pyramid.
struct Plane {
    width: usize,
    height: usize,
    pixels: Vec<u8>,
}

impl Plane {
    fn from_frame(frame: GrayFrame<'_>) -> Self {
        Self {
            width: frame.width,
            height: frame.height,
            pixels: frame.pixels.to_vec(),
        }
    }

    /// Half the size, each pixel the mean of four.
    fn half(&self) -> Self {
        let (width, height) = (self.width / 2, self.height / 2);
        let mut pixels = Vec::with_capacity(width * height);
        for y in 0..height {
            for x in 0..width {
                let at = |dx: usize, dy: usize| {
                    u16::from(self.pixels[(2 * y + dy) * self.width + 2 * x + dx])
                };
                let sum = at(0, 0) + at(1, 0) + at(0, 1) + at(1, 1);
                pixels.push(u8::try_from((sum + 2) / 4).unwrap_or(u8::MAX));
            }
        }
        Self {
            width,
            height,
            pixels,
        }
    }

    /// Whether a patch of `radius` about (`x`, `y`) lies inside.
    fn holds(&self, x: i64, y: i64, radius: i64) -> bool {
        let (width, height) = (
            i64::try_from(self.width).unwrap_or(0),
            i64::try_from(self.height).unwrap_or(0),
        );
        x >= radius && y >= radius && x + radius < width && y + radius < height
    }

    fn at(&self, x: i64, y: i64) -> u8 {
        // Callers check `holds` first, so both are in range.
        let (x, y) = (
            usize::try_from(x).unwrap_or(0),
            usize::try_from(y).unwrap_or(0),
        );
        self.pixels[y * self.width + x]
    }
}

/// Sum of absolute differences between the patch about (`x`, `y`) in
/// `previous` and the one moved by (`dx`, `dy`) in `current`.
fn sad(
    previous: &Plane,
    current: &Plane,
    (x, y): (i64, i64),
    (dx, dy): (i64, i64),
    radius: i64,
) -> Option<u64> {
    if !previous.holds(x, y, radius) || !current.holds(x + dx, y + dy, radius) {
        return None;
    }
    let mut sum = 0_u64;
    for oy in -radius..=radius {
        for ox in -radius..=radius {
            sum += u64::from(
                previous
                    .at(x + ox, y + oy)
                    .abs_diff(current.at(x + dx + ox, y + dy + oy)),
            );
        }
    }
    Some(sum)
}

/// The best whole-pixel shift within `search` of `guess`; ties go to the
/// shorter shift.
fn best_shift(
    previous: &Plane,
    current: &Plane,
    centre: (i64, i64),
    guess: (i64, i64),
    search: i64,
    radius: i64,
) -> Option<(i64, i64)> {
    let mut best: Option<(u64, i64, (i64, i64))> = None;
    for dy in guess.1 - search..=guess.1 + search {
        for dx in guess.0 - search..=guess.0 + search {
            let Some(error) = sad(previous, current, centre, (dx, dy), radius) else {
                continue;
            };
            let score = (error, dx * dx + dy * dy, (dx, dy));
            if best.is_none_or(|best| (score.0, score.1) < (best.0, best.1)) {
                best = Some(score);
            }
        }
    }
    best.map(|best| best.2)
}

/// The fraction of a pixel a parabola through three errors puts its
/// lowest point at, from the middle one.
#[allow(clippy::cast_precision_loss)]
fn parabola(before: u64, at: u64, after: u64) -> f32 {
    let curve = before as f64 - 2.0 * at as f64 + after as f64;
    if curve <= 0.0 {
        return 0.0;
    }
    #[allow(clippy::cast_possible_truncation)]
    let offset = ((before as f64 - after as f64) / (2.0 * curve)) as f32;
    offset.clamp(-0.5, 0.5)
}

/// How corner-like the patch about (`x`, `y`) is: the smaller eigenvalue
/// of its gradients' structure tensor, per pixel. High on texture and
/// corners, low on flat areas and on straight edges.
#[allow(clippy::cast_precision_loss)]
fn corner_strength(plane: &Plane, (x, y): (i64, i64), radius: i64) -> f64 {
    if !plane.holds(x, y, radius + 1) {
        return 0.0;
    }
    let (mut xx, mut yy, mut xy) = (0.0, 0.0, 0.0);
    for oy in -radius..=radius {
        for ox in -radius..=radius {
            let (px, py) = (x + ox, y + oy);
            let gx = f64::from(plane.at(px + 1, py)) - f64::from(plane.at(px - 1, py));
            let gy = f64::from(plane.at(px, py + 1)) - f64::from(plane.at(px, py - 1));
            xx += gx * gx;
            yy += gy * gy;
            xy += gx * gy;
        }
    }
    let count = ((2 * radius + 1) * (2 * radius + 1)) as f64;
    let (xx, yy, xy) = (xx / count, yy / count, xy / count);
    f64::midpoint(xx, yy) - (((xx - yy) / 2.0).powi(2) + xy * xy).sqrt()
}

/// How one block moved, sub-pixel: coarse to fine over three sizes.
#[allow(clippy::cast_precision_loss)]
fn block_shift(levels: &[[Plane; 2]; 3], centre: (i64, i64)) -> Option<(f32, f32)> {
    let [full, half, quarter] = levels;
    let coarse = best_shift(
        &quarter[0],
        &quarter[1],
        (centre.0 / 4, centre.1 / 4),
        (0, 0),
        COARSE_SEARCH,
        PATCH / 4 + 1,
    )?;
    let middle = best_shift(
        &half[0],
        &half[1],
        (centre.0 / 2, centre.1 / 2),
        (coarse.0 * 2, coarse.1 * 2),
        2,
        PATCH / 2 + 1,
    )?;
    let (dx, dy) = best_shift(
        &full[0],
        &full[1],
        centre,
        (middle.0 * 2, middle.1 * 2),
        2,
        PATCH,
    )?;
    let error = |sx, sy| sad(&full[0], &full[1], centre, (sx, sy), PATCH);
    let at = error(dx, dy)?;
    let fraction = |before: Option<u64>, after: Option<u64>| match (before, after) {
        (Some(before), Some(after)) => parabola(before, at, after),
        _ => 0.0,
    };
    Some((
        dx as f32 + fraction(error(dx - 1, dy), error(dx + 1, dy)),
        dy as f32 + fraction(error(dx, dy - 1), error(dx, dy + 1)),
    ))
}

/// Fits a shift and a small turn to block movements, by consensus: the
/// movement most blocks agree with is the start, and blocks that disagree
/// (a passing car, a waving hand, a mismatch) are left out. Each entry is a
/// block's position from the centre and its movement. `None` with fewer
/// than three blocks that agree.
#[allow(clippy::cast_precision_loss)]
fn fit(blocks: &[[f32; 4]]) -> Option<FrameMotion> {
    let agrees = |motion: FrameMotion, [x, y, u, v]: [f32; 4]| {
        let (pu, pv) = (motion.dx - motion.angle * y, motion.dy + motion.angle * x);
        (u - pu).hypot(v - pv) <= AGREE + TURN_ALLOWANCE * x.hypot(y)
    };
    let as_shift = |block: &[f32; 4]| FrameMotion {
        dx: block[2],
        dy: block[3],
        angle: 0.0,
    };
    let start = blocks.iter().max_by_key(|candidate| {
        let shift = as_shift(candidate);
        blocks.iter().filter(|block| agrees(shift, **block)).count()
    })?;
    let mut motion = as_shift(start);
    let mut inliers: Vec<bool> = blocks.iter().map(|block| agrees(motion, *block)).collect();
    for _ in 0..4 {
        let kept: Vec<&[f32; 4]> = blocks
            .iter()
            .zip(&inliers)
            .filter_map(|(block, keep)| keep.then_some(block))
            .collect();
        if kept.len() < 3 {
            return None;
        }
        let count = kept.len() as f32;
        let mean = |index: usize| kept.iter().map(|block| block[index]).sum::<f32>() / count;
        let (px, py, ux, uy) = (mean(0), mean(1), mean(2), mean(3));
        let (mut turn, mut spread) = (0.0, 0.0);
        for [x, y, u, v] in kept.iter().copied().copied() {
            let (qx, qy) = (x - px, y - py);
            turn += (u - ux) * -qy + (v - uy) * qx;
            spread += qx * qx + qy * qy;
        }
        let angle = if spread > f32::EPSILON {
            turn / spread
        } else {
            0.0
        };
        motion = FrameMotion {
            dx: ux + angle * py,
            dy: uy - angle * px,
            angle,
        };
        let next: Vec<bool> = blocks.iter().map(|block| agrees(motion, *block)).collect();
        if next == inliers {
            break;
        }
        inliers = next;
    }
    Some(motion)
}

/// How the picture moved from `previous` to `current`, two equal-sized
/// grey frames, or no movement when too little in them can be matched (a
/// flat sky, a fade to black).
///
/// # Errors
///
/// Returns [`TrackingError`] for malformed frames, frames of different
/// sizes, or frames under 64 × 48 pixels.
// Picture sizes and grid positions are far below 2^52.
#[allow(clippy::cast_precision_loss)]
pub fn estimate_motion(
    previous: GrayFrame<'_>,
    current: GrayFrame<'_>,
) -> Result<FrameMotion, TrackingError> {
    GrayFrame::new(previous.width, previous.height, previous.pixels)?;
    GrayFrame::new(current.width, current.height, current.pixels)?;
    if (previous.width, previous.height) != (current.width, current.height) {
        return Err(TrackingError::FrameSizeMismatch);
    }
    if previous.width < 64 || previous.height < 48 {
        return Err(TrackingError::InvalidFrame);
    }
    let full = [Plane::from_frame(previous), Plane::from_frame(current)];
    let half = [full[0].half(), full[1].half()];
    let quarter = [half[0].half(), half[1].half()];
    let levels = [full, half, quarter];
    let (width, height) = (levels[0][0].width as f64, levels[0][0].height as f64);
    let mut blocks = Vec::new();
    for row in 0..GRID.1 {
        for column in 0..GRID.0 {
            // Cells over the middle 80%, away from the edges that move out
            // of the picture; in each, the most corner-like of nine spots.
            let Some((strength, centre)) = (0..9)
                .map(|spot| {
                    let across = 0.1
                        + 0.8 * (column as f64 + 0.25 + 0.25 * f64::from(spot % 3)) / GRID.0 as f64;
                    let down = 0.1
                        + 0.8 * (row as f64 + 0.25 + 0.25 * f64::from(spot / 3)) / GRID.1 as f64;
                    #[allow(clippy::cast_possible_truncation)]
                    let centre = ((width * across) as i64, (height * down) as i64);
                    (corner_strength(&levels[0][0], centre, PATCH), centre)
                })
                .max_by(|a, b| a.0.total_cmp(&b.0))
            else {
                continue;
            };
            if strength < MIN_CORNER {
                continue;
            }
            if let Some((u, v)) = block_shift(&levels, centre) {
                #[allow(clippy::cast_possible_truncation)]
                blocks.push([
                    (centre.0 as f64 - width / 2.0) as f32,
                    (centre.1 as f64 - height / 2.0) as f32,
                    u,
                    v,
                ]);
            }
        }
    }
    Ok(fit(&blocks).unwrap_or_default())
}

/// The camera path: where each frame's content sits relative to the first,
/// adding up the movement between frames. `motions[i]` is the movement into
/// frame `i + 1`.
#[must_use]
pub fn camera_path(motions: &[FrameMotion]) -> Vec<[f32; 3]> {
    let mut path = Vec::with_capacity(motions.len() + 1);
    let mut at = [0.0_f32; 3];
    path.push(at);
    for motion in motions {
        at = [at[0] + motion.dx, at[1] + motion.dy, at[2] + motion.angle];
        path.push(at);
    }
    path
}

/// Where a straight line fitted to `points` (one channel each, at indices
/// 0, 1, ...) is at index `at`.
#[allow(clippy::cast_precision_loss)]
fn line_at(points: &[[f32; 3]], at: f32) -> [f32; 3] {
    let count = points.len() as f32;
    let mean_index = (count - 1.0) / 2.0;
    let spread: f32 = (0..points.len())
        .map(|index| (index as f32 - mean_index).powi(2))
        .sum();
    let mut value = [0.0; 3];
    for (channel, value) in value.iter_mut().enumerate() {
        let mean = points.iter().map(|point| point[channel]).sum::<f32>() / count;
        let slope = if spread > 0.0 {
            points
                .iter()
                .enumerate()
                .map(|(index, point)| (index as f32 - mean_index) * (point[channel] - mean))
                .sum::<f32>()
                / spread
        } else {
            0.0
        };
        *value = mean + slope * (at - mean_index);
    }
    value
}

/// `path` smoothed with a Gaussian of `sigma` frames. Past either end the
/// path is reflected about a straight line fitted to the frames near that
/// end, so a steady pan carries on rather than slowing into the ends, and
/// a shaken end frame does not pull its neighbours.
#[must_use]
pub fn smooth_path(path: &[[f32; 3]], sigma: f32) -> Vec<[f32; 3]> {
    if path.len() < 2 || sigma < 0.5 {
        return path.to_vec();
    }
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let radius = (sigma * 3.0).ceil() as usize;
    let weights: Vec<f32> = (0..=radius)
        .map(|k| {
            #[allow(clippy::cast_precision_loss)]
            let k = k as f32;
            (-(k * k) / (2.0 * sigma * sigma)).exp()
        })
        .collect();
    let last = path.len() - 1;
    let reach = path.len().min(radius + 1);
    let first_anchor = line_at(&path[..reach], 0.0);
    #[allow(clippy::cast_precision_loss)]
    let last_anchor = line_at(&path[path.len() - reach..], (reach - 1) as f32);
    let sample = |index: isize| -> [f32; 3] {
        let reflect = |mirror: [f32; 3], at: usize| {
            let point = path[at.min(last)];
            [
                2.0 * mirror[0] - point[0],
                2.0 * mirror[1] - point[1],
                2.0 * mirror[2] - point[2],
            ]
        };
        match usize::try_from(index) {
            Err(_) => reflect(first_anchor, index.unsigned_abs()),
            Ok(at) if at > last => reflect(last_anchor, (2 * last).saturating_sub(at)),
            Ok(at) => path[at],
        }
    };
    (0..path.len())
        .map(|index| {
            let mut sum = [0.0_f32; 3];
            let mut total = 0.0;
            for (k, weight) in weights.iter().enumerate() {
                let offsets: &[isize] = if k == 0 { &[0] } else { &[-1, 1] };
                for sign in offsets {
                    let at = isize::try_from(index).unwrap_or(isize::MAX)
                        + sign * isize::try_from(k).unwrap_or(0);
                    let point = sample(at);
                    for (sum, value) in sum.iter_mut().zip(point) {
                        *sum += weight * value;
                    }
                    total += weight;
                }
            }
            sum.map(|value| value / total)
        })
        .collect()
}

/// Each frame's correction: what moves its content from where the camera
/// put it to where the smoothed path says it belongs.
#[must_use]
pub fn corrections(path: &[[f32; 3]], sigma: f32) -> Vec<FrameMotion> {
    smooth_path(path, sigma)
        .into_iter()
        .zip(path)
        .map(|(smooth, actual)| FrameMotion {
            dx: smooth[0] - actual[0],
            dy: smooth[1] - actual[1],
            angle: smooth[2] - actual[2],
        })
        .collect()
}

/// The smallest zoom about the centre that keeps a `width` × `height`
/// picture covering its own frame under every correction, from 1 up to
/// [`MAX_CROP_ZOOM`].
#[must_use]
pub fn crop_zoom(corrections: &[FrameMotion], width: f32, height: f32) -> f32 {
    let (half_width, half_height) = (width / 2.0, height / 2.0);
    if half_width <= 0.0 || half_height <= 0.0 {
        return 1.0;
    }
    let mut zoom = 1.0_f32;
    for correction in corrections {
        let (sin, cos) = correction.angle.sin_cos();
        for (x, y) in [
            (-half_width, -half_height),
            (half_width, -half_height),
            (half_width, half_height),
            (-half_width, half_height),
        ] {
            // The frame's corner, taken back through the correction into
            // the picture, must lie inside the zoomed picture.
            let (vx, vy) = (x - correction.dx, y - correction.dy);
            let (sx, sy) = (cos * vx + sin * vy, -sin * vx + cos * vy);
            zoom = zoom.max(sx.abs() / half_width).max(sy.abs() / half_height);
        }
    }
    zoom.min(MAX_CROP_ZOOM)
}

#[cfg(test)]
mod tests {
    use super::*;

    type TestResult = Result<(), Box<dyn std::error::Error>>;

    /// A smooth texture sampled at (`x`, `y`), so sub-pixel shifts show.
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    fn texture(x: f32, y: f32) -> u8 {
        let value = 128.0
            + 50.0 * (x * 0.21).sin() * (y * 0.17).cos()
            + 40.0 * (x * 0.07 + y * 0.11).sin()
            + 25.0 * ((x - y) * 0.31).cos();
        value.clamp(0.0, 255.0) as u8
    }

    /// A 320 × 180 frame of the texture shifted by (`dx`, `dy`) and turned
    /// clockwise by `angle` about the centre.
    #[allow(clippy::cast_precision_loss)]
    fn frame(dx: f32, dy: f32, angle: f32) -> Vec<u8> {
        let (width, height) = (320_usize, 180_usize);
        let (sin, cos) = angle.sin_cos();
        let mut pixels = Vec::with_capacity(width * height);
        for y in 0..height {
            for x in 0..width {
                // Where this output pixel came from in the unmoved texture.
                let (px, py) = (
                    x as f32 - width as f32 / 2.0 - dx,
                    y as f32 - height as f32 / 2.0 - dy,
                );
                let (sx, sy) = (cos * px + sin * py, -sin * px + cos * py);
                pixels.push(texture(sx, sy));
            }
        }
        pixels
    }

    fn measure(before: &[u8], after: &[u8]) -> Result<FrameMotion, TrackingError> {
        estimate_motion(
            GrayFrame::new(320, 180, before)?,
            GrayFrame::new(320, 180, after)?,
        )
    }

    #[test]
    fn a_shift_is_measured_to_a_fraction_of_a_pixel() -> TestResult {
        let motion = measure(&frame(0.0, 0.0, 0.0), &frame(6.4, -3.3, 0.0))?;
        assert!((motion.dx - 6.4).abs() < 0.25, "{motion:?}");
        assert!((motion.dy + 3.3).abs() < 0.25, "{motion:?}");
        assert!(motion.angle.abs() < 0.003, "{motion:?}");
        // Past the coarse search the shift is still found.
        let far = measure(&frame(0.0, 0.0, 0.0), &frame(-25.0, 14.0, 0.0))?;
        assert!(
            (far.dx + 25.0).abs() < 0.4 && (far.dy - 14.0).abs() < 0.4,
            "{far:?}"
        );
        Ok(())
    }

    #[test]
    fn a_turn_is_measured() -> TestResult {
        let motion = measure(&frame(0.0, 0.0, 0.0), &frame(2.0, 1.0, 0.02))?;
        assert!((motion.angle - 0.02).abs() < 0.003, "{motion:?}");
        assert!(
            (motion.dx - 2.0).abs() < 0.4 && (motion.dy - 1.0).abs() < 0.4,
            "{motion:?}"
        );
        Ok(())
    }

    #[test]
    fn a_flat_picture_has_no_motion() -> TestResult {
        let flat = vec![90_u8; 320 * 180];
        assert_eq!(measure(&flat, &flat)?, FrameMotion::default());
        assert_eq!(
            estimate_motion(
                GrayFrame::new(32, 32, &[0; 1024])?,
                GrayFrame::new(32, 32, &[0; 1024])?
            ),
            Err(TrackingError::InvalidFrame)
        );
        Ok(())
    }

    #[test]
    fn a_block_that_moves_on_its_own_is_left_out() {
        // Eleven blocks agree on a shift of (3, 1); one says (20, 20).
        let mut blocks: Vec<[f32; 4]> = (0..11)
            .map(|index| {
                #[allow(clippy::cast_precision_loss)]
                let index = index as f32;
                [index * 20.0 - 100.0, (index % 3.0) * 30.0 - 30.0, 3.0, 1.0]
            })
            .collect();
        blocks.push([0.0, 0.0, 20.0, 20.0]);
        let motion = fit(&blocks).unwrap_or_default();
        assert!(
            (motion.dx - 3.0).abs() < 1e-3 && (motion.dy - 1.0).abs() < 1e-3,
            "{motion:?}"
        );
    }

    #[test]
    fn smoothing_keeps_a_pan_and_removes_shake() {
        // A steady pan of 2 pixels a frame with a 3-pixel shake on top.
        let motions: Vec<FrameMotion> = (0..120)
            .map(|index| FrameMotion {
                dx: 2.0 + if index % 2 == 0 { 3.0 } else { -3.0 },
                dy: 0.0,
                angle: 0.0,
            })
            .collect();
        let path = camera_path(&motions);
        let fixes = corrections(&path, 10.0);
        // The shake goes everywhere, the ends included.
        for (index, (point, fix)) in path.iter().zip(&fixes).enumerate() {
            #[allow(clippy::cast_precision_loss)]
            let pan = 2.0 * index as f32;
            // Corrected, each frame sits within half a pixel of the pan.
            assert!(
                (point[0] + fix.dx - pan - 1.5).abs() < 0.5,
                "frame {index}: {point:?} {fix:?}"
            );
        }
        // No smoothing, no correction.
        assert!(
            corrections(&path, 0.0)
                .iter()
                .all(|fix| *fix == FrameMotion::default())
        );
    }

    #[test]
    fn the_crop_zoom_covers_every_correction() {
        assert!((crop_zoom(&[FrameMotion::default()], 320.0, 180.0) - 1.0).abs() < 1e-6);
        // A 16-pixel shift of a 320-wide picture opens 16 pixels at one
        // edge, so the half-width of 160 must reach 176.
        let shift = FrameMotion {
            dx: 16.0,
            dy: 0.0,
            angle: 0.0,
        };
        assert!((crop_zoom(&[shift], 320.0, 180.0) - 1.1).abs() < 1e-4);
        // A turn needs more than nothing, and the zoom is capped.
        let turn = FrameMotion {
            dx: 0.0,
            dy: 0.0,
            angle: 0.05,
        };
        assert!(crop_zoom(&[turn], 320.0, 180.0) > 1.05);
        let wild = FrameMotion {
            dx: 400.0,
            dy: 0.0,
            angle: 0.0,
        };
        assert!((crop_zoom(&[wild], 320.0, 180.0) - MAX_CROP_ZOOM).abs() < 1e-6);
    }
}
