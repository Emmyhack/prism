//! Colour effects through a colour table against `FFmpeg` running them in
//! Prism's own layer graph on a YUV source: the GPU's input picture is the
//! layer without the effects, and the table is the effects run over every
//! colour (`docs/QUESTIONS.md`, "GPU rendering (#509)"). Opt-in: needs
//! `PRISM_FFMPEG`.

use prism_gpu::{
    Colour, ColourTable, FramePlan, GpuError, GpuRenderer, Layer, Picture, render_cpu,
};
use prism_project::{ClipTransform, ColorWheel, VideoEffect, VideoEffectKind};
use std::collections::BTreeMap;
use std::process::Command;

type TestResult = Result<(), Box<dyn std::error::Error>>;

/// The source: `FFmpeg`'s moving test pattern, as 4:2:0 YUV like camera
/// footage.
const SOURCE: &str = "testsrc2=s=320x180:r=25,format=yuv420p";
const CANVAS: (u32, u32) = (384, 216);

fn ffmpeg() -> Result<String, Box<dyn std::error::Error>> {
    Ok(std::env::var("PRISM_FFMPEG").map_err(|_| "PRISM_FFMPEG is not set")?)
}

/// One frame of `filter` over the lavfi `source`, as raw `pixel_format`.
fn render(
    source: &str,
    filter: &str,
    pixel_format: &str,
) -> Result<Vec<u8>, Box<dyn std::error::Error>> {
    let output = Command::new(ffmpeg()?)
        .args([
            "-v",
            "error",
            "-f",
            "lavfi",
            "-i",
            source,
            "-filter_complex",
            filter,
        ])
        .args([
            "-map",
            "[out]",
            "-frames:v",
            "1",
            "-f",
            "rawvideo",
            "-pix_fmt",
            pixel_format,
            "-",
        ])
        .output()?;
    if !output.status.success() {
        return Err(String::from_utf8_lossy(&output.stderr).into_owned().into());
    }
    Ok(output.stdout)
}

/// The layer picture Prism decodes, with `effects` compiled in.
fn layer(effects: &[VideoEffect]) -> Result<Vec<u8>, Box<dyn std::error::Error>> {
    let chain = prism_render::ffmpeg_effect_filters(effects, 1.0, &BTreeMap::new(), "fx");
    let graph = prism_render::ffmpeg_clip_layer_filter(
        "0:v:0",
        "out",
        CANVAS.0,
        CANVAS.1,
        ClipTransform::default(),
        &chain,
    )?;
    render(SOURCE, &graph, "rgba")
}

/// `effects` run over every colour.
fn table(effects: &[VideoEffect]) -> Result<ColourTable, Box<dyn std::error::Error>> {
    let chain = prism_render::ffmpeg_effect_filters(effects, 1.0, &BTreeMap::new(), "fx");
    let rgb = render(
        ColourTable::FFMPEG_SOURCE,
        &format!("[0:v:0]format=rgb24{chain}[out]"),
        "rgb24",
    )?;
    Ok(ColourTable::from_rgb24(rgb).ok_or("the table is the wrong size")?)
}

fn cases() -> Vec<(&'static str, Vec<VideoEffect>)> {
    let curves = VideoEffect::new(VideoEffectKind::Curves {
        curves: [
            [0.0, 0.2, 0.5, 0.8, 1.0],
            [0.05, 0.3, 0.55, 0.75, 0.95],
            [0.0, 0.25, 0.5, 0.75, 1.0],
            [0.0, 0.18, 0.42, 0.7, 1.0],
        ],
    });
    let tone = VideoEffect::new(VideoEffectKind::Tone {
        highlights: -0.4,
        shadows: 0.5,
        whites: 0.3,
        blacks: -0.2,
    });
    let wheels = VideoEffect::new(VideoEffectKind::ColorWheels {
        wheels: [
            ColorWheel {
                hue: 220.0,
                amount: 0.4,
                lightness: 0.0,
            },
            ColorWheel {
                hue: 30.0,
                amount: 0.2,
                lightness: 0.1,
            },
            ColorWheel {
                hue: 60.0,
                amount: 0.3,
                lightness: -0.1,
            },
        ],
    });
    let warm = VideoEffect::new(VideoEffectKind::BasicColor {
        exposure: 0.0,
        contrast: 0.0,
        saturation: 0.0,
        temperature: 0.6,
        tint: 0.4,
    });
    let cool = VideoEffect::new(VideoEffectKind::BasicColor {
        exposure: 0.0,
        contrast: 0.0,
        saturation: 0.0,
        temperature: -0.5,
        tint: -0.3,
    });
    vec![
        ("Curves", vec![curves]),
        ("Tone", vec![tone]),
        ("Color Wheels", vec![wheels]),
        ("Basic Color, warm", vec![warm]),
        ("Basic Color, cool", vec![cool]),
        ("all four", vec![tone, wheels, curves, warm]),
    ]
}

#[test]
#[ignore = "requires PRISM_FFMPEG"]
fn colour_effects_through_a_table_match_ffmpeg() -> TestResult {
    let renderer = match GpuRenderer::new() {
        Ok(renderer) => Some(renderer),
        Err(error @ (GpuError::NoAdapter(_) | GpuError::NoDevice(_))) => {
            eprintln!("GPU skipped: {error}");
            None
        }
        Err(error) => return Err(error.into()),
    };
    let untouched = layer(&[])?;
    let picture =
        Picture::new(CANVAS.0, CANVAS.1, untouched).ok_or("the picture is the wrong size")?;
    for (name, effects) in cases() {
        assert_eq!(prism_render::colour_table_start(&effects), 0, "{name}");
        let expected = layer(&effects)?;
        let mut graded = Layer::new(
            picture.clone(),
            ClipTransform::default(),
            prism_gpu::BlendMode::Normal,
        );
        graded.colour = Some(Colour::whole(table(&effects)?, CANVAS.0, CANVAS.1));
        let plan = FramePlan {
            adjustments: Vec::new(),
            width: CANVAS.0,
            height: CANVAS.1,
            layers: vec![graded],
        };
        let mut reference = vec![0; expected.len()];
        for pixel in reference.chunks_exact_mut(4) {
            pixel[3] = u8::MAX;
        }
        prism_compositor::composite_rgba8(&mut reference, &expected, prism_gpu::BlendMode::Normal)?;
        let mut outputs = vec![("CPU", render_cpu(&plan)?)];
        if let Some(renderer) = &renderer {
            outputs.push(("GPU", renderer.render(&plan)?));
        }
        for (path, output) in outputs {
            let most = output
                .iter()
                .zip(&reference)
                .map(|(a, b)| a.abs_diff(*b))
                .max()
                .unwrap_or(0);
            eprintln!("{name} on the {path}: largest difference from FFmpeg {most}/255");
            assert!(most <= 2, "{name} on the {path}: {most}/255 from FFmpeg");
        }
    }
    Ok(())
}
