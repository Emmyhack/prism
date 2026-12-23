//! `composite_clip_layer` against `FFmpeg` running the same clip transform:
//! a picture the size of the canvas passes the transform's first half
//! unchanged, so `FFmpeg`'s output is its second half applied to that
//! picture (`docs/QUESTIONS.md`, "Keyframed visual motion during continuous
//! playback"). Opt-in: needs `PRISM_FFMPEG`.

use prism_project::ClipTransform;
use std::io::Write;
use std::process::{Command, Stdio};

type TestResult = Result<(), Box<dyn std::error::Error>>;

const SIZE: (usize, usize) = (320, 180);

/// A colour ramp with a fine checkerboard, so resampling shows.
fn picture() -> Vec<u8> {
    let mut rgba = Vec::with_capacity(SIZE.0 * SIZE.1 * 4);
    for y in 0..SIZE.1 {
        for x in 0..SIZE.0 {
            let check = if (x / 4 + y / 4) % 2 == 0 { 40 } else { 0 };
            rgba.extend([
                u8::try_from(x * 200 / SIZE.0 + check).unwrap_or(255),
                u8::try_from(y * 200 / SIZE.1 + check).unwrap_or(255),
                128,
                255,
            ]);
        }
    }
    rgba
}

fn ffmpeg_frame(
    input: &[u8],
    transform: ClipTransform,
) -> Result<Vec<u8>, Box<dyn std::error::Error>> {
    let ffmpeg = std::env::var_os("PRISM_FFMPEG").ok_or("PRISM_FFMPEG is not set")?;
    let (width, height) = (u32::try_from(SIZE.0)?, u32::try_from(SIZE.1)?);
    let graph = prism_render::ffmpeg_composited_clip_transform_filter(
        "0:v:0", "program", width, height, transform, "",
    )?;
    let mut child = Command::new(ffmpeg)
        .args(["-v", "error", "-f", "rawvideo", "-pix_fmt", "rgba", "-s"])
        .arg(format!("{width}x{height}"))
        .args(["-i", "-", "-filter_complex", &graph, "-map", "[program]"])
        .args(["-frames:v", "1", "-f", "rawvideo", "-pix_fmt", "rgba", "-"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()?;
    child.stdin.take().ok_or("no stdin")?.write_all(input)?;
    let output = child.wait_with_output()?;
    if output.stdout.len() != input.len() {
        return Err("FFmpeg returned no frame".into());
    }
    Ok(output.stdout)
}

#[test]
#[ignore = "requires PRISM_FFMPEG"]
fn the_cpu_second_half_matches_ffmpeg() -> TestResult {
    let input = picture();
    let cases = [
        ClipTransform {
            position_x: 37.4,
            position_y: -12.6,
            ..ClipTransform::default()
        },
        ClipTransform {
            opacity: 0.37,
            ..ClipTransform::default()
        },
        ClipTransform {
            scale_x: 0.61,
            scale_y: 0.61,
            ..ClipTransform::default()
        },
        ClipTransform {
            scale_x: 1.37,
            scale_y: 1.2,
            ..ClipTransform::default()
        },
        ClipTransform {
            rotation_degrees: 17.0,
            ..ClipTransform::default()
        },
        ClipTransform {
            rotation_degrees: -63.5,
            scale_x: 0.8,
            scale_y: 0.8,
            opacity: 0.7,
            position_x: 20.0,
            ..ClipTransform::default()
        },
    ];
    for transform in cases {
        let expected = ffmpeg_frame(&input, transform)?;
        let got = prism_render::composite_clip_layer(&input, SIZE, transform, SIZE);
        let total: u64 = got
            .iter()
            .zip(&expected)
            .map(|(a, b)| u64::from(a.abs_diff(*b)))
            .sum();
        let far = got
            .chunks(4)
            .zip(expected.chunks(4))
            .filter(|(a, b)| (0..3).map(|c| u32::from(a[c].abs_diff(b[c]))).sum::<u32>() > 60)
            .count();
        let mean = f64::from(u32::try_from(total)?) / f64::from(u32::try_from(got.len())?);
        // Measured at most 0.011 (of 255) with FFmpeg 9.1.
        assert!(
            mean < 0.1 && far < 10,
            "{transform:?}: mean difference {mean:.3}, {far} pixels far off"
        );
    }
    Ok(())
}
