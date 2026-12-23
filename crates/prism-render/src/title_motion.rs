//! The pieces of title animation the renderer adds to a drawn title
//! (`docs/QUESTIONS.md`, "Animated titles and credit rolls"): how much
//! text a typewriter shows, and fading and scaling a drawn title as one
//! layer.

#![allow(
    clippy::cast_possible_truncation,
    clippy::cast_precision_loss,
    clippy::cast_sign_loss
)]

use crate::CpuFrame;
use prism_compositor::{BlendMode, Rgba, composite_over};
use prism_project::TitleRevealUnit;

/// How many of `text`'s characters (not counting line breaks) to draw when
/// `reveal` shows that share of its characters or words; all of them when
/// nothing is hidden.
pub(crate) fn visible_characters(text: &str, reveal: Option<(TitleRevealUnit, f32)>) -> usize {
    let Some((unit, share)) = reveal else {
        return usize::MAX;
    };
    let characters = text.chars().filter(|&character| character != '\n');
    // A hair over, so a share like 0.3 of 10 shows 3, not 2.
    let shown = |count: usize| ((share.clamp(0.0, 1.0) * count as f32) + 1e-4).floor() as usize;
    match unit {
        TitleRevealUnit::Character => shown(characters.count()),
        TitleRevealUnit::Word => {
            let words = text.split_whitespace().count();
            let wanted = shown(words);
            if wanted >= words {
                return usize::MAX;
            }
            // Everything before the first letter of word `wanted + 1`;
            // line breaks separate words but are not counted.
            let mut index = 0;
            let mut started = 0;
            let mut previous_blank = true;
            for character in text.chars() {
                let blank = character.is_whitespace();
                if !blank && previous_blank {
                    if started == wanted {
                        return index;
                    }
                    started += 1;
                }
                previous_blank = blank;
                if character != '\n' {
                    index += 1;
                }
            }
            usize::MAX
        }
    }
}

/// Composites `layer` (a title drawn on transparency, the size of `frame`)
/// onto `frame`, scaled by `scale` about `anchor` and faded to `opacity`.
/// Scaled layers are sampled bilinearly with premultiplied colour.
pub(crate) fn composite_layer(
    frame: &mut CpuFrame,
    layer: &CpuFrame,
    anchor: [f32; 2],
    scale: f32,
    opacity: f32,
) {
    let Some([left, top, right, bottom]) = drawn_bounds(layer) else {
        return;
    };
    let (width, height) = (frame.width, frame.height);
    // Where the drawn part lands once scaled, a pixel wider for sampling.
    let land = |low: usize, high: usize, middle: f32, limit: usize| {
        let from = (middle + (low as f32 - middle) * scale - 1.0).floor();
        let to = (middle + (high as f32 + 1.0 - middle) * scale + 1.0).ceil();
        (from.clamp(0.0, limit as f32) as usize)..(to.clamp(0.0, limit as f32) as usize)
    };
    let rows = land(top, bottom, anchor[1], height);
    let columns = land(left, right, anchor[0], width);
    let unscaled = (scale - 1.0).abs() <= f32::EPSILON;
    for y in rows {
        for x in columns.clone() {
            let mut sample = if unscaled {
                layer.pixels[y * width + x]
            } else {
                bilinear(
                    layer,
                    anchor[0] + (x as f32 + 0.5 - anchor[0]) / scale - 0.5,
                    anchor[1] + (y as f32 + 0.5 - anchor[1]) / scale - 0.5,
                )
            };
            if sample.alpha <= 0.0 {
                continue;
            }
            sample.alpha = (sample.alpha * opacity).clamp(0.0, 1.0);
            let index = y * width + x;
            if let Ok(result) = composite_over(frame.pixels[index], sample, BlendMode::Normal) {
                frame.pixels[index] = result;
            }
        }
    }
}

/// The columns and rows (left, top, right, bottom, inclusive) holding any
/// drawn pixel; none for an empty layer.
fn drawn_bounds(layer: &CpuFrame) -> Option<[usize; 4]> {
    let mut bounds: Option<[usize; 4]> = None;
    for (index, pixel) in layer.pixels.iter().enumerate() {
        if pixel.alpha > 0.0 {
            let (x, y) = (index % layer.width, index / layer.width);
            bounds = Some(bounds.map_or([x, y, x, y], |[left, top, right, bottom]| {
                [left.min(x), top.min(y), right.max(x), bottom.max(y)]
            }));
        }
    }
    bounds
}

