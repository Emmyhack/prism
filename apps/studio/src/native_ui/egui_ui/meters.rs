//! Level meters, drawn in Studio's style: meters run green to 75 %, yellow
//! at 90 % and red at full scale with a peak-hold line.

use egui::epaint::{Mesh, Vertex, WHITE_UV};
use egui::{Color32, Painter, Pos2, Rect, pos2, vec2};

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
