//! The corner pin drawn by Prism itself (`docs/QUESTIONS.md`, "Faster
//! corner pin (#546)", part 2): the same arithmetic as the filter graph's
//! corner pin, which is `FFmpeg`'s `perspective` (sense=destination,
//! linear) after a transparent one-pixel border, so the result is the same
//! bytes without `FFmpeg`'s per-pixel expression.

use prism_project::{VideoEffect, VideoEffectKind};

/// Where each pixel of a `width` × `height` picture samples from, in 1/256
/// pixel, for one corner pin. It depends only on the pin and the size, so
/// it is worked out once and used for every frame.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CornerPinMap {
    width: usize,
    height: usize,
    /// Per pixel: across and down, in 1/256 pixel, as `perspective` stores
    /// them before sampling.
    positions: Vec<[i32; 2]>,
}

impl CornerPinMap {
    /// The map for `corners` (top left, top right, bottom left, bottom
    /// right, as fractions of the width and height) on a picture of
    /// `width` × `height`.
    #[must_use]
    pub fn new(corners: [f32; 8], width: usize, height: usize) -> Self {
        let coefficients = coefficients(corners, width, height);
        let [x0, x1, x2, x3, x4, x5, x6, x7, x8] = coefficients;
        let mut positions = Vec::with_capacity(width * height);
        for y in 0..height {
            #[allow(clippy::cast_precision_loss)]
            let y = y as f64;
            for x in 0..width {
                #[allow(clippy::cast_precision_loss)]
                let x = x as f64;
                let denominator = x6 * x + x7 * y + x8;
                positions.push([
                    lrint(256.0 * (x0 * x + x1 * y + x2) / denominator),
                    lrint(256.0 * (x3 * x + x4 * y + x5) / denominator),
                ]);
            }
        }
        Self {
            width,
            height,
            positions,
        }
    }

    /// The picture's width.
    #[must_use]
    pub const fn width(&self) -> usize {
        self.width
    }

    /// The picture's height.
    #[must_use]
    pub const fn height(&self) -> usize {
        self.height
    }

    /// `rgba` with its outermost pixels made transparent and its corners
    /// moved. `None` when `rgba` is not a picture of the map's size.
    #[must_use]
    pub fn apply(&self, rgba: &[u8]) -> Option<Vec<u8>> {
        let (width, height) = (self.width, self.height);
        if width == 0 || height == 0 || rgba.len() != width * height * 4 {
            return None;
        }
        let mut source = rgba.to_vec();
        clear_border(&mut source, width, height);
        let mut out = vec![0; source.len()];
        let (last_x, last_y) = (width - 1, height - 1);
        let pixel =
            |x: usize, y: usize, channel: usize| u32::from(source[(y * width + x) * 4 + channel]);
        for (index, [across, down]) in self.positions.iter().enumerate() {
            let (u, v) = (across >> 8, down >> 8);
            let (sub_u, sub_v) = (across & 255, down & 255);
            // Inside, both neighbours are sampled; on or past an edge,
            // `perspective` takes the edge pixel and drops that axis's
            // weight. The weights are whole 256ths, so dropping one keeps
            // its rounding identical.
            let (x, dx, sub_u) = clamp(u, sub_u, last_x);
            let (y, dy, sub_v) = clamp(v, sub_v, last_y);
            let (keep_u, keep_v) = (256 - sub_u, 256 - sub_v);
            for channel in 0..4 {
                let top = keep_u * pixel(x, y, channel) + sub_u * pixel(x + dx, y, channel);
                let bottom =
                    keep_u * pixel(x, y + dy, channel) + sub_u * pixel(x + dx, y + dy, channel);
                let sum = keep_v * top + sub_v * bottom;
                out[index * 4 + channel] = u8::try_from((sum + 32_768) >> 16).unwrap_or(u8::MAX);
            }
        }
        Some(out)
    }
}

/// One axis: the pixel to start from, whether the next one is sampled, and
/// the weight of that next one, as `perspective` clamps a position.
fn clamp(position: i32, sub: i32, last: usize) -> (usize, usize, u32) {
    let last_i = i32::try_from(last).unwrap_or(i32::MAX);
    if position >= 0 && position < last_i {
        let start = usize::try_from(position).unwrap_or(0);
        (start, 1, u32::try_from(sub).unwrap_or(0))
    } else if position < 0 {
        (0, 0, 0)
    } else {
        (last, 0, 0)
    }
}

/// The corner pin's transparent one-pixel border (`drawbox` with
/// `t=1:replace=1`), so the area outside the moved picture is transparent
/// rather than smeared edge pixels.
fn clear_border(rgba: &mut [u8], width: usize, height: usize) {
    for y in 0..height {
        for x in 0..width {
            if x == 0 || y == 0 || x == width - 1 || y == height - 1 {
                rgba[(y * width + x) * 4..(y * width + x) * 4 + 4].fill(0);
            }
        }
    }
}

