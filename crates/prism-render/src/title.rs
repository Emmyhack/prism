//! Deterministic CPU title rasterization shared by preview and export.

#![allow(
    clippy::cast_possible_truncation,
    clippy::cast_precision_loss,
    clippy::cast_sign_loss
)]

use crate::CpuFrame;
use ab_glyph::{Font, FontRef, PxScale, ScaleFont, point};
use prism_compositor::{BlendMode, Rgba, composite_over};
use prism_project::{
    FontFamily, RgbaColor, Title, TitleAlignment, TitleAnimationState, TitleFontWeight,
    TitleMotion, TitleStyle,
};
use prism_timeline::RationalTime;
use thiserror::Error;

/// Share of the frame kept clear on every side: titles sit inside it.
pub const TITLE_SAFE_INSET: f32 = 0.05;
const SAFE_INSET: f32 = TITLE_SAFE_INSET;
const BACKGROUND_PADDING_EM: f32 = 0.25;

/// A packaged font file.
macro_rules! font_file {
    ($name:literal) => {
        include_bytes!(concat!("../../../assets/fonts/", $name, ".ttf")).as_slice()
    };
}

/// The packaged regular and bold files of a family.
const fn font_files(family: FontFamily) -> [&'static [u8]; 2] {
    match family {
        FontFamily::Inter => [font_file!("Inter-Regular"), font_file!("Inter-Bold")],
        FontFamily::Montserrat => [
            font_file!("Montserrat-Regular"),
            font_file!("Montserrat-Bold"),
        ],
        FontFamily::Oswald => [font_file!("Oswald-Regular"), font_file!("Oswald-Bold")],
        FontFamily::Merriweather => [
            font_file!("Merriweather-Regular"),
            font_file!("Merriweather-Bold"),
        ],
        FontFamily::JetBrainsMono => [
            font_file!("JetBrainsMono-Regular"),
            font_file!("JetBrainsMono-Bold"),
        ],
    }
}

/// The packaged face a title draws in: its family when Prism packages it,
/// otherwise Inter, in its weight.
fn title_font(title: &Title) -> Result<FontRef<'static>, TitleRenderError> {
    let [regular, bold] = font_files(FontFamily::resolve(&title.font_family));
    let bytes = match title.font_weight {
        TitleFontWeight::Regular => regular,
        TitleFontWeight::Bold => bold,
    };
    FontRef::try_from_slice(bytes).map_err(|_| TitleRenderError::InvalidFallbackFont)
}

/// Failures produced while laying out or rasterizing a title.
#[derive(Clone, Copy, Debug, Error, Eq, PartialEq)]
pub enum TitleRenderError {
    /// A packaged font could not be parsed.
    #[error("a packaged font is invalid")]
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
/// wrapping, and background padding of `0.25 * font_size`. A title draws in
/// its font family when Prism packages it ([`FontFamily`]) and in Inter
/// otherwise, so results never depend on platform font discovery.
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
    let plain: Vec<(&Title, TitleStyle)> = titles
        .iter()
        .map(|title| (title, TitleStyle::DEFAULT))
        .collect();
    render_styled_titles(frame, &plain, time)
}