/// `layer` at (`x`, `y`) in pixel-centre coordinates, interpolated with
/// premultiplied colour; transparent outside it.
fn bilinear(layer: &CpuFrame, x: f32, y: f32) -> Rgba {
    let (x0, y0) = (x.floor(), y.floor());
    let (fx, fy) = (x - x0, y - y0);
    let mut sum = [0.0_f32; 4];
    for (dy, wy) in [(0.0, 1.0 - fy), (1.0, fy)] {
        for (dx, wx) in [(0.0, 1.0 - fx), (1.0, fx)] {
            let (px, py) = (x0 + dx, y0 + dy);
            if px < 0.0 || py < 0.0 || px >= layer.width as f32 || py >= layer.height as f32 {
                continue;
            }
            let pixel = layer.pixels[py as usize * layer.width + px as usize];
            let weight = wx * wy * pixel.alpha;
            sum[0] += pixel.red * weight;
            sum[1] += pixel.green * weight;
            sum[2] += pixel.blue * weight;
            sum[3] += weight;
        }
    }
    if sum[3] <= f32::EPSILON {
        return Rgba {
            red: 0.0,
            green: 0.0,
            blue: 0.0,
            alpha: 0.0,
        };
    }
    Rgba {
        red: (sum[0] / sum[3]).clamp(0.0, 1.0),
        green: (sum[1] / sum[3]).clamp(0.0, 1.0),
        blue: (sum[2] / sum[3]).clamp(0.0, 1.0),
        alpha: sum[3].clamp(0.0, 1.0),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn typewriters_count_characters_or_whole_words() {
        let text = "Hello big\nworld";
        let character = |share| visible_characters(text, Some((TitleRevealUnit::Character, share)));
        let word = |share| visible_characters(text, Some((TitleRevealUnit::Word, share)));
        assert_eq!(visible_characters(text, None), usize::MAX);
        assert_eq!(character(0.0), 0);
        assert_eq!(character(0.5), 7, "half of 14 characters");
        assert_eq!(character(1.0), 14);
        assert_eq!(word(0.0), 0);
        assert_eq!(word(0.34), 6, "\"Hello \" before the second word");
        assert_eq!(word(0.67), 9, "two words, up to the line break");
        assert_eq!(word(1.0), usize::MAX);
    }

    fn layer() -> Result<CpuFrame, crate::CpuRenderError> {
        let mut layer = CpuFrame::transparent(20, 10)?;
        // A white 4 × 2 block at columns 8..12, rows 4..6.
        for y in 4..6 {
            for x in 8..12 {
                layer.pixels[y * 20 + x] = Rgba {
                    red: 1.0,
                    green: 1.0,
                    blue: 1.0,
                    alpha: 1.0,
                };
            }
        }
        Ok(layer)
    }

    #[test]
    fn layers_fade_and_scale_about_their_anchor() -> Result<(), crate::CpuRenderError> {
        let layer = layer()?;
        let mut faded = CpuFrame::transparent(20, 10)?;
        composite_layer(&mut faded, &layer, [10.0, 5.0], 1.0, 0.25);
        assert!((faded.pixels[4 * 20 + 8].alpha - 0.25).abs() < 1e-6);
        assert!(faded.pixels[4 * 20 + 7].alpha <= 0.0);

        // Doubled about its centre, the block covers columns 6..14, rows 3..7.
        let mut doubled = CpuFrame::transparent(20, 10)?;
        composite_layer(&mut doubled, &layer, [10.0, 5.0], 2.0, 1.0);
        assert!((doubled.pixels[4 * 20 + 8].alpha - 1.0).abs() < 1e-6);
        assert!((doubled.pixels[5 * 20 + 12].alpha - 1.0).abs() < 1e-6);
        assert!(doubled.pixels[3 * 20 + 7].alpha > 0.5, "edges blend");
        assert!(doubled.pixels[5 * 20 + 4].alpha <= 0.0);
        assert!(doubled.pixels[20 + 10].alpha <= 0.0);

        // Halved, it shrinks toward the centre.
        let mut halved = CpuFrame::transparent(20, 10)?;
        composite_layer(&mut halved, &layer, [10.0, 5.0], 0.5, 1.0);
        let covered: f32 = halved.pixels.iter().map(|pixel| pixel.alpha).sum();
        assert!(
            (covered - 2.0).abs() < 0.5,
            "a quarter of 8 pixels, got {covered}"
        );
        assert!(halved.pixels[4 * 20 + 8].alpha <= 0.0);
        Ok(())
    }
}
