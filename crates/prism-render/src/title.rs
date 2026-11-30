//! Deterministic CPU title rasterization shared by preview and export.

#![allow(
    clippy::cast_possible_truncation,
    clippy::cast_precision_loss,
    clippy::cast_sign_loss
)]

use crate::CpuFrame;
use ab_glyph::{Font, FontRef, PxScale, ScaleFont, point};
use prism_compositor::{BlendMode, Rgba, composite_over};
use prism_project::{RgbaColor, Title, TitleAlignment, TitleFontWeight};
use prism_timeline::RationalTime;
use thiserror::Error;

const SAFE_INSET: f32 = 0.05;
const BACKGROUND_PADDING_EM: f32 = 0.25;
const REGULAR_FONT: &[u8] = include_bytes!("../../../assets/fonts/Inter-Regular.ttf");
const BOLD_FONT: &[u8] = include_bytes!("../../../assets/fonts/Inter-Bold.ttf");

/// Failures produced while laying out or rasterizing a title.
#[derive(Clone, Copy, Debug, Error, Eq, PartialEq)]
pub enum TitleRenderError {
    /// A packaged fallback font could not be parsed.
    #[error("packaged Inter fallback font is invalid")]
    InvalidFallbackFont,
    /// Exact title end-time arithmetic overflowed.
    #[error("title timing exceeds the supported exact time range")]
    InvalidTiming,
    /// A title or destination frame failed domain validation.
    #[error("title render input is invalid")]
    InvalidInput,
}

/// Renders titles active at `time` onto an existing linear-light RGBA frame.
///
/// The authoritative alpha layout uses a 5% title-safe inset, bottom vertical
/// placement, alignment within that safe rectangle, explicit newlines without
/// wrapping, and background padding of `0.25 * font_size`. Requested font
/// families currently resolve to the packaged Inter fallback so results do not
/// depend on platform font discovery.
///
/// # Errors
///
/// Returns [`TitleRenderError`] for invalid title data, malformed fallback font
/// assets, or overflowing exact title timing.
pub fn render_titles(
    frame: &mut CpuFrame,
    titles: &[Title],
    time: RationalTime,
) -> Result<(), TitleRenderError> {
    if frame.width == 0 || frame.height == 0 || !time.is_non_negative() {
        return Err(TitleRenderError::InvalidInput);
    }
    for title in titles {
        let maximum_dimension = frame.width.max(frame.height) as f32;
        if !title.is_valid()
            || title.font_size > maximum_dimension * 2.0
            || title
                .stroke
                .is_some_and(|stroke| stroke.width > maximum_dimension)
        {
            return Err(TitleRenderError::InvalidInput);
        }
        let end = title
            .start
            .checked_add(title.duration)
            .map_err(|_| TitleRenderError::InvalidTiming)?;
        if time >= title.start && time < end {
            render_title(frame, title)?;
        }
    }
    Ok(())
}

/// Renders active titles into an interleaved 8-bit RGBA preview frame.
///
/// This adapter uses the same layout and glyph masks as [`render_titles`].
///
/// # Errors
///
/// Returns [`TitleRenderError::InvalidInput`] for inconsistent dimensions or
/// propagates shared title layout/rasterization failures.
pub fn render_titles_rgba8(
    rgba: &mut [u8],
    width: u32,
    height: u32,
    titles: &[Title],
    time: RationalTime,
) -> Result<(), TitleRenderError> {
    let width = usize::try_from(width).map_err(|_| TitleRenderError::InvalidInput)?;
    let height = usize::try_from(height).map_err(|_| TitleRenderError::InvalidInput)?;
    let count = width
        .checked_mul(height)
        .ok_or(TitleRenderError::InvalidInput)?;
    if rgba.len() != count.checked_mul(4).ok_or(TitleRenderError::InvalidInput)? {
        return Err(TitleRenderError::InvalidInput);
    }
    let pixels = rgba
        .chunks_exact(4)
        .map(|pixel| Rgba {
            red: f32::from(pixel[0]) / 255.0,
            green: f32::from(pixel[1]) / 255.0,
            blue: f32::from(pixel[2]) / 255.0,
            alpha: f32::from(pixel[3]) / 255.0,
        })
        .collect();
    let mut frame =
        CpuFrame::new(width, height, pixels).map_err(|_| TitleRenderError::InvalidInput)?;
    render_titles(&mut frame, titles, time)?;
    for (destination, pixel) in rgba.chunks_exact_mut(4).zip(frame.pixels.iter()) {
        destination[0] = normalized_u8(pixel.red);
        destination[1] = normalized_u8(pixel.green);
        destination[2] = normalized_u8(pixel.blue);
        destination[3] = normalized_u8(pixel.alpha);
    }
    Ok(())
}

fn normalized_u8(value: f32) -> u8 {
    (value.clamp(0.0, 1.0) * 255.0).round() as u8
}

