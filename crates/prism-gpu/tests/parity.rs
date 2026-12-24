//! The GPU renderer against the CPU reference: the same plan must give the
//! same pixels, each channel within 2/255. Skipped, with a note, on a
//! machine with no GPU adapter.

use prism_gpu::{BlendMode, FramePlan, GpuError, GpuRenderer, Layer, Picture, render_cpu};
use prism_project::ClipTransform;

type TestResult = Result<(), Box<dyn std::error::Error>>;

/// The most a channel may differ.
const TOLERANCE: u8 = 2;

/// A deterministic picture with gradients, hard edges, noise and, when
/// `alpha` is set, varying transparency.
fn picture(width: u32, height: u32, seed: u32, alpha: bool) -> Picture {
    let mut state = seed.wrapping_mul(2_654_435_761).wrapping_add(1);
    let mut rgba = Vec::new();
    for y in 0..height {
        for x in 0..width {
            state ^= state << 13;
            state ^= state >> 17;
            state ^= state << 5;
            let noise = (state >> 24) as u8;
            let checker = if (x / 7 + y / 5) % 2 == 0 { 230 } else { 20 };
            let red = u8::try_from(x * 255 / width.max(1)).unwrap_or(u8::MAX);
            let green = u8::try_from(y * 255 / height.max(1)).unwrap_or(u8::MAX);
            let opacity = if alpha {
                u8::try_from((x + y) * 255 / (width + height)).unwrap_or(u8::MAX)
            } else {
                u8::MAX
            };
            rgba.extend_from_slice(&[red, green, checker ^ (noise / 8), opacity]);
        }
    }
    Picture {
        width,
        height,
        rgba: rgba.into(),
    }
}

fn layer(picture: Picture, transform: ClipTransform, blend: BlendMode) -> Layer {
    Layer {
        picture,
        transform,
        blend,
    }
}

/// The GPU renderer, or `None` (noted) on a machine without a GPU.
fn renderer() -> Result<Option<GpuRenderer>, GpuError> {
    match GpuRenderer::new() {
        Ok(renderer) => Ok(Some(renderer)),
        Err(error @ (GpuError::NoAdapter(_) | GpuError::NoDevice(_))) => {
            eprintln!("skipped: {error}");
            Ok(None)
        }
        Err(error) => Err(error),
    }
}

/// The largest channel difference and how many channels differ at all.
fn compare(gpu: &[u8], cpu: &[u8]) -> (u8, usize) {
    gpu.iter()
        .zip(cpu)
        .map(|(a, b)| a.abs_diff(*b))
        .fold((0, 0), |(most, count), difference| {
            (most.max(difference), count + usize::from(difference > 0))
        })
}

fn assert_matches(renderer: &GpuRenderer, name: &str, plan: &FramePlan) -> TestResult {
    let gpu = renderer.render(plan)?;
    let cpu = render_cpu(plan)?;
    assert_eq!(gpu.len(), cpu.len(), "{name}: size");
    let (most, count) = compare(&gpu, &cpu);
    eprintln!(
        "{name}: largest difference {most}/255, {count} of {} channels differ",
        cpu.len()
    );
    assert!(
        most <= TOLERANCE,
        "{name}: a channel differs by {most}/255 ({count} differ)"
    );
    Ok(())
}

#[test]
fn single_layers_match_the_cpu_through_every_transform() -> TestResult {
    let Some(renderer) = renderer()? else {
        return Ok(());
    };
    let cases = [
        ("identity", ClipTransform::default()),
        (
            "half size",
            ClipTransform {
                scale_x: 0.5,
                scale_y: 0.5,
                ..ClipTransform::default()
            },
        ),
        (
            "uneven enlargement",
            ClipTransform {
                scale_x: 1.37,
                scale_y: 0.73,
                ..ClipTransform::default()
            },
        ),
        (
            "strong reduction",
            ClipTransform {
                scale_x: 0.13,
                scale_y: 0.21,
                ..ClipTransform::default()
            },
        ),
        (
            "twenty degrees",
            ClipTransform {
                rotation_degrees: 20.0,
                ..ClipTransform::default()
            },
        ),
        (
            "minus forty-five, scaled, faded, moved",
            ClipTransform {
                rotation_degrees: -45.0,
                scale_x: 0.8,
                scale_y: 0.8,
                opacity: 0.6,
                position_x: 37.4,
                position_y: -12.9,
                ..ClipTransform::default()
            },
        ),
        (
            "quarter and half turns",
            ClipTransform {
                rotation_degrees: 90.0,
                ..ClipTransform::default()
            },
        ),
        (
            "half turn",
            ClipTransform {
                rotation_degrees: 180.0,
                ..ClipTransform::default()
            },
        ),
        (
            "mostly off the canvas",
            ClipTransform {
                position_x: -150.0,
                position_y: 70.0,
                opacity: 0.25,
                ..ClipTransform::default()
            },
        ),
    ];
    for (name, transform) in cases {
        for alpha in [false, true] {
            let plan = FramePlan {
                width: 192,
                height: 108,
                layers: vec![layer(picture(160, 90, 7, alpha), transform, BlendMode::Normal)],
            };
            assert_matches(&renderer, &format!("{name}, alpha {alpha}"), &plan)?;
        }
    }
    Ok(())
}

#[test]
fn stacked_layers_match_the_cpu_in_every_blend_mode() -> TestResult {
    let Some(renderer) = renderer()? else {
        return Ok(());
    };
    for blend in [
        BlendMode::Normal,
        BlendMode::Multiply,
        BlendMode::Screen,
        BlendMode::Additive,
        BlendMode::Overlay,
    ] {
        let plan = FramePlan {
            width: 200,
            height: 120,
            layers: vec![
                layer(picture(200, 120, 1, false), ClipTransform::default(), BlendMode::Normal),
                layer(
                    picture(120, 80, 2, true),
                    ClipTransform {
                        rotation_degrees: 12.5,
                        opacity: 0.8,
                        position_x: 20.0,
                        ..ClipTransform::default()
                    },
                    blend,
                ),
                layer(
                    picture(64, 64, 3, true),
                    ClipTransform {
                        scale_x: 1.5,
                        scale_y: 1.5,
                        position_y: -30.0,
                        ..ClipTransform::default()
                    },
                    blend,
                ),
            ],
        };
        assert_matches(&renderer, &format!("{blend:?}"), &plan)?;
    }
    Ok(())
}

#[test]
fn an_empty_canvas_or_a_malformed_picture_is_refused() {
    let plan = FramePlan {
        width: 0,
        height: 10,
        layers: Vec::new(),
    };
    assert!(matches!(render_cpu(&plan), Err(GpuError::InvalidPlan(_))));
    assert!(Picture::new(2, 2, vec![0; 15]).is_none());
}
