//! Level meters and the picture scopes, drawn in Studio's style: meters
//! run green to 75 %, yellow at 90 % and red at full scale with a peak-hold
//! line; the scope plot shows a luma histogram, a luma waveform or a chroma
//! vectorscope.

use crate::native_ui::LumaScopeColumn;
use egui::epaint::{Mesh, Vertex, WHITE_UV};
use egui::{Color32, Painter, Pos2, Rect, Stroke, pos2, vec2};

const GREEN: Color32 = Color32::from_rgb(0x4f, 0xae, 0x7f);
const YELLOW: Color32 = Color32::from_rgb(0xd6, 0xb1, 0x4b);
const RED: Color32 = Color32::from_rgb(0xd0, 0x64, 0x4f);
const TROUGH: Color32 = Color32::from_rgb(0x15, 0x15, 0x1b);
const HOLD: Color32 = Color32::from_rgb(0xe5, 0xde, 0xed);
const CLIPPED: Color32 = Color32::from_rgb(0xff, 0x6b, 0x5a);

/// The meter colour at `at` (0 to 1) of full scale.
fn ramp(at: f32) -> Color32 {
    if at <= 0.75 {
        GREEN
    } else if at <= 0.9 {
        GREEN.lerp_to_gamma(YELLOW, (at - 0.75) / 0.15)
    } else {
        YELLOW.lerp_to_gamma(RED, ((at - 0.9) / 0.1).min(1.0))
    }
}

/// A quad from `from` to `to` along the meter, coloured by the ramp.
fn band(mesh: &mut Mesh, corners: [Pos2; 4], from: f32, to: f32) {
    let base = u32::try_from(mesh.vertices.len()).unwrap_or(0);
    for (pos, at) in corners.into_iter().zip([from, from, to, to]) {
        mesh.vertices.push(Vertex {
            pos,
            uv: WHITE_UV,
            color: ramp(at),
        });
    }
    mesh.indices
        .extend([base, base + 1, base + 2, base, base + 2, base + 3]);
}

/// The ramp's stops between 0 and `level`.
fn stops(level: f32) -> Vec<f32> {
    let mut stops = vec![0.0];
    stops.extend([0.75, 0.9].into_iter().filter(|stop| *stop < level));
    stops.push(level);
    stops
}

/// A meter rising from the bottom of `rect`.
pub(super) fn vertical_meter(painter: &Painter, rect: Rect, level: f32, hold: f32, clipped: bool) {
    painter.rect_filled(rect, 0.0, TROUGH);
    let level = level.clamp(0.0, 1.0);
    let y = |at: f32| rect.bottom() - rect.height() * at;
    let mut mesh = Mesh::default();
    for pair in stops(level).windows(2) {
        let (from, to) = (pair[0], pair[1]);
        band(
            &mut mesh,
            [
                pos2(rect.left(), y(from)),
                pos2(rect.right(), y(from)),
                pos2(rect.right(), y(to)),
                pos2(rect.left(), y(to)),
            ],
            from,
            to,
        );
    }
    painter.add(mesh);
    if hold > 0.001 {
        let at = y(hold.clamp(0.0, 1.0));
        painter.rect_filled(
            Rect::from_min_size(pos2(rect.left(), at), vec2(rect.width(), 2.0)),
            0.0,
            if clipped { CLIPPED } else { HOLD },
        );
    }
}

/// A meter filling `rect` from the left.
#[allow(dead_code)] // First used by the track headers, ported with the Timeline.
pub(super) fn level_meter(painter: &Painter, rect: Rect, level: f32, hold: f32, clipped: bool) {
    painter.rect_filled(rect, 0.0, TROUGH);
    let level = level.clamp(0.0, 1.0);
    let x = |at: f32| rect.left() + rect.width() * at;
    let mut mesh = Mesh::default();
    for pair in stops(level).windows(2) {
        let (from, to) = (pair[0], pair[1]);
        band(
            &mut mesh,
            [
                pos2(x(from), rect.top()),
                pos2(x(from), rect.bottom()),
                pos2(x(to), rect.bottom()),
                pos2(x(to), rect.top()),
            ],
            from,
            to,
        );
    }
    painter.add(mesh);
    if hold > 0.001 {
        let at = x(hold.clamp(0.0, 1.0)) - 1.0;
        painter.rect_filled(
            Rect::from_min_size(pos2(at, rect.top()), vec2(2.0, rect.height())),
            0.0,
            if clipped { CLIPPED } else { HOLD },
        );
    }
}

/// The Program picture's measurements, as the runtime computes them.
#[derive(Default)]
pub(super) struct ScopeData {
    pub(super) histogram: Vec<f32>,
    pub(super) waveform: Vec<LumaScopeColumn>,
    pub(super) chroma: Vec<f32>,
    /// Red, then green, then blue waveform columns.
    pub(super) parade: Vec<LumaScopeColumn>,
}

