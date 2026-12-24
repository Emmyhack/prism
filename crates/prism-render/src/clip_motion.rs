//! The second half of the clip transform on the CPU, for continuous
//! playback of keyframed clips (`docs/QUESTIONS.md`, "Keyframed visual
//! motion during continuous playback").
//!
//! [`crate::ffmpeg_clip_transform_filter`] scales, rotates, fades and
//! positions a clip's layer with `FFmpeg`'s `scale`, `rotate`,
//! `colorchannelmixer` and `overlay`, then the Program monitor lays it over
//! black. [`composite_clip_layer`] does the same to a layer decoded once by
//! [`crate::ffmpeg_clip_layer_filter`], following those filters' arithmetic:
//! `scale` truncates its size and resamples with a bicubic kernel, `rotate`
//! steps through 16.16 fixed-point coordinates with bilinear sampling,
//! `colorchannelmixer` multiplies alpha, and `overlay` truncates its offset
//! and mixes with `FAST_DIV255`.

use prism_project::ClipTransform;

/// An RGBA picture.
struct Picture {
    width: usize,
    height: usize,
    rgba: Vec<u8>,
}

/// Lays `layer` (RGBA, `layer_size`) on an opaque black `canvas`-sized
/// frame, scaled, rotated, faded and positioned by `transform`, as the
/// Program monitor shows the second half of the clip transform. Crop and
/// anchor were applied when the layer was made. Returns the RGBA frame, or
/// black when the layer is empty or the wrong size.
#[must_use]
pub fn composite_clip_layer(
    layer: &[u8],
    layer_size: (usize, usize),
    transform: ClipTransform,
    canvas: (usize, usize),
) -> Vec<u8> {
    let (width, height) = canvas;
    let mut frame = [0, 0, 0, 255].repeat(width * height);
    let (layer_width, layer_height) = layer_size;
    if layer_width == 0 || layer_height == 0 || layer.len() != layer_width * layer_height * 4 {
        return frame;
    }
    let picture = Picture {
        width: layer_width,
        height: layer_height,
        rgba: layer.to_vec(),
    };
    let scaled = scale(picture, transform.scale_x, transform.scale_y);
    let mut rotated = rotate(&scaled, f64::from(transform.rotation_degrees).to_radians());
    fade(&mut rotated, transform.opacity);
    overlay(
        &mut frame,
        canvas,
        &rotated,
        (transform.position_x, transform.position_y),
    );
    frame
}

/// Lays `layer` (RGBA, `layer_size`) on a transparent `canvas`-sized frame,
/// scaled, rotated, faded and positioned by `transform`, as a stacked
/// Program layer is made (`FFmpeg`'s `overlay` onto `color=black@0`, which
/// keeps each covered pixel's colour and its faded alpha). Crop and anchor
/// were applied when the layer was made. Returns the RGBA frame, or a
/// transparent one when the layer is empty or the wrong size.
#[must_use]
pub fn place_clip_layer(
    layer: &[u8],
    layer_size: (usize, usize),
    transform: ClipTransform,
    canvas: (usize, usize),
) -> Vec<u8> {
    let (width, height) = canvas;
    let mut frame = vec![0; width * height * 4];
    let (layer_width, layer_height) = layer_size;
    if layer_width == 0 || layer_height == 0 || layer.len() != layer_width * layer_height * 4 {
        return frame;
    }
    let picture = Picture {
        width: layer_width,
        height: layer_height,
        rgba: layer.to_vec(),
    };
    let scaled = scale(picture, transform.scale_x, transform.scale_y);
    let mut rotated = rotate(&scaled, f64::from(transform.rotation_degrees).to_radians());
    fade(&mut rotated, transform.opacity);
    let (left, top) = placement_offset(
        canvas,
        (rotated.width, rotated.height),
        (transform.position_x, transform.position_y),
    );
    for (ly, row) in rotated.rgba.chunks_exact(rotated.width * 4).enumerate() {
        let Some(y) = canvas_index(top, ly, height) else {
            continue;
        };
        for (lx, pixel) in row.chunks_exact(4).enumerate() {
            let Some(x) = canvas_index(left, lx, width) else {
                continue;
            };
            if pixel[3] != 0 {
                let target = (y * width + x) * 4;
                frame[target..target + 4].copy_from_slice(pixel);
            }
        }
    }
    frame
}

