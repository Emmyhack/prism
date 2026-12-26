//! The Program picture's scopes: measured from the decoded frame as the
//! chosen signal (Rec.709, PQ or HLG), drawn as density images under a
//! calibrated graticule. Every pixel is measured while paused; playback
//! samples 65,536 so the picture keeps up.

use super::theme;
use crate::i18n::{en, tr_args, tr_with};
use crate::native_ui::toolkit::Image;
use egui::{Align2, Color32, Painter, Pos2, Rect, Stroke, TextureHandle, pos2, vec2};
use prism_color::{ScopeFrame, ScopeSettings, ScopeSignal, measure_scopes};
use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

/// Pixels a playing frame is sampled down to.
const PLAYBACK_SAMPLES: usize = 65_536;
/// HDR highlights above this are counted as over the limit.
const NITS_LIMIT: f32 = 1000.0;
/// HDR reference white (ITU-R BT.2408).
const REFERENCE_WHITE: f32 = 203.0;
const TRACE: Color32 = Color32::from_rgb(0x9a, 0xc8, 0xb5);
const GRID: Color32 = Color32::from_rgba_premultiplied(0x50, 0x52, 0x5c, 0x90);
pub(super) const BACKGROUND: Color32 = Color32::from_rgb(0x10, 0x13, 0x19);

/// The signal for the `scope_signal` property: 0 Rec.709, 1 PQ, 2 HLG.
pub(super) const fn signal(index: i32) -> ScopeSignal {
    match index {
        1 => ScopeSignal::Pq,
        2 => ScopeSignal::Hlg,
        _ => ScopeSignal::Rec709,
    }
}

/// One frame's measurements and their density textures.
pub(super) struct Measured {
    source: Arc<egui::ColorImage>,
    signal: ScopeSignal,
    sampled: bool,
    pub(super) frame: ScopeFrame,
    waveform: TextureHandle,
    parade: [TextureHandle; 3],
    vectors: TextureHandle,
}

/// The last measurement, kept until the frame, signal or sampling changes.
#[derive(Default)]
pub(super) struct ScopeCache {
    current: RefCell<Option<Rc<Measured>>>,
}

impl ScopeCache {
    /// The scopes for `image` read as `signal`; `None` for an empty image.
    pub(super) fn measure(
        &self,
        ctx: &egui::Context,
        image: &Image,
        signal: ScopeSignal,
        sampled: bool,
    ) -> Option<Rc<Measured>> {
        let source = image.pixels()?;
        if let Some(current) = self.current.borrow().as_ref()
            && Arc::ptr_eq(&current.source, source)
            && current.signal == signal
            && current.sampled == sampled
        {
            return Some(Rc::clone(current));
        }
        let settings = if sampled {
            ScopeSettings {
                columns: 128,
                levels: 128,
                vector_bins: 64,
                sample_ceiling: Some(PLAYBACK_SAMPLES),
                nits_limit: NITS_LIMIT,
            }
        } else {
            ScopeSettings {
                columns: 256,
                levels: 256,
                vector_bins: 128,
                sample_ceiling: None,
                nits_limit: NITS_LIMIT,
            }
        };
        let [width, height] = source.size;
        let frame = measure_scopes(source.as_raw(), (width, height), signal, settings);
        let (columns, levels, bins) = (frame.columns, frame.levels, frame.vector_bins);
        let plane = columns * levels;
        let texture = |name: &str, values: &[f32], size: [usize; 2], tint: Color32| {
            ctx.load_texture(
                format!("scope-{name}"),
                density_image(values, size, tint),
                egui::TextureOptions::LINEAR,
            )
        };
        let tints = [
            Color32::from_rgb(0xe0, 0x6a, 0x6a),
            Color32::from_rgb(0x6a, 0xc8, 0x7a),
            Color32::from_rgb(0x6a, 0x8c, 0xe6),
        ];
        let channel = |index: usize| {
            let values = frame
                .parade
                .get(index * plane..(index + 1) * plane)
                .unwrap_or(&[]);
            texture(
                &format!("parade-{index}"),
                values,
                [columns, levels],
                tints[index],
            )
        };
        let measured = Rc::new(Measured {
            source: Arc::clone(source),
            signal,
            sampled,
            waveform: texture("waveform", &frame.waveform, [columns, levels], TRACE),
            parade: [channel(0), channel(1), channel(2)],
            vectors: texture("vectors", &frame.vectorscope, [bins, bins], TRACE),
            frame,
        });
        *self.current.borrow_mut() = Some(Rc::clone(&measured));
        Some(measured)
    }
}