/// Renders titles active at `time`, each with its style (`TitleStyle`):
/// italic, capitals, underline, letter and line spacing, a drop shadow and
/// an offset from the usual place. [`render_titles`] is this with every
/// style the default.
///
/// # Errors
///
/// As [`render_titles`], and [`TitleRenderError::InvalidInput`] for a style
/// out of range.
pub fn render_styled_titles(
    frame: &mut CpuFrame,
    titles: &[(&Title, TitleStyle)],
    time: RationalTime,
) -> Result<(), TitleRenderError> {
    if frame.width == 0 || frame.height == 0 || !time.is_non_negative() {
        return Err(TitleRenderError::InvalidInput);
    }
    for (title, style) in titles {
        let maximum_dimension = frame.width.max(frame.height) as f32;
        if !title.is_valid()
            || !style.is_valid()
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
            render_title(frame, title, style, time)?;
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
    let plain: Vec<(&Title, TitleStyle)> = titles
        .iter()
        .map(|title| (title, TitleStyle::DEFAULT))
        .collect();
    render_styled_titles_rgba8(rgba, width, height, &plain, time)
}

/// [`render_titles_rgba8`] with each title's style.
///
/// # Errors
///
/// As [`render_titles_rgba8`].
pub fn render_styled_titles_rgba8(
    rgba: &mut [u8],
    width: u32,
    height: u32,
    titles: &[(&Title, TitleStyle)],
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
    render_styled_titles(&mut frame, titles, time)?;
    for (destination, pixel) in rgba.chunks_exact_mut(4).zip(frame.pixels.iter()) {
        destination[0] = normalized_u8(pixel.red);
        destination[1] = normalized_u8(pixel.green);
        destination[2] = normalized_u8(pixel.blue);
        destination[3] = normalized_u8(pixel.alpha);
    }
    Ok(())
}

/// Height in pixels of a title's lines as laid out, without any background
/// padding, so callers can place a block by its top or middle.
///
/// # Errors
///
/// Returns [`TitleRenderError`] when the fallback font is malformed or the
/// size and leading give no usable line height.
pub fn title_text_height(title: &Title, style: &TitleStyle) -> Result<f32, TitleRenderError> {
    let font = title_font(title)?;
    let scaled = font.as_scaled(PxScale::from(title.font_size));
    let line_height = (scaled.height() + scaled.line_gap()) * style.leading;
    if !line_height.is_finite() || line_height <= 0.0 {
        return Err(TitleRenderError::InvalidInput);
    }
    let lines = style.shown_text(&title.text).split('\n').count();
    Ok(line_height * lines as f32)
}

/// The share of a title's padding around each line of its background box.
pub const TITLE_BACKGROUND_PADDING_EM: f32 = BACKGROUND_PADDING_EM;

fn normalized_u8(value: f32) -> u8 {
    (value.clamp(0.0, 1.0) * 255.0).round() as u8
}

/// Where one line of a title goes and how its letters are spaced.
struct LineLayout {
    left: f32,
    top: f32,
    line_height: f32,
    tracking: f32,
    italic: bool,
    /// How many of the line's characters to draw, from its start.
    visible: usize,
}

/// How far italic letters lean: this much across per pixel up.
const ITALIC_SLANT: f32 = 0.2;
/// The underline's thickness and its depth below the baseline, in ems.
const UNDERLINE_THICKNESS_EM: f32 = 0.06;
const UNDERLINE_DEPTH_EM: f32 = 0.12;

/// Draws `title` as its animation has it at `time`: straight onto the
/// frame while it is fully opaque and full size, otherwise through a layer
/// that is scaled about the text's centre and faded as a whole.
fn render_title(
    frame: &mut CpuFrame,
    title: &Title,
    style: &TitleStyle,
    time: RationalTime,
) -> Result<(), TitleRenderError> {
    let state = style.state_at(title.start, title.duration, time);
    if state.opacity <= 0.0 || state.scale <= 0.0 {
        return Ok(());
    }
    // Fully opaque and at its own size, it draws straight onto the frame;
    // keyframes may also make it larger (#714).
    if state.opacity >= 1.0 && (state.scale - 1.0).abs() <= f32::EPSILON {
        return draw_title(frame, title, style, &state).map(|_| ());
    }
    let mut layer = CpuFrame::transparent(frame.width, frame.height)
        .map_err(|_| TitleRenderError::InvalidInput)?;
    let anchor = draw_title(&mut layer, title, style, &state)?;
    crate::title_motion::composite_layer(frame, &layer, anchor, state.scale, state.opacity);
    Ok(())
}

/// Where a title's text sits at rest, in pixels.
#[derive(Clone, Copy)]
struct TextBlock {
    left: f32,
    right: f32,
    top: f32,
    bottom: f32,
}

/// How far `state` moves a title whose text rests at `block` in a frame
/// `size` pixels across, by its slide and its roll or crawl; and the margin
/// past the text that holds its background, stroke, shadow and slant.
fn movement(
    title: &Title,
    style: &TitleStyle,
    state: &TitleAnimationState,
    block: TextBlock,
    (width, height): (f32, f32),
) -> ([f32; 2], f32) {
    let margin = title.font_size * (BACKGROUND_PADDING_EM + ITALIC_SLANT)
        + title.stroke.map_or(0.0, |stroke| stroke.width)
        + style
            .shadow
            .map_or(0.0, |shadow| shadow.distance + shadow.softness * 3.0)
        + 2.0;
    let mut motion = [state.slide[0] * width, state.slide[1] * height];
    match style.animation.motion {
        TitleMotion::Still => {}
        TitleMotion::Roll => {
            let from = height - (block.top - margin);
            let to = -(block.bottom + margin);
            motion[1] += from + (to - from) * state.motion;
        }
        TitleMotion::Crawl => {
            let from = width - (block.left - margin);
            let to = -(block.right + margin);
            motion[0] += from + (to - from) * state.motion;
        }
    }
    (motion, margin)
}

/// The middle of a title's shapes, in pixels, moved by `motion`.
fn shapes_middle(style: &TitleStyle, (width, height): (f32, f32), motion: [f32; 2]) -> [f32; 2] {
    let count = style.shapes.len().max(1) as f32;
    let sum = style.shapes.iter().fold([0.0, 0.0], |sum, shape| {
        [sum[0] + shape.center[0], sum[1] + shape.center[1]]
    });
    [
        sum[0] / count * width + motion[0],
        sum[1] / count * height + motion[1],
    ]
}

/// Draws a title's shapes, background, shadow, stroke and fill onto
/// `frame`, moved and revealed as `state` says; returns the centre of its
/// text as drawn.
fn draw_title(
    frame: &mut CpuFrame,
    title: &Title,
    style: &TitleStyle,
    state: &TitleAnimationState,
) -> Result<[f32; 2], TitleRenderError> {
    let font = title_font(title)?;
    let scale = PxScale::from(title.font_size);
    let scaled = font.as_scaled(scale);
    let line_height = (scaled.height() + scaled.line_gap()) * style.leading;
    if !line_height.is_finite() || line_height <= 0.0 {
        return Err(TitleRenderError::InvalidInput);
    }
    let text = style.shown_text(&title.text);
    let lines = text.split('\n').collect::<Vec<_>>();
    let total_height = line_height * lines.len() as f32;
    let shift_x = style.offset[0] * frame.width as f32;
    let shift_y = style.offset[1] * frame.height as f32;
    let safe_left = frame.width as f32 * SAFE_INSET + shift_x;
    let safe_right = frame.width as f32 * (1.0 - SAFE_INSET) + shift_x;
    let safe_bottom = frame.height as f32 * (1.0 - SAFE_INSET) + shift_y;
    let top = safe_bottom - total_height;
    let tracking = style.tracking * title.font_size;
    let placed = place_lines(
        &scaled,
        &lines,
        tracking,
        title.alignment,
        (safe_left, safe_right),
    );
    let block_left = placed
        .iter()
        .map(|&(left, _)| left)
        .fold(f32::INFINITY, f32::min);
    let block_right = placed
        .iter()
        .map(|&(left, width)| left + width)
        .fold(f32::NEG_INFINITY, f32::max);
    let (width, height) = (frame.width as f32, frame.height as f32);
    let block = TextBlock {
        left: block_left,
        right: block_right,
        top,
        bottom: top + total_height,
    };
    let (motion, margin) = movement(title, style, state, block, (width, height));
    crate::title_shapes::draw_shapes(frame, &style.shapes, motion);
    // A shape graphic has no text (#721): only its shapes draw, and it
    // grows and shrinks about their middle.
    if !title.has_text() {
        return Ok(shapes_middle(style, (width, height), motion));
    }
    let mut remaining = crate::title_motion::visible_characters(&text, state.reveal);
    let pixel_count = frame
        .width
        .checked_mul(frame.height)
        .ok_or(TitleRenderError::InvalidInput)?;
    let mut fill = vec![0.0_f32; pixel_count];
    for (line_index, (line, &(left, width))) in lines.iter().zip(&placed).enumerate() {
        let visible = remaining.min(line.chars().count());
        remaining -= visible;
        let left = left + motion[0];
        let line_top = top + line_index as f32 * line_height + motion[1];
        // Lines wholly out of frame draw nothing, which keeps long rolls
        // quick.
        if line_top + line_height + margin < 0.0 || line_top - margin > height {
            continue;
        }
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
        let layout = LineLayout {
            left,
            top: line_top,
            line_height,
            tracking,
            italic: style.italic,
            visible,
        };
        let baseline = rasterize_line(&mut fill, frame.width, &font, scale, line, &layout);
        let underlined = if visible < line.chars().count() {
            let shown = line.chars().take(visible).collect::<String>();
            line_advance(&scaled, &shown, tracking)
        } else {
            width
        };
        if style.underline && underlined > 0.0 {
            let depth = baseline + title.font_size * UNDERLINE_DEPTH_EM;
            let thickness = (title.font_size * UNDERLINE_THICKNESS_EM).max(1.0);
            mark_rectangle(
                &mut fill,
                frame.width,
                [left, depth, left + underlined, depth + thickness],
            );
        }
    }
    paint_text(frame, &fill, title, style)?;
    Ok([
        (block_left + block_right) * 0.5 + motion[0],
        top + total_height * 0.5 + motion[1],
    ])
}

/// Each line's left edge and width where the title rests, aligned within
/// `(safe_left, safe_right)`.
fn place_lines<F: Font>(
    scaled: &ab_glyph::PxScaleFont<&F>,
    lines: &[&str],
    tracking: f32,
    alignment: TitleAlignment,
    (safe_left, safe_right): (f32, f32),
) -> Vec<(f32, f32)> {
    lines
        .iter()
        .map(|line| {
            let width = line_advance(scaled, line, tracking);
            let left = match alignment {
                TitleAlignment::Left => safe_left,
                TitleAlignment::Center => (safe_left + safe_right - width) * 0.5,
                TitleAlignment::Right => safe_right - width,
            };
            (left, width)
        })
        .collect()
}

/// Paints the text's coverage `fill`: its shadow, then its stroke, then
/// its fill colour.
fn paint_text(
    frame: &mut CpuFrame,
    fill: &[f32],
    title: &Title,
    style: &TitleStyle,
) -> Result<(), TitleRenderError> {
    if let Some(shadow) = style.shadow {
        let mask = crate::title_shadow::shadow_mask(fill, frame.width, frame.height, &shadow);
        composite_mask(frame, &mask, shadow.color)?;
    }
    if let Some(stroke) = title.stroke {
        let stroke_mask = dilate_mask(fill, frame.width, frame.height, stroke.width);
        composite_mask(frame, &stroke_mask, stroke.color)?;
    }
    composite_mask(frame, fill, title.fill)
}

fn line_advance<F: Font>(font: &ab_glyph::PxScaleFont<&F>, line: &str, tracking: f32) -> f32 {
    let mut width = 0.0;
    let mut previous = None;
    for character in line.chars() {
        let glyph = font.glyph_id(character);
        if let Some(prior) = previous {
            width += font.kern(prior, glyph) + tracking;
        }
        width += font.h_advance(glyph);
        previous = Some(glyph);
    }
    width
}

/// Fully covers `[left, top, right, bottom]` in a mask `width` wide.
fn mark_rectangle(mask: &mut [f32], width: usize, [left, top, right, bottom]: [f32; 4]) {
    if width == 0 {
        return;
    }
    let height = mask.len() / width;
    let start_x = left.floor().max(0.0) as usize;
    let start_y = top.floor().max(0.0) as usize;
    let end_x = (right.ceil().max(0.0) as usize).min(width);
    let end_y = (bottom.ceil().max(0.0) as usize).min(height);
    for y in start_y..end_y {
        for x in start_x..end_x {
            mask[y * width + x] = 1.0;
        }
    }
}

/// Draws one line's letters into `mask` (`width` pixels across); returns
/// the line's baseline.
fn rasterize_line(
    mask: &mut [f32],
    width: usize,
    font: &FontRef<'_>,
    scale: PxScale,
    line: &str,
    layout: &LineLayout,
) -> f32 {
    let scaled = font.as_scaled(scale);
    let baseline = layout.top + scaled.ascent() + (layout.line_height - scaled.height()) * 0.5;
    let height = if width == 0 { 0 } else { mask.len() / width };
    let mut cursor = layout.left;
    let mut previous = None;
    for character in line.chars().take(layout.visible) {
        let glyph_id = scaled.glyph_id(character);
        if let Some(prior) = previous {
            cursor += scaled.kern(prior, glyph_id) + layout.tracking;
        }
        let glyph = glyph_id.with_scale_and_position(scale, point(cursor, baseline));
        if let Some(outlined) = font.outline_glyph(glyph) {
            let bounds = outlined.px_bounds();
            outlined.draw(|x, y, coverage| {
                let py = bounds.min.y as i64 + i64::from(y);
                let lean = if layout.italic {
                    ((baseline - py as f32) * ITALIC_SLANT).round() as i64
                } else {
                    0
                };
                let px = bounds.min.x as i64 + i64::from(x) + lean;
                let (Ok(px), Ok(py)) = (usize::try_from(px), usize::try_from(py)) else {
                    return;
                };
                if px < width && py < height {
                    let index = py * width + px;
                    mask[index] = mask[index].max(coverage);
                }
            });
        }
        cursor += scaled.h_advance(glyph_id);
        previous = Some(glyph_id);
    }
    baseline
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
        // Overlaps (an underline through descenders, slanted neighbours)
        // can add up past full coverage.
        if coverage > 0.0 {
            let foreground = rgba(color, coverage.min(1.0));
            frame.pixels[index] =
                composite_over(frame.pixels[index], foreground, BlendMode::Normal)
                    .map_err(|_| TitleRenderError::InvalidInput)?;
        }
    }
    Ok(())
}