/// `lrint` in the default rounding mode: halves go to the even neighbour.
fn lrint(value: f64) -> i32 {
    #[allow(clippy::cast_possible_truncation)]
    let rounded = value.round_ties_even() as i32;
    rounded
}

/// `perspective`'s coefficients for sense=destination, worked out as its C
/// code does, from the corners as the filter graph writes them (six
/// decimals of the width and height).
fn coefficients(corners: [f32; 8], width: usize, height: usize) -> [f64; 9] {
    #[allow(clippy::cast_precision_loss)]
    let (w, h) = (width as f64, height as f64);
    let written = |value: f32| format!("{value:.6}").parse::<f64>().unwrap_or(0.0);
    let mut r = [[0.0; 2]; 4];
    for (corner, pair) in corners.chunks(2).enumerate() {
        r[corner] = [w * written(pair[0]), h * written(pair[1])];
    }
    let t0 = r[0][0] * (r[3][1] - r[1][1])
        + r[1][0] * (r[0][1] - r[3][1])
        + r[3][0] * (r[1][1] - r[0][1]);
    let t1 = r[1][0] * (r[2][1] - r[3][1])
        + r[2][0] * (r[3][1] - r[1][1])
        + r[3][0] * (r[1][1] - r[2][1]);
    let t2 = r[0][0] * (r[3][1] - r[2][1])
        + r[2][0] * (r[0][1] - r[3][1])
        + r[3][0] * (r[2][1] - r[0][1]);
    let t3 = r[0][0] * (r[1][1] - r[2][1])
        + r[1][0] * (r[2][1] - r[0][1])
        + r[2][0] * (r[0][1] - r[1][1]);
    [
        t0 * t1 * w * (r[2][1] - r[0][1]),
        t0 * t1 * w * (r[0][0] - r[2][0]),
        t0 * t1 * w * (r[0][1] * r[2][0] - r[0][0] * r[2][1]),
        t1 * t2 * h * (r[1][1] - r[0][1]),
        t1 * t2 * h * (r[0][0] - r[1][0]),
        t1 * t2 * h * (r[0][1] * r[1][0] - r[0][0] * r[1][1]),
        t1 * t2 * (r[1][1] - r[0][1]) + t0 * t3 * (r[2][1] - r[3][1]),
        t1 * t2 * (r[0][0] - r[1][0]) + t0 * t3 * (r[3][0] - r[2][0]),
        t1 * t2 * (r[0][1] * r[1][0] - r[0][0] * r[1][1])
            + t0 * t3 * (r[2][0] * r[3][1] - r[2][1] * r[3][0]),
    ]
}

/// How a decoded layer is padded once its corner pin is drawn, as the
/// filter graph pads it after the effects.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum LayerPad {
    /// Centred on an opaque black canvas of this size: a clip with the
    /// default transform (`pad=W:H:(ow-iw)/2:(oh-ih)/2:color=black`).
    Canvas {
        /// Canvas width.
        width: u32,
        /// Canvas height.
        height: u32,
    },
    /// Transparent padding that centres the anchor, as the clip transform's
    /// first half adds it.
    Anchor {
        /// The anchor across, as a fraction of the width.
        anchor_x: f32,
        /// The anchor down, as a fraction of the height.
        anchor_y: f32,
    },
}

/// A layer's corner pin drawn by Prism, then its padding: what a decoder's
/// filter graph would have done after the effects before the pin. The map
/// is worked out for the first frame's size and kept.
#[derive(Clone, Debug, PartialEq)]
pub struct LayerCornerPin {
    corners: [f32; 8],
    pad: LayerPad,
    map: Option<CornerPinMap>,
}

impl LayerCornerPin {
    /// `corners` drawn on each fitted picture, which is then padded.
    #[must_use]
    pub const fn new(corners: [f32; 8], pad: LayerPad) -> Self {
        Self {
            corners,
            pad,
            map: None,
        }
    }

    /// `rgba`, a fitted `width` × `height` picture, pinned and padded, with
    /// its new size. `None` for a malformed picture or a padding `FFmpeg`
    /// would refuse.
    pub fn finish(&mut self, rgba: &[u8], width: u32, height: u32) -> Option<(Vec<u8>, u32, u32)> {
        let (w, h) = (usize::try_from(width).ok()?, usize::try_from(height).ok()?);
        if self
            .map
            .as_ref()
            .is_none_or(|map| (map.width(), map.height()) != (w, h))
        {
            self.map = Some(CornerPinMap::new(self.corners, w, h));
        }
        let pinned = self.map.as_ref()?.apply(rgba)?;
        pad(&pinned, (width, height), self.pad)
    }
}