#[cfg(test)]
impl ScopeCache {
    /// The last measurement.
    pub(super) fn last(&self) -> Option<Rc<Measured>> {
        self.current.borrow().clone()
    }
}

/// A density plane as a tinted image whose opacity follows the density.
fn density_image(values: &[f32], [width, height]: [usize; 2], tint: Color32) -> egui::ColorImage {
    if values.len() != width * height || values.is_empty() {
        return egui::ColorImage::new([1, 1], vec![Color32::TRANSPARENT]);
    }
    let pixels = values
        .iter()
        .map(|value| {
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
            let alpha = (value.clamp(0.0, 1.0).sqrt() * 255.0).round() as u8;
            Color32::from_rgba_unmultiplied(tint.r(), tint.g(), tint.b(), alpha)
        })
        .collect();
    egui::ColorImage::new([width, height], pixels)
}

/// A graticule line: its code value from 0 to 1, its label, and whether it
/// marks a reference (HDR reference white or the highlight limit).
struct Level {
    code: f32,
    label: String,
    reference: bool,
}

/// SDR code values in the chosen units: 0 IRE, 1 8-bit, 2 10-bit video
/// levels. The frame is full-range RGB, so code 0 is black (16 or 64).
pub(super) fn sdr_value(code: f32, units: i32) -> String {
    match units {
        1 => format!("{:.0}", 16.0 + 219.0 * code),
        2 => format!("{:.0}", 64.0 + 876.0 * code),
        _ => format!("{:.0}", 100.0 * code),
    }
}

/// Graticule lines for the signal.
fn levels(signal: ScopeSignal, units: i32) -> Vec<Level> {
    let level = |code: f32, label: String, reference: bool| Level {
        code,
        label,
        reference,
    };
    match signal {
        ScopeSignal::Rec709 => {
            let suffix = if units == 0 { " IRE" } else { "" };
            [0.0, 0.25, 0.5, 0.75, 1.0]
                .into_iter()
                .map(|code| level(code, format!("{}{suffix}", sdr_value(code, units)), false))
                .collect()
        }
        ScopeSignal::Pq => [
            0.1,
            1.0,
            10.0,
            100.0,
            REFERENCE_WHITE,
            NITS_LIMIT,
            4000.0,
            10_000.0,
        ]
        .into_iter()
        .map(|nits| {
            let reference = [REFERENCE_WHITE, NITS_LIMIT].contains(&nits);
            level(
                signal.code(nits),
                tr_with("{} nits", &nits.to_string()),
                reference,
            )
        })
        .collect(),
        ScopeSignal::Hlg => [0.0, 0.25, 0.5, 0.75, 1.0]
            .into_iter()
            .map(|code| {
                let label = if (code - 0.75_f32).abs() < f32::EPSILON {
                    tr_with("75% · {} nits", &REFERENCE_WHITE.to_string())
                } else {
                    format!("{:.0}%", code * 100.0)
                };
                level(code, label, (code - 0.75_f32).abs() < f32::EPSILON)
            })
            .collect(),
    }
}

/// The stats line under the scope.
#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
pub(super) fn stats_line(frame: &ScopeFrame, units: i32) -> String {
    let stats = frame.stats;
    let percent = |share: f32| format!("{:.1}%", share * 100.0);
    let samples = tr_with("{} pixels measured", &group(stats.samples));
    match frame.signal {
        ScopeSignal::Rec709 => {
            let unit = match units {
                1 => "8-bit",
                2 => "10-bit",
                _ => "IRE",
            };
            tr_args(
                "Peak {} {} · {} clipped · {} crushed · {}",
                &[
                    &sdr_value(stats.peak_luma, units),
                    unit,
                    &percent(stats.clipped),
                    &percent(stats.crushed),
                    &samples,
                ],
            )
        }
        ScopeSignal::Pq | ScopeSignal::Hlg => tr_args(
            "Peak {} nits · {} over {} nits · {} clipped · {}",
            &[
                &group(stats.peak_nits.round().max(0.0) as u64),
                &percent(stats.over_limit),
                &group(NITS_LIMIT as u64),
                &percent(stats.clipped),
                &samples,
            ],
        ),
    }
}