/// Where `overlay=x=(W-w)/2+px:y=(H-h)/2+py` puts a `layer`-sized picture
/// on `canvas`: the left and top offsets, each truncated.
#[must_use]
#[allow(clippy::cast_possible_truncation, clippy::cast_precision_loss)]
pub fn placement_offset(
    canvas: (usize, usize),
    layer: (usize, usize),
    position: (f32, f32),
) -> (i64, i64) {
    let offset = |canvas: usize, size: usize, shift: f32| {
        ((canvas as f64 - size as f64) / 2.0 + f64::from(shift)) as i64
    };
    (
        offset(canvas.0, layer.0, position.0),
        offset(canvas.1, layer.1, position.1),
    )
}

/// The alpha `colorchannelmixer=aa=opacity` leaves of `alpha`.
#[must_use]
pub fn faded_alpha(alpha: u8, opacity: f32) -> u8 {
    if (opacity - 1.0).abs() < f32::EPSILON {
        alpha
    } else {
        to_byte(f64::from(alpha) * f64::from(opacity))
    }
}

/// The canvas index of layer index `index` placed at `offset`, if it is on
/// a canvas `size` long.
fn canvas_index(offset: i64, index: usize, size: usize) -> Option<usize> {
    let at = offset.checked_add(i64::try_from(index).ok()?)?;
    usize::try_from(at).ok().filter(|at| *at < size)
}

/// The size `scale=iw*factor` gives a side `size` long.
#[must_use]
pub fn scaled_size_of(size: usize, factor: f32) -> usize {
    scaled_size(size, factor)
}

/// For each output sample, the first input sample and the normalised
/// bicubic weights the CPU scale uses, from `input` to `output` samples.
#[must_use]
pub fn cubic_taps(input: usize, output: usize) -> Vec<(usize, Vec<f32>)> {
    taps(input, output)
}

/// The 16.16 fixed-point stepping `rotate` uses for one picture: output
/// size, per-step increments and the coordinates of output (0, 0).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RotationSteps {
    /// Output width.
    pub width: i64,
    /// Output height.
    pub height: i64,
    /// `cos(angle)` in 16.16.
    pub cos: i64,
    /// `sin(angle)` in 16.16.
    pub sin: i64,
    /// Input x of output (0, 0), in 16.16.
    pub origin_x: i64,
    /// Input y of output (0, 0), in 16.16.
    pub origin_y: i64,
}

/// [`RotationSteps`] for a `width` × `height` picture turned `angle`
/// radians clockwise; `None` for no turn.
#[must_use]
#[allow(
    clippy::cast_possible_truncation,
    clippy::cast_precision_loss,
    clippy::similar_names
)]
pub fn rotation_steps(width: usize, height: usize, angle: f64) -> Option<RotationSteps> {
    if angle == 0.0 {
        return None;
    }
    let (in_width, in_height) = (i64::try_from(width).ok()?, i64::try_from(height).ok()?);
    let (sin, cos) = angle.sin_cos();
    let rotated_width = sin.abs() * in_height as f64 + cos.abs() * in_width as f64;
    let rotated_height = sin.abs() * in_width as f64 + cos.abs() * in_height as f64;
    let out_width = ((rotated_width + 0.5) as i64).max(1);
    let out_height = ((rotated_height + 0.5) as i64).max(1);
    let c = (cos * FIXP as f64) as i64;
    let s = (sin * FIXP as f64) as i64;
    let xi = -(out_width - 1) * c / 2;
    let yi = (out_width - 1) * s / 2;
    let xprime0 = -(out_height - 1) * s / 2;
    let yprime0 = -(out_height - 1) * c / 2;
    Some(RotationSteps {
        width: out_width,
        height: out_height,
        cos: c,
        sin: s,
        origin_x: xprime0 + xi + FIXP * (in_width - 1) / 2,
        origin_y: yprime0 + yi + FIXP * (in_height - 1) / 2,
    })
}

/// `scale=iw*sx:ih*sy`: the expression is truncated, and a zero result keeps
/// the input size.
#[allow(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::cast_precision_loss
)]
fn scaled_size(size: usize, factor: f32) -> usize {
    let value = (size as f64 * f64::from(factor)) as i64;
    if value <= 0 { size } else { value as usize }
}

