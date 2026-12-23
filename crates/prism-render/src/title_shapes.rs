//! Rasterizes a title's shapes (rectangles, ellipses and lines) with antialiased
//! edges, from signed distances to each outline. Shared by preview and
//! export through the title renderer, under the title's text.

#![allow(
    clippy::cast_possible_truncation,
    clippy::cast_precision_loss,
    clippy::cast_sign_loss
)]

use crate::CpuFrame;
use prism_compositor::{BlendMode, Rgba, composite_over};
use prism_project::{TitleShape, TitleShapeKind};

/// Draws `shapes` onto `frame` in order, the first at the back, each moved
/// by `shift` pixels.
pub(crate) fn draw_shapes(frame: &mut CpuFrame, shapes: &[TitleShape], shift: [f32; 2]) {
    for shape in shapes {
        draw_shape(frame, shape, shift);
    }
}

fn draw_shape(frame: &mut CpuFrame, shape: &TitleShape, shift: [f32; 2]) {
    let (width, height) = (frame.width as f32, frame.height as f32);
    let centre = [
        shape.center[0] * width + shift[0],
        shape.center[1] * height + shift[1],
    ];
    // A line is a bar as long as the box is wide and as thick as its stroke.
    let line = shape.kind == TitleShapeKind::Line;
    let half = if line {
        [
            shape.size[0] * width * 0.5,
            shape.stroke.map_or(0.0, |stroke| stroke.width * 0.5),
        ]
    } else {
        [shape.size[0] * width * 0.5, shape.size[1] * height * 0.5]
    };
    let radius = shape.corner_radius * 2.0 * half[0].min(half[1]);
    let (sin, cos) = shape.rotation.to_radians().sin_cos();
    // Every pixel the shape could touch, whatever its rotation.
    let reach = half[0].hypot(half[1]) + 1.0;
    let span = |middle: f32, limit: usize| {
        let low = (middle - reach).floor().clamp(0.0, limit as f32) as usize;
        let high = (middle + reach).ceil().clamp(0.0, limit as f32) as usize;
        low..high
    };
    for y in span(centre[1], frame.height) {
        for x in span(centre[0], frame.width) {
            let offset = [x as f32 + 0.5 - centre[0], y as f32 + 0.5 - centre[1]];
            // Turned back by the rotation into the shape's own axes.
            let local = [
                offset[0] * cos + offset[1] * sin,
                offset[1] * cos - offset[0] * sin,
            ];
            let distance = match shape.kind {
                TitleShapeKind::Rectangle => rectangle_distance(local, half, radius),
                TitleShapeKind::Ellipse => ellipse_distance(local, half),
                TitleShapeKind::Line => rectangle_distance(local, half, 0.0),
            };
            let inside = coverage(distance);
            if inside <= 0.0 {
                continue;
            }
            if line {
                if let Some(stroke) = shape.stroke {
                    crate::title::composite_at(frame, x, y, stroke.color, inside * shape.opacity);
                }
                continue;
            }
            let ring = shape
                .stroke
                .map(|stroke| (stroke.color, inside - coverage(distance + stroke.width)))
                .filter(|&(_, ring)| ring > 0.0);
            if shape.opacity < 1.0 {
                // Fill and stroke fade together, as one layer.
                let layer = |color: prism_project::RgbaColor, amount: f32| Rgba {
                    red: color.red,
                    green: color.green,
                    blue: color.blue,
                    alpha: (color.alpha * amount).clamp(0.0, 1.0),
                };
                let mut together = shape.fill.map_or(CLEAR, |fill| layer(fill, inside));
                if let Some((color, ring)) = ring {
                    together = composite_over(together, layer(color, ring), BlendMode::Normal)
                        .unwrap_or(together);
                }
                together.alpha *= shape.opacity;
                let index = y * frame.width + x;
                if let Ok(result) = composite_over(frame.pixels[index], together, BlendMode::Normal)
                {
                    frame.pixels[index] = result;
                }
                continue;
            }
            if let Some(fill) = shape.fill {
                crate::title::composite_at(frame, x, y, fill, inside);
            }
            if let Some((color, ring)) = ring {
                crate::title::composite_at(frame, x, y, color, ring);
            }
        }
    }
}

const CLEAR: Rgba = Rgba {
    red: 0.0,
    green: 0.0,
    blue: 0.0,
    alpha: 0.0,
};

