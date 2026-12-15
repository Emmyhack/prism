//! Rasterizes a title's shapes (rectangles and ellipses) with antialiased
//! edges, from signed distances to each outline. Shared by preview and
//! export through the title renderer, under the title's text.

#![allow(
    clippy::cast_possible_truncation,
    clippy::cast_precision_loss,
    clippy::cast_sign_loss
)]

use crate::CpuFrame;
use prism_project::{TitleShape, TitleShapeKind};

/// Draws `shapes` onto `frame` in order, the first at the back.
pub(crate) fn draw_shapes(frame: &mut CpuFrame, shapes: &[TitleShape]) {
    for shape in shapes {
        draw_shape(frame, shape);
    }
}

fn draw_shape(frame: &mut CpuFrame, shape: &TitleShape) {
    let (width, height) = (frame.width as f32, frame.height as f32);
    let centre = [shape.center[0] * width, shape.center[1] * height];
    let half = [shape.size[0] * width * 0.5, shape.size[1] * height * 0.5];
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
            };
            let inside = coverage(distance);
            if inside <= 0.0 {
                continue;
            }
            if let Some(fill) = shape.fill {
                crate::title::composite_at(frame, x, y, fill, inside);
            }
            if let Some(stroke) = shape.stroke {
                let ring = inside - coverage(distance + stroke.width);
                if ring > 0.0 {
                    crate::title::composite_at(frame, x, y, stroke.color, ring);
                }
            }
        }
    }
}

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
        }
    }

    #[test]
    fn a_rectangle_fills_its_box_and_nothing_else() -> Result<(), Box<dyn std::error::Error>> {
        // 40 × 20 pixels centred on (50, 25): x 30-70, y 15-35.
        let mut frame = frame()?;
        draw_shapes(&mut frame, &[shape(TitleShapeKind::Rectangle)]);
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
        );
        assert!(at(&rounded, 30, 15).alpha <= 0.0, "the corner is cut");
        assert!((at(&rounded, 50, 15).alpha - 1.0).abs() < 1e-6);

        let mut ellipse = frame()?;
        draw_shapes(&mut ellipse, &[shape(TitleShapeKind::Ellipse)]);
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
        draw_shapes(&mut frame, &[outline]);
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
        draw_shapes(&mut stacked, &[shape(TitleShapeKind::Rectangle), front]);
        assert!((at(&stacked, 50, 25).blue - 1.0).abs() < 1e-6);
        assert!((at(&stacked, 40, 25).red - 1.0).abs() < 1e-6);
        Ok(())
    }
}