/// Bicubic kernel with `swscale`'s default parameters (B = 0, C = 0.6).
fn cubic(x: f64) -> f64 {
    const A: f64 = -0.6;
    let x = x.abs();
    if x < 1.0 {
        ((A + 2.0) * x - (A + 3.0)) * x * x + 1.0
    } else if x < 2.0 {
        (((x - 5.0) * x + 8.0) * x - 4.0) * A
    } else {
        0.0
    }
}

/// For each output index, the first input index and normalised weights of
/// a resampling from `input` to `output` samples, centres aligned and the
/// kernel widened when shrinking.
#[allow(
    clippy::cast_possible_truncation,
    clippy::cast_precision_loss,
    clippy::cast_sign_loss,
    clippy::cast_possible_wrap
)]
fn taps(input: usize, output: usize) -> Vec<(usize, Vec<f32>)> {
    let ratio = input as f64 / output as f64;
    let stretch = ratio.max(1.0);
    let radius = 2.0 * stretch;
    let last_index = input as i64 - 1;
    (0..output)
        .map(|index| {
            let centre = (index as f64 + 0.5) * ratio - 0.5;
            let first = (centre - radius).ceil() as i64;
            let last = (centre + radius).floor() as i64;
            let low = first.clamp(0, last_index);
            let high = last.clamp(0, last_index);
            let mut weights = vec![0.0_f64; (high - low + 1) as usize];
            for tap in first..=last {
                let clamped = tap.clamp(0, last_index);
                weights[(clamped - low) as usize] += cubic((tap as f64 - centre) / stretch);
            }
            let total: f64 = weights.iter().sum();
            let weights = weights
                .into_iter()
                .map(|weight| {
                    if total.abs() > f64::EPSILON {
                        (weight / total) as f32
                    } else {
                        weight as f32
                    }
                })
                .collect();
            (low as usize, weights)
        })
        .collect()
}

/// Runs `fill` on each `row_bytes`-long row of `rows` (with its index),
/// split across the machine's cores.
fn parallel_rows<T: Send>(rows: &mut [T], row_len: usize, fill: impl Fn(usize, &mut [T]) + Sync) {
    if row_len == 0 || rows.is_empty() {
        return;
    }
    let count = rows.len() / row_len;
    let threads = std::thread::available_parallelism()
        .map_or(1, std::num::NonZeroUsize::get)
        .min(count)
        .max(1);
    let per_thread = count.div_ceil(threads);
    std::thread::scope(|scope| {
        for (band, chunk) in rows.chunks_mut(per_thread * row_len).enumerate() {
            let fill = &fill;
            scope.spawn(move || {
                for (offset, row) in chunk.chunks_mut(row_len).enumerate() {
                    fill(band * per_thread + offset, row);
                }
            });
        }
    });
}

#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
fn to_byte(value: f64) -> u8 {
    value.round().clamp(0.0, 255.0) as u8
}

#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
fn to_byte32(value: f32) -> u8 {
    value.round().clamp(0.0, 255.0) as u8
}

fn scale(picture: Picture, factor_x: f32, factor_y: f32) -> Picture {
    let width = scaled_size(picture.width, factor_x);
    let height = scaled_size(picture.height, factor_y);
    if (width, height) == (picture.width, picture.height) {
        return picture;
    }
    // Horizontal pass into floats, then vertical.
    let columns = taps(picture.width, width);
    let mut wide = vec![0.0_f32; width * picture.height * 4];
    parallel_rows(&mut wide, width * 4, |y, out| {
        let row = &picture.rgba[y * picture.width * 4..(y + 1) * picture.width * 4];
        for (x, (first, weights)) in columns.iter().enumerate() {
            let mut sum = [0.0_f32; 4];
            for (offset, weight) in weights.iter().enumerate() {
                let pixel = &row[(first + offset) * 4..(first + offset) * 4 + 4];
                for channel in 0..4 {
                    sum[channel] += f32::from(pixel[channel]) * weight;
                }
            }
            out[x * 4..x * 4 + 4].copy_from_slice(&sum);
        }
    });
    let rows = taps(picture.height, height);
    let mut rgba = vec![0; width * height * 4];
    parallel_rows(&mut rgba, width * 4, |y, out| {
        let (first, weights) = &rows[y];
        let mut sums = vec![0.0_f32; width * 4];
        for (offset, weight) in weights.iter().enumerate() {
            let source = &wide[(first + offset) * width * 4..(first + offset + 1) * width * 4];
            for (sum, value) in sums.iter_mut().zip(source) {
                *sum += value * weight;
            }
        }
        for (byte, sum) in out.iter_mut().zip(sums) {
            *byte = to_byte32(sum);
        }
    });
    Picture {
        width,
        height,
        rgba,
    }
}