/// How much of a pixel lies inside an edge `distance` away (negative
/// inside), over a one-pixel ramp.
fn coverage(distance: f32) -> f32 {
    (0.5 - distance).clamp(0.0, 1.0)
}

/// Signed distance from `point` to a rectangle of half-size `half` with
/// corners rounded by `radius`.
fn rectangle_distance(point: [f32; 2], half: [f32; 2], radius: f32) -> f32 {
    let q = [
        point[0].abs() - half[0] + radius,
        point[1].abs() - half[1] + radius,
    ];
    let outside = q[0].max(0.0).hypot(q[1].max(0.0));
    outside + q[0].max(q[1]).min(0.0) - radius
}

/// Close to the signed distance from `point` to an ellipse with semi-axes
/// `half`: exact on the axes and good to a pixel near the edge, which is
/// all the antialiasing needs.
fn ellipse_distance(point: [f32; 2], half: [f32; 2]) -> f32 {
    let k0 = (point[0] / half[0]).hypot(point[1] / half[1]);
    let k1 = (point[0] / (half[0] * half[0])).hypot(point[1] / (half[1] * half[1]));
    if k1 <= f32::EPSILON {
        return -half[0].min(half[1]);
    }
    k0 * (k0 - 1.0) / k1
}

#[cfg(test)]
mod tests {
    use super::*;
    use prism_compositor::Rgba;
    use prism_project::{RgbaColor, TitleStroke};

    const RED: RgbaColor = RgbaColor {
        red: 1.0,
        green: 0.0,
        blue: 0.0,
        alpha: 1.0,
    };
    const BLUE: RgbaColor = RgbaColor {
        red: 0.0,
        green: 0.0,
        blue: 1.0,
        alpha: 1.0,
    };

    fn frame() -> Result<CpuFrame, Box<dyn std::error::Error>> {
        Ok(CpuFrame::new(
            100,
            50,
            vec![
                Rgba {
                    red: 0.0,
                    green: 0.0,
                    blue: 0.0,
                    alpha: 0.0
                };
                5_000
            ],
        )?)
    }

    fn at(frame: &CpuFrame, x: usize, y: usize) -> Rgba {
        frame.pixels[y * frame.width + x]
    }

    fn shape(kind: TitleShapeKind) -> TitleShape {
        TitleShape {
            kind,
            center: [0.5, 0.5],
            size: [0.4, 0.4],
            rotation: 0.0,
            corner_radius: 0.0,
            fill: Some(RED),
            stroke: None,
            opacity: 1.0,
        }
    }

    #[test]
    fn a_rectangle_fills_its_box_and_nothing_else() -> Result<(), Box<dyn std::error::Error>> {
        // 40 × 20 pixels centred on (50, 25): x 30-70, y 15-35.
        let mut frame = frame()?;
        draw_shapes(&mut frame, &[shape(TitleShapeKind::Rectangle)], [0.0, 0.0]);
        assert!((at(&frame, 50, 25).red - 1.0).abs() < 1e-6);
        assert!((at(&frame, 30, 15).alpha - 1.0).abs() < 1e-6, "corner");
        assert!(at(&frame, 29, 25).alpha <= 0.0);
        assert!(at(&frame, 50, 35).alpha <= 0.0);
        let covered = frame.pixels.iter().filter(|p| p.alpha > 0.0).count();
        assert_eq!(covered, 40 * 20);
        Ok(())
    }

    #[test]
    fn rounding_ellipses_and_rotation_change_the_outline() -> Result<(), Box<dyn std::error::Error>>
    {
        let mut rounded = frame()?;
        draw_shapes(
            &mut rounded,
            &[TitleShape {
                corner_radius: 0.5,
                ..shape(TitleShapeKind::Rectangle)
            }],
            [0.0, 0.0],
        );
        assert!(at(&rounded, 30, 15).alpha <= 0.0, "the corner is cut");
        assert!((at(&rounded, 50, 15).alpha - 1.0).abs() < 1e-6);

        let mut ellipse = frame()?;
        draw_shapes(&mut ellipse, &[shape(TitleShapeKind::Ellipse)], [0.0, 0.0]);
        assert!(at(&ellipse, 31, 16).alpha <= 0.0);
        assert!((at(&ellipse, 50, 25).alpha - 1.0).abs() < 1e-6);
        assert!(
            at(&ellipse, 31, 25).alpha > 0.5,
            "the ellipse reaches its sides"
        );
        let area = ellipse.pixels.iter().map(|p| p.alpha).sum::<f32>();
        let expected = std::f32::consts::PI * 20.0 * 10.0;
        assert!((area - expected).abs() / expected < 0.02, "area {area}");

        // Turned a quarter, the 40 × 20 box stands 20 wide and 40 tall.
        let mut turned = frame()?;
        draw_shapes(
            &mut turned,
            &[TitleShape {
                rotation: 90.0,
                ..shape(TitleShapeKind::Rectangle)
            }],
            [0.0, 0.0],
        );
        assert!(at(&turned, 35, 25).alpha <= 0.0);
        assert!((at(&turned, 50, 8).alpha - 1.0).abs() < 1e-6);
        Ok(())
    }

