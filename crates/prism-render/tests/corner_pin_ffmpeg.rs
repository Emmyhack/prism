//! Prism's own corner pin against `FFmpeg`'s `perspective`, which the
//! filter graph's corner pin reproduces to the byte (#539, #546). Opt-in:
//! needs `PRISM_FFMPEG` built with `--enable-gpl`.

use std::io::Write;
use std::process::{Command, Stdio};

type TestResult = Result<(), Box<dyn std::error::Error>>;

/// A ramp with a fine checkerboard and varying alpha, so resampling shows.
fn picture(width: usize, height: usize) -> Vec<u8> {
    let mut rgba = Vec::with_capacity(width * height * 4);
    for y in 0..height {
        for x in 0..width {
            let check = if (x / 3 + y / 3) % 2 == 0 { 50 } else { 0 };
            rgba.extend([
                u8::try_from((x * 200 / width + check) % 256).unwrap_or(0),
                u8::try_from((y * 200 / height + check) % 256).unwrap_or(0),
                u8::try_from((x + y) % 256).unwrap_or(0),
                u8::try_from(255 - (x * 7 + y * 3) % 128).unwrap_or(0),
            ]);
        }
    }
    rgba
}

fn perspective(
    rgba: &[u8],
    (width, height): (usize, usize),
    corners: [f32; 8],
) -> Result<Vec<u8>, Box<dyn std::error::Error>> {
    let ffmpeg = std::env::var_os("PRISM_FFMPEG").ok_or("PRISM_FFMPEG is not set")?;
    let points: Vec<String> = corners
        .chunks(2)
        .enumerate()
        .map(|(corner, pair)| format!("x{corner}=W*{:.6}:y{corner}=H*{:.6}", pair[0], pair[1]))
        .collect();
    let filter = format!(
        "format=rgba,drawbox=x=0:y=0:w=iw:h=ih:color=black@0:t=1:replace=1,perspective={}:sense=destination:interpolation=linear,format=rgba",
        points.join(":")
    );
    let mut child = Command::new(ffmpeg)
        .args(["-v", "error", "-f", "rawvideo", "-pix_fmt", "rgba", "-s"])
        .arg(format!("{width}x{height}"))
        .args([
            "-i",
            "-",
            "-vf",
            &filter,
            "-frames:v",
            "1",
            "-f",
            "rawvideo",
            "-pix_fmt",
            "rgba",
            "-",
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()?;
    child.stdin.take().ok_or("no stdin")?.write_all(rgba)?;
    let output = child.wait_with_output()?;
    if output.stdout.len() != rgba.len() {
        return Err("FFmpeg returned no frame".into());
    }
    Ok(output.stdout)
}

#[test]
#[ignore = "requires PRISM_FFMPEG with --enable-gpl"]
fn prisms_corner_pin_matches_perspective_to_the_byte() -> TestResult {
    let pins: [[f32; 8]; 4] = [
        [0.1, 0.05, 0.95, 0.12, 0.02, 0.9, 0.85, 0.97],
        [0.0, 0.0, 1.0, 0.0, 0.0, 1.0, 0.5, 0.5],
        [-0.2, 0.1, 1.3, -0.1, 0.1, 1.2, 0.9, 0.8],
        [0.3, 0.3, 0.6, 0.25, 0.35, 0.7, 0.75, 0.65],
    ];
    for size in [(320, 180), (321, 179), (1280, 720)] {
        let rgba = picture(size.0, size.1);
        for corners in pins {
            let expected = perspective(&rgba, size, corners)?;
            let map = prism_render::CornerPinMap::new(corners, size.0, size.1);
            let found = map.apply(&rgba).ok_or("wrong size")?;
            let differing = expected.iter().zip(&found).filter(|(a, b)| a != b).count();
            assert_eq!(differing, 0, "{size:?} {corners:?}");
        }
    }
    Ok(())
}

#[test]
#[ignore = "timing"]
fn corner_pin_timing_at_1080p_in_prism() {
    let rgba = picture(1920, 1080);
    let corners = [0.1, 0.05, 0.95, 0.12, 0.02, 0.9, 0.85, 0.97];
    let started = std::time::Instant::now();
    let map = prism_render::CornerPinMap::new(corners, 1920, 1080);
    let mapped = started.elapsed();
    let started = std::time::Instant::now();
    for _ in 0..30 {
        assert!(map.apply(&rgba).is_some());
    }
    println!(
        "map once {:.1} ms, then {:.1} ms per frame",
        mapped.as_secs_f64() * 1000.0,
        started.elapsed().as_secs_f64() * 1000.0 / 30.0
    );
}

/// One PAM frame of `media` through `graph` (ending in `[out]`), with its
/// size.
fn decoded(graph: &str) -> Result<(Vec<u8>, u32, u32), Box<dyn std::error::Error>> {
    let ffmpeg = std::env::var_os("PRISM_FFMPEG").ok_or("PRISM_FFMPEG is not set")?;
    let output = Command::new(ffmpeg)
        .args([
            "-v",
            "error",
            "-f",
            "lavfi",
            "-i",
            "testsrc2=s=400x300:r=10:d=0.2,format=yuv420p",
        ])
        .args(["-filter_complex", graph, "-map", "[out]", "-frames:v", "1"])
        .args(["-f", "image2pipe", "-c:v", "pam", "-pix_fmt", "rgba", "-"])
        .output()?;
    if !output.status.success() {
        return Err(String::from_utf8_lossy(&output.stderr).into_owned().into());
    }
    let text = String::from_utf8_lossy(&output.stdout[..output.stdout.len().min(200)]).into_owned();
    let field = |name: &str| -> Result<u32, Box<dyn std::error::Error>> {
        let line = text
            .lines()
            .find(|line| line.starts_with(name))
            .ok_or("no PAM header")?;
        Ok(line[name.len()..].trim().parse()?)
    };
    let (width, height) = (field("WIDTH")?, field("HEIGHT")?);
    let start = text.find("ENDHDR\n").ok_or("no PAM header end")? + "ENDHDR\n".len();
    Ok((output.stdout[start..].to_vec(), width, height))
}

#[test]
#[ignore = "requires PRISM_FFMPEG"]
fn a_decoded_layer_pinned_and_padded_by_prism_matches_the_filter_graph() -> TestResult {
    use prism_project::{ClipTransform, VideoEffect, VideoEffectKind};
    let effects = vec![
        VideoEffect::new(VideoEffectKind::Gamma { gamma: 1.5 }),
        VideoEffect::new(VideoEffectKind::CornerPin {
            corners: [0.1, 0.05, 0.95, 0.12, 0.02, 0.9, 0.85, 0.97],
        }),
    ];
    let (corners, before) = prism_render::native_corner_pin(&effects).ok_or("drawn by Prism")?;
    let luts = std::collections::BTreeMap::new();
    let all = prism_render::ffmpeg_effect_filters(&effects, 1.0, &luts, "fx");
    let rest = prism_render::ffmpeg_effect_filters(&before, 1.0, &luts, "fx");
    let (width, height) = (320, 180);
    // A transformed clip: cropped, with its anchor off centre.
    let transform = ClipTransform {
        crop_left: 0.1,
        crop_top: 0.05,
        anchor_x: 0.3,
        anchor_y: 0.7,
        ..ClipTransform::default()
    };
    let expected = decoded(&prism_render::ffmpeg_clip_layer_filter(
        "0:v", "out", width, height, transform, &all,
    )?)?;
    let (fitted, w, h) = decoded(&prism_render::ffmpeg_clip_fitted_filter(
        "0:v", "out", width, height, transform, &rest,
    )?)?;
    let anchor = prism_render::LayerPad::Anchor {
        anchor_x: 0.3,
        anchor_y: 0.7,
    };
    let found = prism_render::LayerCornerPin::new(corners, anchor)
        .finish(&fitted, w, h)
        .ok_or("finished")?;
    assert_eq!((found.1, found.2), (expected.1, expected.2), "layer size");
    assert!(found.0 == expected.0, "the anchored layer differs");
    // A clip with no transform: fitted on an opaque black canvas.
    let canvas = |effects: &str, pad: &str| {
        format!(
            "[0:v]scale={width}:{height}:force_original_aspect_ratio=decrease{effects}{pad},setsar=1,format=rgba[out]"
        )
    };
    let expected = decoded(&canvas(
        &all,
        &format!(",pad={width}:{height}:(ow-iw)/2:(oh-ih)/2:color=black"),
    ))?;
    let (fitted, w, h) = decoded(&canvas(&rest, ",format=rgba"))?;
    let found = prism_render::LayerCornerPin::new(
        corners,
        prism_render::LayerPad::Canvas { width, height },
    )
    .finish(&fitted, w, h)
    .ok_or("finished")?;
    assert_eq!((found.1, found.2), (expected.1, expected.2), "canvas size");
    assert!(found.0 == expected.0, "the canvas layer differs");
    Ok(())
}