const FIXP: i64 = 1 << 16;

/// `rotate=a:ow=rotw(a):oh=roth(a):c=none`, clockwise for positive `angle`.
#[allow(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::cast_precision_loss,
    clippy::cast_possible_wrap,
    clippy::similar_names,
    clippy::many_single_char_names
)]
fn rotate(picture: &Picture, angle: f64) -> Picture {
    let Some(steps) = rotation_steps(picture.width, picture.height, angle) else {
        return Picture {
            width: picture.width,
            height: picture.height,
            rgba: picture.rgba.clone(),
        };
    };
    let (in_width, in_height) = (picture.width as i64, picture.height as i64);
    let (out_width, out_height, c, s) = (steps.width, steps.height, steps.cos, steps.sin);
    let mut rgba = vec![0; (out_width * out_height * 4) as usize];
    let (max_x, max_y) = (in_width - 1, in_height - 1);
    let source = &picture.rgba;
    parallel_rows(&mut rgba, (out_width * 4) as usize, |row, out| {
        let j = row as i64;
        let mut x = steps.origin_x + j * s;
        let mut y = steps.origin_y + j * c;
        for i in 0..out_width {
            let (x1, y1) = (x >> 16, y >> 16);
            if x1 >= -1 && x1 <= in_width && y1 >= -1 && y1 <= in_height {
                let int_x = x1.clamp(0, max_x);
                let int_y = y1.clamp(0, max_y);
                let frac_x = x & 0xFFFF;
                let frac_y = y & 0xFFFF;
                let int_x1 = (int_x + 1).min(max_x);
                let int_y1 = (int_y + 1).min(max_y);
                let at = |px: i64, py: i64| ((py * in_width + px) * 4) as usize;
                let (p00, p01, p10, p11) = (
                    at(int_x, int_y),
                    at(int_x1, int_y),
                    at(int_x, int_y1),
                    at(int_x1, int_y1),
                );
                let target = (i * 4) as usize;
                for channel in 0..4 {
                    let s0 = (FIXP - frac_x) * i64::from(source[p00 + channel])
                        + frac_x * i64::from(source[p01 + channel]);
                    let s1 = (FIXP - frac_x) * i64::from(source[p10 + channel])
                        + frac_x * i64::from(source[p11 + channel]);
                    out[target + channel] = (((FIXP - frac_y) * s0 + frac_y * s1) >> 32) as u8;
                }
            }
            x += c;
            y -= s;
        }
    });
    Picture {
        width: out_width as usize,
        height: out_height as usize,
        rgba,
    }
}

/// `colorchannelmixer=aa=opacity`.
fn fade(picture: &mut Picture, opacity: f32) {
    if (opacity - 1.0).abs() < f32::EPSILON {
        return;
    }
    for alpha in picture.rgba.iter_mut().skip(3).step_by(4) {
        *alpha = faded_alpha(*alpha, opacity);
    }
}

/// `FFmpeg`'s rounded division by 255.
const fn div255(value: u32) -> u32 {
    ((value + 128) * 257) >> 16
}