fn render_title(frame: &mut CpuFrame, title: &Title) -> Result<(), TitleRenderError> {
    let bytes = match title.font_weight {
        TitleFontWeight::Regular => REGULAR_FONT,
        TitleFontWeight::Bold => BOLD_FONT,
    };
    let font = FontRef::try_from_slice(bytes).map_err(|_| TitleRenderError::InvalidFallbackFont)?;
    let scale = PxScale::from(title.font_size);
    let scaled = font.as_scaled(scale);
    let line_height = scaled.height() + scaled.line_gap();
    if !line_height.is_finite() || line_height <= 0.0 {
        return Err(TitleRenderError::InvalidInput);
    }
    let lines = title.text.split('\n').collect::<Vec<_>>();
    let total_height = line_height * lines.len() as f32;
    let safe_left = frame.width as f32 * SAFE_INSET;
    let safe_right = frame.width as f32 * (1.0 - SAFE_INSET);
    let safe_bottom = frame.height as f32 * (1.0 - SAFE_INSET);
    let top = safe_bottom - total_height;

    for (line_index, line) in lines.iter().enumerate() {
        let width = line_advance(&scaled, line);
        let left = match title.alignment {
            TitleAlignment::Left => safe_left,
            TitleAlignment::Center => (safe_left + safe_right - width) * 0.5,
            TitleAlignment::Right => safe_right - width,
        };
        let line_top = top + line_index as f32 * line_height;
        if let Some(color) = title.background {
            let padding = title.font_size * BACKGROUND_PADDING_EM;
            fill_rectangle(
                frame,
                left - padding,
                line_top - padding,
                left + width + padding,
                line_top + line_height + padding,
                color,
            );
        }
        rasterize_line(
            frame,
            &font,
            scale,
            line,
            left,
            line_top,
            line_height,
            title,
        )?;
    }
    Ok(())
}

fn line_advance<F: Font>(font: &ab_glyph::PxScaleFont<&F>, line: &str) -> f32 {
    let mut width = 0.0;
    let mut previous = None;
    for character in line.chars() {
        let glyph = font.glyph_id(character);
        if let Some(prior) = previous {
            width += font.kern(prior, glyph);
        }
        width += font.h_advance(glyph);
        previous = Some(glyph);
    }
    width
}

#[allow(clippy::too_many_arguments)]
fn rasterize_line(
    frame: &mut CpuFrame,
    font: &FontRef<'_>,
    scale: PxScale,
    line: &str,
    left: f32,
    top: f32,
    line_height: f32,
    title: &Title,
) -> Result<(), TitleRenderError> {
    let scaled = font.as_scaled(scale);
    let baseline = top + scaled.ascent() + (line_height - scaled.height()) * 0.5;
    let mut cursor = left;
    let mut previous = None;
    let pixel_count = frame
        .width
        .checked_mul(frame.height)
        .ok_or(TitleRenderError::InvalidInput)?;
    let mut fill = vec![0.0_f32; pixel_count];
    for character in line.chars() {
        let glyph_id = scaled.glyph_id(character);
        if let Some(prior) = previous {
            cursor += scaled.kern(prior, glyph_id);
        }
        let glyph = glyph_id.with_scale_and_position(scale, point(cursor, baseline));
        if let Some(outlined) = font.outline_glyph(glyph) {
            let bounds = outlined.px_bounds();
            outlined.draw(|x, y, coverage| {
                let px = bounds.min.x as i64 + i64::from(x);
                let py = bounds.min.y as i64 + i64::from(y);
                if px >= 0 && py >= 0 {
                    let (Ok(px), Ok(py)) = (usize::try_from(px), usize::try_from(py)) else {
                        return;
                    };
                    if px < frame.width && py < frame.height {
                        let index = py * frame.width + px;
                        fill[index] = fill[index].max(coverage);
                    }
                }
            });
        }
        cursor += scaled.h_advance(glyph_id);
        previous = Some(glyph_id);
    }
    if let Some(stroke) = title.stroke {
        let stroke_mask = dilate_mask(&fill, frame.width, frame.height, stroke.width);
        composite_mask(frame, &stroke_mask, stroke.color)?;
    }
    composite_mask(frame, &fill, title.fill)
}

fn dilate_mask(mask: &[f32], width: usize, height: usize, radius: f32) -> Vec<f32> {
    let pixel_radius = radius.ceil() as i64;
    let radius_squared = f64::from(radius) * f64::from(radius);
    let mut result = vec![0.0_f32; mask.len()];
    for y in 0..height {
        for x in 0..width {
            let coverage = mask[y * width + x];
            if coverage <= 0.0 {
                continue;
            }
            for offset_y in -pixel_radius..=pixel_radius {
                for offset_x in -pixel_radius..=pixel_radius {
                    if (offset_x * offset_x + offset_y * offset_y) as f64 > radius_squared {
                        continue;
                    }
                    let Some(destination_x) = x.checked_add_signed(offset_x as isize) else {
                        continue;
                    };
                    let Some(destination_y) = y.checked_add_signed(offset_y as isize) else {
                        continue;
                    };
                    if destination_x < width && destination_y < height {
                        let destination = &mut result[destination_y * width + destination_x];
                        *destination = (*destination).max(coverage);
                    }
                }
            }
        }
    }
    result
}

