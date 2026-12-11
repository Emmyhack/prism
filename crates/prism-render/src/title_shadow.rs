//! A title's drop shadow: its letters' mask moved by the shadow's distance
//! and direction, then softened.

#![allow(
    clippy::cast_possible_truncation,
    clippy::cast_possible_wrap,
    clippy::cast_precision_loss,
    clippy::cast_sign_loss
)]

use prism_project::TitleShadow;

/// The shadow's coverage for letters covering `mask` (`width` by `height`).
pub(crate) fn shadow_mask(
    mask: &[f32],
    width: usize,
    height: usize,
    shadow: &TitleShadow,
) -> Vec<f32> {
    let angle = shadow.angle.to_radians();
    let shift_x = (shadow.distance * angle.cos()).round() as i64;
    let shift_y = (shadow.distance * angle.sin()).round() as i64;
    let mut moved = vec![0.0_f32; mask.len()];
    for y in 0..height {
        for x in 0..width {
            let coverage = mask[y * width + x];
            if coverage <= 0.0 {
                continue;
            }
            let (Ok(to_x), Ok(to_y)) = (
                usize::try_from(x as i64 + shift_x),
                usize::try_from(y as i64 + shift_y),
            ) else {
                continue;
            };
            if to_x < width && to_y < height {
                moved[to_y * width + to_x] = coverage;
            }
        }
    }
    let radius = shadow.softness.round() as usize;
    if radius == 0 {
        return moved;
    }
    let across = box_blur(&moved, width, height, radius, true);
    box_blur(&across, width, height, radius, false)
}

/// A box blur `radius` pixels each way, along rows or along columns.
fn box_blur(mask: &[f32], width: usize, height: usize, radius: usize, rows: bool) -> Vec<f32> {
    let mut result = vec![0.0_f32; mask.len()];
    let (outer, inner) = if rows {
        (height, width)
    } else {
        (width, height)
    };
    let at = |outer_index: usize, inner_index: usize| {
        if rows {
            outer_index * width + inner_index
        } else {
            inner_index * width + outer_index
        }
    };
    let span = (2 * radius + 1) as f32;
    for outer_index in 0..outer {
        let mut sum = 0.0_f32;
        for inner_index in 0..=radius.min(inner.saturating_sub(1)) {
            sum += mask[at(outer_index, inner_index)];
        }
        for inner_index in 0..inner {
            result[at(outer_index, inner_index)] = sum / span;
            let entering = inner_index + radius + 1;
            if entering < inner {
                sum += mask[at(outer_index, entering)];
            }
            if let Some(leaving) = inner_index.checked_sub(radius)
                && leaving < inner
            {
                sum -= mask[at(outer_index, leaving)];
            }
        }
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use prism_project::RgbaColor;

    fn shadow(distance: f32, angle: f32, softness: f32) -> TitleShadow {
        TitleShadow {
            color: RgbaColor {
                red: 0.0,
                green: 0.0,
                blue: 0.0,
                alpha: 1.0,
            },
            distance,
            angle,
            softness,
        }
    }

    #[test]
    fn the_shadow_falls_by_its_distance_and_softens() {
        let mut mask = vec![0.0_f32; 10 * 10];
        mask[2 * 10 + 2] = 1.0;
        let hard = shadow_mask(&mask, 10, 10, &shadow(3.0, 90.0, 0.0));
        assert!((hard[5 * 10 + 2] - 1.0).abs() < 1e-6, "three pixels down");
        let soft = shadow_mask(&mask, 10, 10, &shadow(3.0, 0.0, 1.0));
        let total: f32 = soft.iter().sum();
        assert!((total - 1.0).abs() < 1e-4, "softening keeps the amount");
        assert!(soft[2 * 10 + 5] > 0.0 && soft[2 * 10 + 5] < 1.0);
    }
}