/// The layer laid on the transparent canvas at `x=(W-w)/2+px:y=(H-h)/2+py`
/// (each truncated), which the Program monitor lays over black: each
/// colour channel becomes `colour * alpha / 255`.
#[allow(
    clippy::cast_possible_truncation,
    clippy::cast_precision_loss,
    clippy::cast_possible_wrap,
    clippy::cast_sign_loss
)]
fn overlay(
    frame: &mut [u8],
    (width, height): (usize, usize),
    layer: &Picture,
    position: (f32, f32),
) {
    let offset = |canvas: usize, size: usize, shift: f32| {
        ((canvas as f64 - size as f64) / 2.0 + f64::from(shift)) as i64
    };
    let left = offset(width, layer.width, position.0);
    let top = offset(height, layer.height, position.1);
    for ly in 0..layer.height as i64 {
        let y = top + ly;
        if y < 0 || y >= height as i64 {
            continue;
        }
        for lx in 0..layer.width as i64 {
            let x = left + lx;
            if x < 0 || x >= width as i64 {
                continue;
            }
            let source = ((ly * layer.width as i64 + lx) * 4) as usize;
            let alpha = u32::from(layer.rgba[source + 3]);
            if alpha == 0 {
                continue;
            }
            let target = ((y * width as i64 + x) * 4) as usize;
            for channel in 0..3 {
                frame[target + channel] =
                    div255(u32::from(layer.rgba[source + channel]) * alpha) as u8;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::composite_clip_layer;
    use prism_project::ClipTransform;

    fn pixel(frame: &[u8], width: usize, x: usize, y: usize) -> [u8; 4] {
        let index = (y * width + x) * 4;
        [
            frame[index],
            frame[index + 1],
            frame[index + 2],
            frame[index + 3],
        ]
    }

    #[test]
    fn an_identity_layer_is_centred_on_black() {
        let layer = [200, 100, 50, 255].repeat(4 * 2);
        let frame = composite_clip_layer(&layer, (4, 2), ClipTransform::default(), (8, 4));
        assert_eq!(pixel(&frame, 8, 0, 0), [0, 0, 0, 255]);
        assert_eq!(pixel(&frame, 8, 2, 1), [200, 100, 50, 255]);
        assert_eq!(pixel(&frame, 8, 5, 2), [200, 100, 50, 255]);
        assert_eq!(pixel(&frame, 8, 6, 2), [0, 0, 0, 255]);
    }

    #[test]
    fn position_opacity_and_scale_move_fade_and_resize_the_layer() {
        let layer = [200, 100, 50, 255].repeat(4 * 4);
        let transform = ClipTransform {
            position_x: 2.0,
            opacity: 0.5,
            ..ClipTransform::default()
        };
        let frame = composite_clip_layer(&layer, (4, 4), transform, (8, 4));
        // Half opacity over black halves the colour.
        assert_eq!(pixel(&frame, 8, 4, 1), [100, 50, 25, 255]);
        assert_eq!(pixel(&frame, 8, 3, 1), [0, 0, 0, 255]);
        let half = ClipTransform {
            scale_x: 0.5,
            scale_y: 0.5,
            ..ClipTransform::default()
        };
        let frame = composite_clip_layer(&layer, (4, 4), half, (8, 4));
        // 2 x 2 in the middle: columns 3 and 4, rows 1 and 2.
        assert_eq!(pixel(&frame, 8, 3, 1), [200, 100, 50, 255]);
        assert_eq!(pixel(&frame, 8, 2, 1), [0, 0, 0, 255]);
        assert_eq!(pixel(&frame, 8, 3, 0), [0, 0, 0, 255]);
    }

    #[test]
    fn a_quarter_turn_swaps_the_layers_sides() {
        // A 6 x 2 bar turned 90 degrees stands 2 wide and 6 tall.
        let layer = [255, 255, 255, 255].repeat(6 * 2);
        let transform = ClipTransform {
            rotation_degrees: 90.0,
            ..ClipTransform::default()
        };
        let frame = composite_clip_layer(&layer, (6, 2), transform, (8, 8));
        assert_eq!(pixel(&frame, 8, 3, 1)[0], 255);
        assert_eq!(pixel(&frame, 8, 4, 6)[0], 255);
        assert_eq!(pixel(&frame, 8, 1, 3)[0], 0);
        assert_eq!(pixel(&frame, 8, 6, 3)[0], 0);
    }
}

#[cfg(test)]
mod timing {
    use super::composite_clip_layer;
    use prism_project::ClipTransform;

    #[test]
    #[ignore = "timing; run in release with --nocapture"]
    fn a_1080p_frame_composites_within_budget() {
        let layer = [90, 120, 200, 255].repeat(1920 * 1080);
        let transform = ClipTransform {
            scale_x: 0.8,
            scale_y: 0.8,
            rotation_degrees: 20.0,
            opacity: 0.7,
            position_x: 40.0,
            ..ClipTransform::default()
        };
        let started = std::time::Instant::now();
        for _ in 0..10 {
            let _ = composite_clip_layer(&layer, (1920, 1080), transform, (1920, 1080));
        }
        println!(
            "1080p composite: {:.1} ms",
            started.elapsed().as_secs_f64() * 100.0
        );
    }
}