fn fill_rectangle(
    frame: &mut CpuFrame,
    left: f32,
    top: f32,
    right: f32,
    bottom: f32,
    color: RgbaColor,
) {
    let start_x = left.floor().max(0.0) as usize;
    let start_y = top.floor().max(0.0) as usize;
    let end_x = right.ceil().clamp(0.0, frame.width as f32) as usize;
    let end_y = bottom.ceil().clamp(0.0, frame.height as f32) as usize;
    for y in start_y..end_y {
        for x in start_x..end_x {
            composite_at(frame, x, y, color, 1.0);
        }
    }
}

fn composite_mask(
    frame: &mut CpuFrame,
    mask: &[f32],
    color: RgbaColor,
) -> Result<(), TitleRenderError> {
    if mask.len() != frame.pixels.len() {
        return Err(TitleRenderError::InvalidInput);
    }
    for (index, coverage) in mask.iter().copied().enumerate() {
        if coverage > 0.0 {
            let foreground = rgba(color, coverage);
            frame.pixels[index] =
                composite_over(frame.pixels[index], foreground, BlendMode::Normal)
                    .map_err(|_| TitleRenderError::InvalidInput)?;
        }
    }
    Ok(())
}

fn composite_at(frame: &mut CpuFrame, x: usize, y: usize, color: RgbaColor, coverage: f32) {
    let index = y * frame.width + x;
    if let Ok(result) = composite_over(
        frame.pixels[index],
        rgba(color, coverage),
        BlendMode::Normal,
    ) {
        frame.pixels[index] = result;
    }
}

fn rgba(color: RgbaColor, coverage: f32) -> Rgba {
    Rgba {
        red: color.red,
        green: color.green,
        blue: color.blue,
        alpha: (color.alpha * coverage).clamp(0.0, 1.0),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use prism_core::TitleId;
    use prism_project::TitleStroke;

    fn title() -> Title {
        Title {
            id: TitleId::new(),
            text: "Prism".to_owned(),
            font_family: "Unavailable Family".to_owned(),
            font_size: 24.0,
            font_weight: TitleFontWeight::Regular,
            alignment: TitleAlignment::Center,
            fill: RgbaColor {
                red: 1.0,
                green: 1.0,
                blue: 1.0,
                alpha: 1.0,
            },
            stroke: Some(TitleStroke {
                color: RgbaColor {
                    red: 1.0,
                    green: 0.0,
                    blue: 0.0,
                    alpha: 1.0,
                },
                width: 1.0,
            }),
            background: Some(RgbaColor {
                red: 0.0,
                green: 0.0,
                blue: 1.0,
                alpha: 0.5,
            }),
            start: RationalTime::from_integer(2),
            duration: RationalTime::from_integer(3),
        }
    }

    fn transparent_frame(width: usize, height: usize) -> Result<CpuFrame, crate::CpuRenderError> {
        CpuFrame::new(
            width,
            height,
            vec![
                Rgba {
                    red: 0.0,
                    green: 0.0,
                    blue: 0.0,
                    alpha: 0.0,
                };
                width * height
            ],
        )
    }

    #[test]
    fn renders_only_inside_exact_half_open_title_range() -> Result<(), Box<dyn std::error::Error>> {
        let title = title();
        for time in [RationalTime::from_integer(0), RationalTime::from_integer(5)] {
            let mut frame = transparent_frame(320, 180)?;
            render_titles(&mut frame, std::slice::from_ref(&title), time)?;
            assert!(frame.pixels.iter().all(|pixel| pixel.alpha == 0.0));
        }
        let mut active = transparent_frame(320, 180)?;
        render_titles(
            &mut active,
            std::slice::from_ref(&title),
            RationalTime::from_integer(2),
        )?;
        assert!(active.pixels.iter().any(|pixel| pixel.alpha > 0.0));
        Ok(())
    }

    #[test]
    fn fallback_rasterization_is_deterministic_and_bottom_centered()
    -> Result<(), Box<dyn std::error::Error>> {
        let mut first = transparent_frame(320, 180)?;
        let mut second = transparent_frame(320, 180)?;
        let title = title();
        render_titles(&mut first, std::slice::from_ref(&title), title.start)?;
        render_titles(&mut second, &[title], RationalTime::from_integer(2))?;
        assert_eq!(first, second);

        let occupied = first
            .pixels
            .iter()
            .enumerate()
            .filter(|(_, pixel)| pixel.alpha > 0.0)
            .map(|(index, _)| (index % first.width, index / first.width))
            .collect::<Vec<_>>();
        let min_x = occupied.iter().map(|(x, _)| *x).min().ok_or("no pixels")?;
        let max_x = occupied.iter().map(|(x, _)| *x).max().ok_or("no pixels")?;
        let min_y = occupied.iter().map(|(_, y)| *y).min().ok_or("no pixels")?;
        let max_y = occupied.iter().map(|(_, y)| *y).max().ok_or("no pixels")?;
        assert!((min_x + max_x).abs_diff(319) <= 2);
        assert!(min_y > 100);
        assert!(max_y < 180);
        Ok(())
    }
}