pub(crate) fn composite_at(
    frame: &mut CpuFrame,
    x: usize,
    y: usize,
    color: RgbaColor,
    coverage: f32,
) {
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

    /// The rows and columns a style's drawing covers: (top, bottom, left,
    /// right) of every non-transparent pixel.
    fn drawn_bounds(style: TitleStyle) -> Result<[usize; 4], Box<dyn std::error::Error>> {
        let plain = Title {
            stroke: None,
            background: None,
            ..title()
        };
        let mut frame = transparent_frame(320, 180)?;
        render_styled_titles(
            &mut frame,
            &[(&plain, style)],
            RationalTime::from_integer(2),
        )?;
        let mut bounds = [usize::MAX, 0, usize::MAX, 0];
        for (index, pixel) in frame.pixels.iter().enumerate() {
            if pixel.alpha > 0.0 {
                let (x, y) = (index % 320, index / 320);
                bounds = [
                    bounds[0].min(y),
                    bounds[1].max(y),
                    bounds[2].min(x),
                    bounds[3].max(x),
                ];
            }
        }
        Ok(bounds)
    }

    /// A plain title's pixels in `family` and `weight`.
    fn drawn_in(
        family: &str,
        weight: TitleFontWeight,
    ) -> Result<Vec<Rgba>, Box<dyn std::error::Error>> {
        let plain = Title {
            text: "Wide Prism 0".to_owned(),
            font_family: family.to_owned(),
            font_weight: weight,
            stroke: None,
            background: None,
            ..title()
        };
        let mut frame = transparent_frame(320, 180)?;
        render_styled_titles(
            &mut frame,
            &[(&plain, TitleStyle::DEFAULT)],
            RationalTime::from_integer(2),
        )?;
        Ok(frame.pixels.into_vec())
    }

    #[test]
    fn titles_draw_in_their_packaged_family_and_others_in_inter()
    -> Result<(), Box<dyn std::error::Error>> {
        for weight in [TitleFontWeight::Regular, TitleFontWeight::Bold] {
            let drawn = FontFamily::ALL
                .into_iter()
                .map(|family| drawn_in(family.name(), weight))
                .collect::<Result<Vec<_>, _>>()?;
            for (index, pixels) in drawn.iter().enumerate() {
                assert!(pixels.iter().any(|pixel| pixel.alpha > 0.0));
                for other in &drawn[index + 1..] {
                    assert_ne!(pixels, other, "each family draws its own letters");
                }
            }
            assert_eq!(drawn_in("Unavailable Family", weight)?, drawn[0]);
            assert_eq!(drawn_in("jetbrains mono", weight)?, drawn[4]);
        }
        Ok(())
    }

    #[test]
    fn styles_change_where_the_text_is_drawn() -> Result<(), Box<dyn std::error::Error>> {
        let plain = drawn_bounds(TitleStyle::DEFAULT)?;
        let wide = drawn_bounds(TitleStyle {
            tracking: 0.5,
            ..TitleStyle::DEFAULT
        })?;
        assert!(
            wide[3] - wide[2] > plain[3] - plain[2] + 40,
            "letters spread"
        );
        let raised = drawn_bounds(TitleStyle {
            offset: [0.0, -0.5],
            ..TitleStyle::DEFAULT
        })?;
        assert_eq!(plain[0] - raised[0], 90, "half the frame higher");
        let underlined = drawn_bounds(TitleStyle {
            underline: true,
            ..TitleStyle::DEFAULT
        })?;
        assert!(underlined[1] > plain[1], "a line below the letters");
        let leaning = drawn_bounds(TitleStyle {
            italic: true,
            ..TitleStyle::DEFAULT
        })?;
        assert_ne!(leaning, plain);
        let shadowed = drawn_bounds(TitleStyle {
            shadow: Some(prism_project::TitleShadow {
                color: RgbaColor {
                    red: 0.0,
                    green: 0.0,
                    blue: 0.0,
                    alpha: 0.8,
                },
                distance: 6.0,
                angle: 45.0,
                softness: 0.0,
            }),
            ..TitleStyle::DEFAULT
        })?;
        assert!(shadowed[1] >= plain[1] + 4 && shadowed[3] >= plain[3] + 4);
        Ok(())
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

    /// The 320 × 180 frame `style`'s title draws at `tenths` of a second
    /// into it (it starts at 2 s and lasts 3).
    fn animated(style: &TitleStyle, tenths: i64) -> Result<CpuFrame, Box<dyn std::error::Error>> {
        let mut frame = transparent_frame(320, 180)?;
        render_styled_titles(
            &mut frame,
            &[(&title(), style.clone())],
            RationalTime::new(20 + tenths, 10)?,
        )?;
        Ok(frame)
    }

    fn coverage(frame: &CpuFrame) -> f32 {
        frame.pixels.iter().map(|pixel| pixel.alpha).sum()
    }

    fn animation(
        entrance: Option<prism_project::TitleMoveKind>,
        exit: Option<prism_project::TitleMoveKind>,
        motion: TitleMotion,
    ) -> Result<TitleStyle, Box<dyn std::error::Error>> {
        let second = |kind| -> Result<_, prism_timeline::TimeError> {
            Ok(prism_project::TitleMove {
                kind,
                duration: RationalTime::new(1, 1)?,
                ease: prism_project::TitleEase::Linear,
            })
        };
        Ok(TitleStyle {
            animation: prism_project::TitleAnimation {
                entrance: entrance.map(second).transpose()?,
                exit: exit.map(second).transpose()?,
                motion,
            },
            ..TitleStyle::DEFAULT
        })
    }

    #[test]
    fn keyframes_fade_grow_and_move_a_title() -> Result<(), Box<dyn std::error::Error>> {
        use prism_project::{KeyframeInterpolation, TitleKeyframe, TitleProperty};
        // The title starts at 2 s; keyframe times count from there.
        let key =
            |property, tenths: i64, value| -> Result<TitleKeyframe, prism_timeline::TimeError> {
                Ok(TitleKeyframe {
                    property,
                    time: RationalTime::new(tenths, 10)?,
                    value,
                    interpolation: KeyframeInterpolation::Linear,
                })
            };
        let keyed = |keys: Vec<TitleKeyframe>| TitleStyle {
            keyframes: keys,
            ..TitleStyle::DEFAULT
        };
        let still = animated(&TitleStyle::DEFAULT, 10)?;
        // Opacity 0 → 1 over the first second: hidden, then half, then all.
        let fade = keyed(vec![
            key(TitleProperty::Opacity, 0, 0.0)?,
            key(TitleProperty::Opacity, 10, 1.0)?,
        ]);
        assert!(coverage(&animated(&fade, 0)?) <= 0.0);
        let half = coverage(&animated(&fade, 5)?);
        assert!(half > 0.0 && half < coverage(&still), "{half}");
        assert_eq!(animated(&fade, 10)?.pixels, still.pixels, "at rest");
        // Scale 2 draws larger than as set, so not by the fast path.
        let grown = coverage(&animated(
            &keyed(vec![key(TitleProperty::Scale, 0, 2.0)?]),
            10,
        )?);
        assert!(grown > coverage(&still) * 2.0, "{grown}");
        // Position Y −0.25 lifts it a quarter of the frame (45 of 180 rows).
        let bounds = |frame: &CpuFrame| {
            frame
                .pixels
                .iter()
                .enumerate()
                .filter(|(_, pixel)| pixel.alpha > 0.0)
                .map(|(index, _)| index / frame.width)
                .min()
        };
        let lifted = animated(&keyed(vec![key(TitleProperty::PositionY, 0, -0.25)?]), 10)?;
        let (top, moved) = (
            bounds(&still).ok_or("still")?,
            bounds(&lifted).ok_or("lifted")?,
        );
        assert!(top.abs_diff(moved + 45) <= 1, "{top} {moved}");
        Ok(())
    }

    #[test]
    fn moves_in_and_out_change_the_drawing_and_rest_as_a_still_title()
    -> Result<(), Box<dyn std::error::Error>> {
        use prism_project::{TitleEdge, TitleMoveKind, TitleRevealUnit};
        let still = animated(&TitleStyle::DEFAULT, 15)?;
        let faded = animation(Some(TitleMoveKind::Fade), None, TitleMotion::Still)?;
        assert_eq!(animated(&faded, 15)?.pixels, still.pixels, "at rest");
        assert!(
            coverage(&animated(&faded, 0)?) <= 0.0,
            "hidden at the start"
        );
        let half = coverage(&animated(&faded, 5)?) / coverage(&still);
        assert!((half - 0.5).abs() < 0.01, "half faded in: {half}");

        let slid = animation(
            None,
            Some(TitleMoveKind::Slide(TitleEdge::Left)),
            TitleMotion::Still,
        )?;
        assert_eq!(animated(&slid, 15)?.pixels, still.pixels);
        let leaving = animated(&slid, 25)?;
        let rightmost = |frame: &CpuFrame| {
            frame
                .pixels
                .iter()
                .enumerate()
                .filter(|(_, pixel)| pixel.alpha > 0.0)
                .map(|(index, _)| index % 320)
                .max()
        };
        assert_eq!(
            rightmost(&leaving)
                .zip(rightmost(&still))
                .map(|(a, b)| b - a),
            Some(160),
            "half a frame to the left"
        );

        let grown = animation(Some(TitleMoveKind::Scale), None, TitleMotion::Still)?;
        let quarter = coverage(&animated(&grown, 5)?) / coverage(&still);
        assert!(
            (quarter - 0.25).abs() < 0.03,
            "half size covers a quarter: {quarter}"
        );

        let typed = animation(
            Some(TitleMoveKind::Typewriter(TitleRevealUnit::Character)),
            None,
            TitleMotion::Still,
        )?;
        let plain = Title {
            background: None,
            stroke: None,
            ..title()
        };
        let typed_frame = |tenths: i64| -> Result<CpuFrame, Box<dyn std::error::Error>> {
            let mut frame = transparent_frame(320, 180)?;
            render_styled_titles(
                &mut frame,
                &[(&plain, typed.clone())],
                RationalTime::new(20 + tenths, 10)?,
            )?;
            Ok(frame)
        };
        // "Prism" at 0.4 s shows two letters, at the same place as in full.
        let two = typed_frame(4)?;
        let full = typed_frame(15)?;
        assert!(coverage(&two) > 0.0 && coverage(&two) < coverage(&full) * 0.6);
        let leftmost = |frame: &CpuFrame| {
            frame
                .pixels
                .iter()
                .enumerate()
                .filter(|(_, pixel)| pixel.alpha > 0.0)
                .map(|(index, _)| index % 320)
                .min()
        };
        assert_eq!(leftmost(&two), leftmost(&full), "letters keep their places");
        Ok(())
    }

    #[test]
    fn rolls_and_crawls_cross_the_frame_over_the_title() -> Result<(), Box<dyn std::error::Error>> {
        let rows = |frame: &CpuFrame| {
            let drawn = frame
                .pixels
                .iter()
                .enumerate()
                .filter(|(_, pixel)| pixel.alpha > 0.0)
                .map(|(index, _)| index / 320)
                .collect::<Vec<_>>();
            drawn.iter().min().copied().zip(drawn.iter().max().copied())
        };
        let roll = animation(None, None, TitleMotion::Roll)?;
        assert_eq!(
            rows(&animated(&roll, 0)?),
            None,
            "below the frame at the start"
        );
        let middle = rows(&animated(&roll, 15)?).ok_or("drawn halfway")?;
        assert!(
            middle.0 > 40 && middle.1 < 140,
            "near the middle: {middle:?}"
        );
        let later = rows(&animated(&roll, 20)?).ok_or("drawn later")?;
        assert!(later.1 < middle.1, "rolling up");

        let crawl = animation(None, None, TitleMotion::Crawl)?;
        assert!(
            coverage(&animated(&crawl, 0)?) <= 0.0,
            "past the right edge"
        );
        let early = animated(&crawl, 6)?;
        let late = animated(&crawl, 24)?;
        let centre = |frame: &CpuFrame| {
            let (sum, count) = frame
                .pixels
                .iter()
                .enumerate()
                .filter(|(_, pixel)| pixel.alpha > 0.0)
                .fold((0.0, 0.0), |(sum, count), (index, _)| {
                    (sum + (index % 320) as f32, count + 1.0)
                });
            sum / count
        };
        assert!(centre(&early) > centre(&late) + 100.0, "crawling left");
        Ok(())
    }
}