    #[test]
    fn strokes_run_inside_the_edge_and_later_shapes_cover_earlier_ones()
    -> Result<(), Box<dyn std::error::Error>> {
        let mut frame = frame()?;
        let outline = TitleShape {
            fill: None,
            stroke: Some(TitleStroke {
                color: BLUE,
                width: 3.0,
            }),
            ..shape(TitleShapeKind::Rectangle)
        };
        draw_shapes(&mut frame, &[outline], [0.0, 0.0]);
        assert!(at(&frame, 50, 25).alpha <= 0.0, "no fill");
        assert!((at(&frame, 31, 25).blue - 1.0).abs() < 1e-6);
        assert!(at(&frame, 34, 25).alpha <= 0.0, "3 pixels wide");
        assert!(at(&frame, 29, 25).alpha <= 0.0, "inside the edge");

        let mut stacked = self::frame()?;
        let front = TitleShape {
            size: [0.1, 0.1],
            fill: Some(BLUE),
            ..shape(TitleShapeKind::Rectangle)
        };
        draw_shapes(
            &mut stacked,
            &[shape(TitleShapeKind::Rectangle), front],
            [0.0, 0.0],
        );
        assert!((at(&stacked, 50, 25).blue - 1.0).abs() < 1e-6);
        assert!((at(&stacked, 40, 25).red - 1.0).abs() < 1e-6);
        Ok(())
    }

    #[test]
    fn lines_use_their_stroke_and_shapes_move_and_fade() -> Result<(), Box<dyn std::error::Error>> {
        // A 40 px line, 4 px thick, across the middle.
        let mut lined = frame()?;
        let line = TitleShape {
            kind: TitleShapeKind::Line,
            fill: None,
            stroke: Some(TitleStroke {
                color: BLUE,
                width: 4.0,
            }),
            ..shape(TitleShapeKind::Line)
        };
        draw_shapes(&mut lined, &[line], [0.0, 0.0]);
        assert!((at(&lined, 50, 24).blue - 1.0).abs() < 1e-6);
        assert!(at(&lined, 50, 20).alpha <= 0.0, "as thick as the stroke");
        let covered = lined.pixels.iter().filter(|p| p.alpha > 0.0).count();
        assert_eq!(covered, 40 * 4);

        // Shifted 10 px right and 5 down, the box moves with it.
        let mut moved = frame()?;
        draw_shapes(&mut moved, &[shape(TitleShapeKind::Rectangle)], [10.0, 5.0]);
        assert!(at(&moved, 30, 25).alpha <= 0.0);
        assert!((at(&moved, 40, 20).alpha - 1.0).abs() < 1e-6);

        // At half opacity a stroked shape fades as one: where the stroke
        // covers the fill, only the stroke's colour shows.
        let mut faded = frame()?;
        let outlined = TitleShape {
            stroke: Some(TitleStroke {
                color: BLUE,
                width: 3.0,
            }),
            opacity: 0.5,
            ..shape(TitleShapeKind::Rectangle)
        };
        draw_shapes(&mut faded, &[outlined], [0.0, 0.0]);
        let edge = at(&faded, 31, 25);
        assert!(
            (edge.alpha - 0.5).abs() < 1e-6 && edge.red.abs() < 1e-6,
            "{edge:?}"
        );
        let middle = at(&faded, 50, 25);
        assert!((middle.alpha - 0.5).abs() < 1e-6 && (middle.red - 1.0).abs() < 1e-6);
        Ok(())
    }
}