/// `n` with thousands separators.
fn group(value: u64) -> String {
    let digits = value.to_string();
    let mut out = String::new();
    for (index, digit) in digits.chars().enumerate() {
        if index > 0 && (digits.len() - index).is_multiple_of(3) {
            out.push(',');
        }
        out.push(digit);
    }
    out
}

/// Draws the scope: 0 histogram, 1 waveform, 2 vectorscope, 3 RGB parade.
/// `labels` writes the graticule values, for plots with room for them;
/// `background` fills the plot first (transparent for a HUD).
pub(super) fn draw(
    painter: &Painter,
    rect: Rect,
    mode: i32,
    measured: &Measured,
    units: i32,
    labels: bool,
    background: Color32,
) {
    painter.rect_filled(rect, 0.0, background);
    let painter = painter.with_clip_rect(rect);
    let lines = levels(measured.frame.signal, units);
    match mode {
        0 => histogram(&painter, rect, &measured.frame.histogram, &lines, labels),
        1 => {
            image(&painter, &measured.waveform, rect);
            graticule(&painter, rect, &lines, labels);
        }
        3 => {
            let gap = 4.0;
            let section = (rect.width() - gap * 2.0) / 3.0;
            for (index, texture) in (0_u8..).zip(&measured.parade) {
                let left = rect.left() + f32::from(index) * (section + gap);
                let part =
                    Rect::from_min_size(pos2(left, rect.top()), vec2(section, rect.height()));
                image(&painter, texture, part);
                graticule(&painter, part, &lines, labels && index == 0);
            }
        }
        _ => vectorscope(&painter, rect, measured, labels),
    }
}

fn image(painter: &Painter, texture: &TextureHandle, rect: Rect) {
    let uv = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
    painter.image(texture.id(), rect, uv, Color32::WHITE);
}

fn line_stroke(level: &Level) -> Stroke {
    Stroke::new(
        1.0,
        if level.reference {
            theme::WARNING.gamma_multiply(0.7)
        } else {
            GRID
        },
    )
}

/// Horizontal lines at each level, bottom (code 0) to top (code 1).
fn graticule(painter: &Painter, rect: Rect, lines: &[Level], labels: bool) {
    for level in lines {
        let y = rect.bottom() - rect.height() * level.code;
        painter.hline(
            rect.x_range(),
            y.clamp(rect.top() + 0.5, rect.bottom() - 0.5),
            line_stroke(level),
        );
        if labels {
            painter.text(
                pos2(rect.left() + 3.0, (y - 1.0).max(rect.top() + 9.0)),
                Align2::LEFT_BOTTOM,
                &level.label,
                theme::font(8.0),
                if level.reference {
                    theme::WARNING
                } else {
                    theme::text_faint()
                },
            );
        }
    }
}

/// Y′ histogram, code 0 on the left, with the levels as vertical lines.
fn histogram(painter: &Painter, rect: Rect, bins: &[f32], lines: &[Level], labels: bool) {
    #[allow(clippy::cast_precision_loss)]
    let pitch = rect.width() / bins.len().max(1) as f32;
    let mut x = rect.left();
    for value in bins {
        let height = value.clamp(0.0, 1.0) * rect.height();
        if height > 0.0 {
            painter.rect_filled(
                Rect::from_min_max(
                    pos2(x, rect.bottom() - height.max(1.0)),
                    pos2(x + pitch, rect.bottom()),
                ),
                0.0,
                TRACE.gamma_multiply(0.8),
            );
        }
        x += pitch;
    }
    for level in lines {
        let x = rect.left() + rect.width() * level.code;
        painter.vline(
            x.clamp(rect.left() + 0.5, rect.right() - 0.5),
            rect.y_range(),
            line_stroke(level),
        );
        if labels {
            painter.text(
                pos2(x + 2.0, rect.top() + 2.0),
                Align2::LEFT_TOP,
                &level.label,
                theme::font(8.0),
                if level.reference {
                    theme::WARNING
                } else {
                    theme::text_faint()
                },
            );
        }
    }
}

