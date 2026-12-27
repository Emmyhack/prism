//! The GPU renderer against the CPU reference: the same plan must give the
//! same pixels, each channel within 2/255. Skipped, with a note, on a
//! machine with no GPU adapter.

use prism_gpu::wgpu;
use prism_gpu::{
    Adjustment, Area, Backend, BlendMode, Colour, ColourTable, FramePlan, FrameRenderer, GpuError,
    GpuRenderer, Layer, Picture, Transition, TransitionDirection, TransitionKind,
    TransitionSettings, render_cpu,
};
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
    Layer::new(picture, transform, blend)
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
    if most > 0 {
        eprintln!(
            "{name}: largest difference {most}/255, {count} of {} channels differ",
            cpu.len()
        );
    }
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
                adjustments: Vec::new(),
                width: 192,
                height: 108,
                layers: vec![layer(
                    picture(160, 90, 7, alpha),
                    transform,
                    BlendMode::Normal,
                )],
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
            adjustments: Vec::new(),
            width: 200,
            height: 120,
            layers: vec![
                layer(
                    picture(200, 120, 1, false),
                    ClipTransform::default(),
                    BlendMode::Normal,
                ),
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
fn every_transition_matches_the_cpu() -> TestResult {
    let Some(renderer) = renderer()? else {
        return Ok(());
    };
    let directions = [
        TransitionDirection::Left,
        TransitionDirection::Right,
        TransitionDirection::Up,
        TransitionDirection::Down,
    ];
    for kind in TransitionKind::VIDEO {
        for (index, direction) in directions.into_iter().enumerate() {
            for softness in [0, 35] {
                for progress in [0.0, 0.31, 0.5, 0.87, 1.0] {
                    let mut outgoing = layer(
                        picture(160, 90, 5, index % 2 == 0),
                        ClipTransform {
                            scale_x: 1.1,
                            scale_y: 1.1,
                            ..ClipTransform::default()
                        },
                        BlendMode::Normal,
                    );
                    outgoing.transition = Some(Box::new(Transition {
                        incoming: picture(140, 100, 6, true),
                        colour: None,
                        transform: ClipTransform {
                            rotation_degrees: 8.0,
                            opacity: 0.9,
                            position_x: -11.0,
                            ..ClipTransform::default()
                        },
                        progress,
                        kind,
                        settings: TransitionSettings {
                            direction,
                            softness,
                            colour: [200, 40, 90],
                        }
                        .for_kind(kind),
                    }));
                    let plan = FramePlan {
                        adjustments: Vec::new(),
                        width: 176,
                        height: 99,
                        layers: vec![
                            layer(
                                picture(176, 99, 9, false),
                                ClipTransform::default(),
                                BlendMode::Normal,
                            ),
                            outgoing,
                        ],
                    };
                    assert_matches(
                        &renderer,
                        &format!("{kind:?} {direction:?} soft {softness} at {progress}"),
                        &plan,
                    )?;
                }
            }
        }
    }
    Ok(())
}

#[test]
fn adjustments_grade_the_stack_beneath_on_the_gpu_as_on_the_cpu() -> TestResult {
    let Some(renderer) = renderer()? else {
        return Ok(());
    };
    let table = scrambled_table()?;
    let bottom = layer(
        picture(150, 100, 21, false),
        ClipTransform::default(),
        BlendMode::Normal,
    );
    let top = layer(
        picture(60, 40, 22, true),
        ClipTransform {
            position_x: 30.0,
            opacity: 0.7,
            ..ClipTransform::default()
        },
        BlendMode::Multiply,
    );
    let adjustment = |beneath, opacity| Adjustment {
        beneath,
        table: table.clone(),
        opacity,
        mask: None,
    };
    let plan = FramePlan {
        width: 160,
        height: 120,
        layers: vec![bottom, top],
        adjustments: vec![
            adjustment(0, 1.0),
            adjustment(1, 0.45),
            adjustment(1, 1.0),
            adjustment(2, 0.8),
        ],
    };
    assert_matches(&renderer, "adjustments", &plan)?;
    // Masked: the graded copy takes the mask's alpha, at full and partial
    // opacity (#562).
    let mut masked = plan.clone();
    masked.adjustments[1].mask = Some(picture(160, 120, 23, true));
    masked.adjustments[2].mask = Some(picture(160, 120, 24, true));
    assert_matches(&renderer, "masked adjustments", &masked)?;
    assert_ne!(render_cpu(&masked)?, render_cpu(&plan)?);
    // A clear mask changes nothing.
    let mut clear_mask = plan.clone();
    clear_mask.adjustments = vec![Adjustment {
        mask: Some(Picture::new(160, 120, vec![0; 160 * 120 * 4]).ok_or("mask")?),
        ..adjustment(1, 1.0)
    }];
    let mut none = plan.clone();
    none.adjustments.clear();
    assert_eq!(renderer.render(&clear_mask)?, render_cpu(&none)?);
    // One of another size is refused.
    let mut wrong = plan.clone();
    wrong.adjustments[0].mask = Some(picture(80, 60, 25, true));
    assert!(matches!(
        renderer.render(&wrong),
        Err(GpuError::InvalidPlan(_))
    ));
    // Each adjustment changes the frame, and only what is beneath it: one
    // over the top layer differs from one between the layers.
    let mut bare = plan.clone();
    bare.adjustments.clear();
    let mut between = bare.clone();
    between.adjustments.push(adjustment(1, 1.0));
    let mut over = bare.clone();
    over.adjustments.push(adjustment(2, 1.0));
    let (bare, between, over) = (
        render_cpu(&bare)?,
        render_cpu(&between)?,
        render_cpu(&over)?,
    );
    assert_ne!(bare, between);
    assert_ne!(between, over);
    // A transparent adjustment changes nothing.
    let mut clear = plan.clone();
    for adjustment in &mut clear.adjustments {
        adjustment.opacity = 0.0;
    }
    assert_eq!(renderer.render(&clear)?, bare);
    // One above the stack is refused.
    let mut above = plan;
    above.adjustments = vec![adjustment(3, 1.0)];
    assert!(matches!(
        renderer.render(&above),
        Err(GpuError::InvalidPlan(_))
    ));
    Ok(())
}

/// A table that inverts red, swaps green and blue, and halves blue.
fn scrambled_table() -> Result<ColourTable, Box<dyn std::error::Error>> {
    let mut rgb = Vec::with_capacity(ColourTable::BYTES);
    for blue in 0..=u8::MAX {
        for green in 0..=u8::MAX {
            for red in 0..=u8::MAX {
                rgb.extend_from_slice(&[u8::MAX - red, blue, green / 2]);
            }
        }
    }
    Ok(ColourTable::from_rgb24(rgb).ok_or("table size")?)
}

#[test]
fn colour_tables_apply_within_their_area_on_the_gpu_as_on_the_cpu() -> TestResult {
    let Some(renderer) = renderer()? else {
        return Ok(());
    };
    let table = scrambled_table()?;
    let mut graded = layer(
        picture(150, 100, 11, true),
        ClipTransform {
            scale_x: 0.9,
            scale_y: 0.9,
            rotation_degrees: 5.0,
            ..ClipTransform::default()
        },
        BlendMode::Normal,
    );
    graded.colour = Some(Colour {
        table: table.clone(),
        area: Area {
            x: 10,
            y: 5,
            width: 120,
            height: 300,
        },
    });
    let mut whole = layer(
        picture(80, 60, 12, false),
        ClipTransform::default(),
        BlendMode::Screen,
    );
    whole.colour = Some(Colour::whole(table, 80, 60));
    let plan = FramePlan {
        adjustments: Vec::new(),
        width: 160,
        height: 120,
        layers: vec![graded, whole],
    };
    assert_matches(&renderer, "colour tables", &plan)?;
    // The table really changed the picture.
    let mut ungraded = plan.clone();
    for layer in &mut ungraded.layers {
        layer.colour = None;
    }
    assert_ne!(render_cpu(&plan)?, render_cpu(&ungraded)?);
    // And the identity table changes nothing.
    let mut identity = plan.clone();
    for layer in &mut identity.layers {
        if let Some(colour) = &mut layer.colour {
            colour.table = ColourTable::identity();
        }
    }
    assert_eq!(renderer.render(&identity)?, render_cpu(&ungraded)?);
    Ok(())
}

#[test]
fn a_lost_device_hands_frames_to_the_cpu() -> TestResult {
    let Some(gpu) = renderer()? else {
        return Ok(());
    };
    let device = gpu.device().clone();
    let mut renderer = FrameRenderer::on(gpu);
    let plan = FramePlan {
        adjustments: Vec::new(),
        width: 64,
        height: 36,
        layers: vec![layer(
            picture(64, 36, 4, true),
            ClipTransform::default(),
            BlendMode::Normal,
        )],
    };
    let (frame, backend) = renderer.render(&plan)?;
    assert_eq!(backend, Backend::Gpu);
    assert!(renderer.fallback().is_none());
    device.destroy();
    let (after, backend) = renderer.render(&plan)?;
    assert_eq!(backend, Backend::Cpu);
    assert!(renderer.fallback().is_some());
    assert_eq!(after, render_cpu(&plan)?);
    assert!(compare(&frame, &after).0 <= TOLERANCE);
    // It stays on the CPU.
    assert_eq!(renderer.render(&plan)?.1, Backend::Cpu);
    // A CPU-only renderer never touches the GPU.
    assert_eq!(FrameRenderer::cpu().render(&plan)?.1, Backend::Cpu);
    Ok(())
}

/// Reads `texture` (64 pixels wide, so rows need no padding) back.
fn texture_bytes(
    renderer: &GpuRenderer,
    texture: &wgpu::Texture,
) -> Result<Vec<u8>, Box<dyn std::error::Error>> {
    let device = renderer.device();
    let size = u64::from(texture.width() * texture.height() * 4);
    let buffer = device.create_buffer(&wgpu::BufferDescriptor {
        label: None,
        size,
        usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
    encoder.copy_texture_to_buffer(
        texture.as_image_copy(),
        wgpu::TexelCopyBufferInfo {
            buffer: &buffer,
            layout: wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(texture.width() * 4),
                rows_per_image: None,
            },
        },
        texture.size(),
    );
    renderer.queue().submit([encoder.finish()]);
    buffer.slice(..).map_async(wgpu::MapMode::Read, |_| {});
    device.poll(wgpu::PollType::wait_indefinitely())?;
    let bytes = buffer.slice(..).get_mapped_range().to_vec();
    Ok(bytes)
}

#[test]
fn a_frame_drawn_into_a_texture_holds_the_same_bytes() -> TestResult {
    let Some(renderer) = renderer()? else {
        return Ok(());
    };
    let plan = FramePlan {
        adjustments: Vec::new(),
        width: 64,
        height: 40,
        layers: vec![
            layer(
                picture(64, 40, 3, false),
                ClipTransform::default(),
                BlendMode::Normal,
            ),
            layer(
                picture(50, 30, 4, true),
                ClipTransform {
                    rotation_degrees: 15.0,
                    ..ClipTransform::default()
                },
                BlendMode::Screen,
            ),
        ],
    };
    let texture = renderer.device().create_texture(&wgpu::TextureDescriptor {
        label: None,
        size: wgpu::Extent3d {
            width: 64,
            height: 40,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8Unorm,
        usage: wgpu::TextureUsages::STORAGE_BINDING
            | wgpu::TextureUsages::TEXTURE_BINDING
            | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let expected = renderer.render(&plan)?;
    assert_eq!(renderer.render_to_texture(&plan, &texture, false)?, None);
    assert_eq!(texture_bytes(&renderer, &texture)?, expected);
    assert_eq!(
        renderer.render_to_texture(&plan, &texture, true)?,
        Some(expected)
    );
    // A texture of another size is refused.
    let mut small = plan.clone();
    small.width = 32;
    assert!(matches!(
        renderer.render_to_texture(&small, &texture, false),
        Err(GpuError::InvalidPlan(_))
    ));
    Ok(())
}

#[test]
fn an_empty_canvas_or_a_malformed_picture_is_refused() {
    let plan = FramePlan {
        adjustments: Vec::new(),
        width: 0,
        height: 10,
        layers: Vec::new(),
    };
    assert!(matches!(render_cpu(&plan), Err(GpuError::InvalidPlan(_))));
    assert!(Picture::new(2, 2, vec![0; 15]).is_none());
}

/// Times a four-layer 4K frame on the GPU and the CPU.
#[test]
#[ignore = "timing; run in release with --nocapture"]
fn a_4k_frame_on_the_gpu_and_the_cpu() -> TestResult {
    let Some(renderer) = renderer()? else {
        return Ok(());
    };
    let plan = FramePlan {
        adjustments: Vec::new(),
        width: 3840,
        height: 2160,
        layers: vec![
            layer(
                picture(3840, 2160, 1, false),
                ClipTransform::default(),
                BlendMode::Normal,
            ),
            layer(
                picture(3840, 2160, 2, true),
                ClipTransform {
                    scale_x: 0.5,
                    scale_y: 0.5,
                    rotation_degrees: 10.0,
                    ..ClipTransform::default()
                },
                BlendMode::Screen,
            ),
            layer(
                picture(1920, 1080, 3, false),
                ClipTransform {
                    scale_x: 1.2,
                    scale_y: 1.2,
                    opacity: 0.7,
                    ..ClipTransform::default()
                },
                BlendMode::Normal,
            ),
            layer(
                picture(1280, 720, 4, true),
                ClipTransform {
                    rotation_degrees: -30.0,
                    position_x: 600.0,
                    ..ClipTransform::default()
                },
                BlendMode::Multiply,
            ),
        ],
    };
    let _ = renderer.render(&plan)?;
    let runs = 5;
    let started = std::time::Instant::now();
    for _ in 0..runs {
        let _ = renderer.render(&plan)?;
    }
    let gpu = started.elapsed().as_secs_f64() * 1000.0 / f64::from(runs);
    let started = std::time::Instant::now();
    let cpu_frame = render_cpu(&plan)?;
    let cpu = started.elapsed().as_secs_f64() * 1000.0;
    let (most, _) = compare(&renderer.render(&plan)?, &cpu_frame);
    eprintln!(
        "4K, four layers: GPU {gpu:.1} ms a frame (with upload and readback), CPU {cpu:.1} ms; largest difference {most}/255"
    );
    Ok(())
}