/// The scope: 0 histogram, 1 waveform, 2 vectorscope, 3 RGB parade.
pub(super) fn scope_plot(painter: &Painter, rect: Rect, mode: i32, data: &ScopeData) {
    let (histogram, waveform, chroma) = (&data.histogram, &data.waveform, &data.chroma);
    painter.rect_filled(rect, 0.0, Color32::from_rgb(0x10, 0x13, 0x19));
    let painter = painter.with_clip_rect(rect);
    #[allow(clippy::cast_precision_loss)]
    match mode {
        0 => {
            let pitch = rect.width() / histogram.len().max(1) as f32;
            for (index, value) in histogram.iter().enumerate() {
                let edge = index < 2 || index + 2 >= histogram.len();
                let colour = if edge {
                    Color32::from_rgba_unmultiplied(0xd9, 0x89, 0x89, 0xcc)
                } else {
                    Color32::from_rgba_unmultiplied(0x9a, 0xc8, 0xb5, 0xcc)
                };
                let height = (value * rect.height()).max(1.0);
                painter.rect_filled(
                    Rect::from_min_size(
                        pos2(rect.left() + index as f32 * pitch, rect.bottom() - height),
                        vec2((pitch - 1.0).max(1.0), height),
                    ),
                    0.0,
                    colour,
                );
            }
        }
        1 => {
            let pitch = rect.width() / waveform.len().max(1) as f32;
            for (index, column) in waveform.iter().enumerate() {
                let top = rect.top() + rect.height() * (1.0 - column.high);
                let height = (rect.height() * (column.high - column.low)).max(1.0);
                painter.rect_filled(
                    Rect::from_min_size(
                        pos2(rect.left() + index as f32 * pitch, top),
                        vec2(pitch.max(1.0), height),
                    ),
                    0.0,
                    Color32::from_rgba_unmultiplied(0x9a, 0xc8, 0xb5, 0xaa),
                );
            }
            let guide = Stroke::new(1.0, Color32::from_rgba_unmultiplied(0xd9, 0x89, 0x89, 0x55));
            for level in [235.0, 16.0] {
                painter.hline(
                    rect.x_range(),
                    rect.top() + rect.height() * (1.0 - level / 255.0),
                    guide,
                );
            }
        }
        3 => rgb_parade(&painter, rect, &data.parade),
        _ => {
            let cell = vec2(rect.width() / 16.0, rect.height() / 16.0);
            for (index, density) in chroma.iter().enumerate() {
                let (column, row) = ((index % 16) as f32, (index / 16) as f32);
                let colour =
                    Color32::from_rgb(0x78, 0xd7, 0xc4).gamma_multiply(density.clamp(0.0, 1.0));
                painter.rect_filled(
                    Rect::from_min_size(
                        pos2(rect.left() + column * cell.x, rect.top() + row * cell.y),
                        cell.max(vec2(1.0, 1.0)),
                    ),
                    0.0,
                    colour,
                );
            }
            let axis = Stroke::new(1.0, Color32::from_rgba_unmultiplied(0x8b, 0x91, 0xa0, 0x44));
            painter.vline(rect.center().x, rect.y_range(), axis);
            painter.hline(rect.x_range(), rect.center().y, axis);
        }
    }
}

/// Red, green and blue waveforms side by side, with guides at 16 and 235.
fn rgb_parade(painter: &Painter, rect: Rect, parade: &[LumaScopeColumn]) {
    let per_channel = parade.len() / 3;
    if per_channel == 0 {
        return;
    }
    let colours = [
        Color32::from_rgba_unmultiplied(0xe0, 0x6a, 0x6a, 0xb0),
        Color32::from_rgba_unmultiplied(0x6a, 0xc8, 0x7a, 0xb0),
        Color32::from_rgba_unmultiplied(0x6a, 0x8c, 0xe6, 0xb0),
    ];
    let gap = 4.0;
    let section = (rect.width() - gap * 2.0) / 3.0;
    let guide = Stroke::new(1.0, Color32::from_rgba_unmultiplied(0xd9, 0x89, 0x89, 0x55));
    #[allow(clippy::cast_precision_loss)]
    for (channel, columns) in parade.chunks(per_channel).take(3).enumerate() {
        let left = rect.left() + channel as f32 * (section + gap);
        let pitch = section / columns.len() as f32;
        for (index, column) in columns.iter().enumerate() {
            let top = rect.top() + rect.height() * (1.0 - column.high);
            let height = (rect.height() * (column.high - column.low)).max(1.0);
            painter.rect_filled(
                Rect::from_min_size(
                    pos2(left + index as f32 * pitch, top),
                    vec2(pitch.max(1.0), height),
                ),
                0.0,
                colours[channel],
            );
        }
        for level in [235.0, 16.0] {
            painter.hline(
                left..=left + section,
                rect.top() + rect.height() * (1.0 - level / 255.0),
                guide,
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{GREEN, RED, YELLOW, ramp, stops};

    #[test]
    fn meters_run_green_to_yellow_to_red() {
        assert_eq!(ramp(0.5), GREEN);
        assert_eq!(ramp(0.9), YELLOW);
        assert_eq!(ramp(1.0), RED);
        assert_eq!(stops(0.5), [0.0, 0.5]);
        assert_eq!(stops(0.95), [0.0, 0.75, 0.9, 0.95]);
    }
}