/// Where Cb and Cr (each -0.5 to 0.5) fall in `square`.
fn chroma_point(square: Rect, (cb, cr): (f32, f32)) -> Pos2 {
    pos2(
        square.left() + square.width() * (cb + 0.5),
        square.top() + square.height() * (0.5 - cr),
    )
}

/// The vectorscope with 75% and 100% colour-bar targets and the skin-tone
/// line, all placed with the signal's own luma coefficients.
fn vectorscope(painter: &Painter, rect: Rect, measured: &Measured, labels: bool) {
    // Room outside the circle for the 100% targets and their names.
    let margin = if labels { 24.0 } else { 6.0 };
    let side = (rect.width().min(rect.height()) - margin).max(1.0);
    let square = Rect::from_center_size(rect.center(), vec2(side, side));
    image(painter, &measured.vectors, square);
    let centre = square.center();
    painter.circle_stroke(centre, side / 2.0, Stroke::new(1.0, GRID));
    painter.hline(square.x_range(), centre.y, Stroke::new(1.0, GRID));
    painter.vline(centre.x, square.y_range(), Stroke::new(1.0, GRID));
    // Skin tones fall near 123° from +Cb.
    let angle = 123_f32.to_radians();
    let skin = chroma_point(square, (0.5 * angle.cos(), 0.5 * angle.sin()));
    painter.line_segment(
        [centre, skin],
        Stroke::new(1.0, theme::WARNING.gamma_multiply(0.6)),
    );
    let signal = measured.frame.signal;
    let bars = [
        ("R", [1.0, 0.0, 0.0]),
        (en("Mg"), [1.0, 0.0, 1.0]),
        ("B", [0.0, 0.0, 1.0]),
        (en("Cy"), [0.0, 1.0, 1.0]),
        ("G", [0.0, 1.0, 0.0]),
        (en("Yl"), [1.0, 1.0, 0.0]),
    ];
    let target = Stroke::new(1.0, theme::ACCENT_TEXT.gamma_multiply(0.8));
    for (name, rgb) in bars {
        let full = chroma_point(square, signal.chroma(rgb));
        let bar75 = chroma_point(square, signal.chroma(rgb.map(|value: f32| value * 0.75)));
        painter.rect_stroke(
            Rect::from_center_size(full, vec2(8.0, 8.0)),
            0.0,
            target,
            egui::StrokeKind::Middle,
        );
        painter.circle_stroke(bar75, 3.0, target);
        if labels {
            let outward = (full - centre).normalized() * 11.0;
            painter.text(
                full + outward,
                Align2::CENTER_CENTER,
                name,
                theme::font(8.0),
                theme::ACCENT_TEXT,
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{group, levels, sdr_value, signal};
    use prism_color::ScopeSignal;

    #[test]
    fn levels_read_in_the_chosen_units() {
        assert_eq!(sdr_value(1.0, 0), "100");
        assert_eq!(sdr_value(0.0, 1), "16");
        assert_eq!(sdr_value(1.0, 1), "235");
        assert_eq!(sdr_value(1.0, 2), "940");
        assert_eq!(group(1_234_567), "1,234,567");
        assert_eq!(signal(1), ScopeSignal::Pq);
        let pq = levels(ScopeSignal::Pq, 0);
        let white = pq.iter().find(|level| level.label == "203 nits");
        assert!(white.is_some_and(|level| level.reference && (level.code - 0.58).abs() < 0.01));
        let hlg = levels(ScopeSignal::Hlg, 0);
        assert!(
            hlg.iter()
                .any(|level| level.reference && level.label.starts_with("75%"))
        );
    }
}