/// `pad` as `FFmpeg` works out its size and offset: each expression in
/// doubles, truncated to an integer, and an offset that does not fit
/// centred instead.
fn pad(rgba: &[u8], (width, height): (u32, u32), pad: LayerPad) -> Option<(Vec<u8>, u32, u32)> {
    let (in_w, in_h) = (f64::from(width), f64::from(height));
    let written = |value: f32| format!("{value:.9}").parse::<f64>().unwrap_or(0.0);
    #[allow(clippy::cast_possible_truncation)]
    let truncate = |value: f64| value as i64;
    let (out_w, out_h, x, y, fill) = match pad {
        LayerPad::Canvas { width, height } => {
            let (w, h) = (i64::from(width), i64::from(height));
            #[allow(clippy::cast_precision_loss)]
            let (x, y) = (
                truncate((w as f64 - in_w) / 2.0),
                truncate((h as f64 - in_h) / 2.0),
            );
            (w, h, x, y, [0, 0, 0, 255])
        }
        LayerPad::Anchor { anchor_x, anchor_y } => {
            let (ax, ay) = (written(anchor_x), written(anchor_y));
            let w = truncate((2.0 * (in_w * ax).max(in_w * (1.0 - ax))).ceil());
            let h = truncate((2.0 * (in_h * ay).max(in_h * (1.0 - ay))).ceil());
            #[allow(clippy::cast_precision_loss)]
            let (x, y) = (
                truncate(w as f64 / 2.0 - in_w * ax),
                truncate(h as f64 / 2.0 - in_h * ay),
            );
            (w, h, x, y, [0, 0, 0, 0])
        }
    };
    let (in_w, in_h) = (i64::from(width), i64::from(height));
    let x = if x < 0 || x + in_w > out_w {
        (out_w - in_w) / 2
    } else {
        x
    };
    let y = if y < 0 || y + in_h > out_h {
        (out_h - in_h) / 2
    } else {
        y
    };
    if x < 0 || y < 0 || out_w < in_w || out_h < in_h {
        return None;
    }
    let (ow, oh) = (usize::try_from(out_w).ok()?, usize::try_from(out_h).ok()?);
    let (x, y) = (usize::try_from(x).ok()?, usize::try_from(y).ok()?);
    let (iw, ih) = (usize::try_from(in_w).ok()?, usize::try_from(in_h).ok()?);
    let mut out = fill.repeat(ow * oh);
    for row in 0..ih {
        let from = row * iw * 4;
        let to = ((y + row) * ow + x) * 4;
        out[to..to + iw * 4].copy_from_slice(rgba.get(from..from + iw * 4)?);
    }
    Some((out, u32::try_from(ow).ok()?, u32::try_from(oh).ok()?))
}

/// A corner pin Prism can draw itself: the last enabled effect, moved, and
/// not limited by a mask. Returns its corners and the effects before it,
/// which the decoder still applies.
#[must_use]
pub fn native_corner_pin(effects: &[VideoEffect]) -> Option<([f32; 8], Vec<VideoEffect>)> {
    let (last, effect) = effects
        .iter()
        .enumerate()
        .rev()
        .find(|(_, effect)| effect.enabled)?;
    let VideoEffectKind::CornerPin { corners } = effect.kind else {
        return None;
    };
    let moved = corners
        .iter()
        .zip(prism_project::UNPINNED_CORNERS)
        .any(|(value, default)| (value - default).abs() >= 1e-6);
    let limited = effects[..last]
        .iter()
        .rev()
        .find(|effect| effect.enabled)
        .is_some_and(|effect| effect.limits_next);
    (moved && !limited).then(|| (corners, effects[..last].to_vec()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_unmoved_pin_only_clears_the_border() {
        let (width, height) = (6, 4);
        let rgba: Vec<u8> = (0..width * height * 4)
            .map(|i| u8::try_from(i % 251).unwrap_or(0))
            .collect();
        let map = CornerPinMap::new([0.0, 0.0, 1.0, 0.0, 0.0, 1.0, 1.0, 1.0], width, height);
        let out = map.apply(&rgba).unwrap_or_default();
        for y in 0..height {
            for x in 0..width {
                let at = (y * width + x) * 4;
                let border = x == 0 || y == 0 || x == width - 1 || y == height - 1;
                let expected = if border {
                    [0; 4].to_vec()
                } else {
                    rgba[at..at + 4].to_vec()
                };
                assert_eq!(out[at..at + 4], expected[..], "({x}, {y})");
            }
        }
    }

    #[test]
    fn a_picture_of_the_wrong_size_is_refused() {
        let map = CornerPinMap::new([0.0, 0.0, 1.0, 0.0, 0.0, 1.0, 1.0, 1.0], 4, 4);
        assert_eq!(map.apply(&[0; 12]), None);
        assert_eq!((map.width(), map.height()), (4, 4));
    }
}
