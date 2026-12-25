//! The LGPL stand-ins against the GPL-only filters they replace
//! (`docs/QUESTIONS.md`, "LGPL filters (#539)"): the output must match to
//! the bit. Opt-in: needs `PRISM_FFMPEG` built with `--enable-gpl`, so
//! that `eq` and `perspective` are there to compare with.

use std::process::Command;

type TestResult = Result<(), Box<dyn std::error::Error>>;

/// Three frames of a moving test picture at `size`, from `input_format`,
/// through `filter`, as RGBA.
fn frames(
    size: &str,
    input_format: &str,
    filter: &str,
) -> Result<Vec<u8>, Box<dyn std::error::Error>> {
    frames_of(size, input_format, filter, 3)
}

fn frames_of(
    size: &str,
    input_format: &str,
    filter: &str,
    count: u32,
) -> Result<Vec<u8>, Box<dyn std::error::Error>> {
    let ffmpeg = std::env::var_os("PRISM_FFMPEG").ok_or("PRISM_FFMPEG is not set")?;
    let source = format!(
        "testsrc2=s={size}:r=10:d={:.1},format={input_format},\
         drawbox=x=0:y=0:w=iw:h=ih:color=black@0:t=1:replace=1",
        f64::from(count) / 10.0
    );
    let output = Command::new(ffmpeg)
        .args(["-v", "error", "-f", "lavfi", "-i", &source, "-vf"])
        .arg(format!("null{filter},format=rgba"))
        .args(["-f", "rawvideo", "-"])
        .output()?;
    if !output.status.success() || output.stdout.is_empty() {
        return Err(format!("FFmpeg failed: {}", String::from_utf8_lossy(&output.stderr)).into());
    }
    Ok(output.stdout)
}

/// The `perspective` filter Prism used to write for a corner pin.
fn perspective(corners: [f32; 8]) -> String {
    let points: Vec<String> = corners
        .chunks(2)
        .enumerate()
        .map(|(corner, pair)| format!("x{corner}=W*{:.6}:y{corner}=H*{:.6}", pair[0], pair[1]))
        .collect();
    format!(
        ",perspective={}:sense=destination:interpolation=linear",
        points.join(":")
    )
}

fn assert_same(size: &str, input_format: &str, gpl: &str, lgpl: &str) -> TestResult {
    let (expected, found) = (
        frames(size, input_format, gpl)?,
        frames(size, input_format, lgpl)?,
    );
    let differing = expected.iter().zip(&found).filter(|(a, b)| a != b).count();
    assert_eq!(expected.len(), found.len(), "{lgpl}");
    assert_eq!(differing, 0, "{size} {input_format}: {gpl}");
    assert_ne!(
        expected,
        frames(size, input_format, "")?,
        "{gpl} changes the picture"
    );
    Ok(())
}

#[test]
#[ignore = "requires PRISM_FFMPEG with --enable-gpl"]
fn lutyuv_matches_eq_to_the_bit() -> TestResult {
    for input in ["yuv420p", "yuv444p", "rgba", "gbrp"] {
        for (contrast, saturation) in [
            (1.25, 1.0),
            (0.5, 0.0),
            (1.0, 1.6),
            (1.999, 0.001),
            (0.0, 2.0),
            (1.3333, 0.7777),
        ] {
            assert_same(
                "320x180",
                input,
                &format!(",eq=contrast={contrast:.6}:saturation={saturation:.6}"),
                &prism_render::lgpl_filters_for_tests::eq_lut(contrast, 0.0, saturation),
            )?;
        }
        for brightness in [0.25, -0.25, 0.1234, -0.0001] {
            assert_same(
                "320x180",
                input,
                &format!(",eq=brightness={brightness:.6}"),
                &prism_render::lgpl_filters_for_tests::eq_lut(1.0, brightness, 1.0),
            )?;
        }
        for gamma in [0.5, 2.2, 1.37, 0.1, 9.9] {
            assert_same(
                "320x180",
                input,
                &format!(",eq=gamma={gamma:.6}"),
                &prism_render::lgpl_filters_for_tests::gamma_lut(gamma),
            )?;
        }
    }
    Ok(())
}

#[test]
#[ignore = "requires PRISM_FFMPEG with --enable-gpl"]
fn geq_matches_perspective_to_the_bit() -> TestResult {
    let pins: [[f32; 8]; 4] = [
        [0.1, 0.05, 0.95, 0.12, 0.02, 0.9, 0.85, 0.97],
        [0.0, 0.0, 1.0, 0.0, 0.0, 1.0, 0.5, 0.5],
        [-0.2, 0.1, 1.3, -0.1, 0.1, 1.2, 0.9, 0.8],
        [0.3, 0.3, 0.6, 0.25, 0.35, 0.7, 0.75, 0.65],
    ];
    for size in ["320x180", "321x179", "1280x720"] {
        for corners in pins {
            let perspective = perspective(corners);
            assert_same(
                size,
                "rgba",
                &perspective,
                &prism_render::lgpl_filters_for_tests::corner_pin_geq(corners, "pin"),
            )?;
        }
    }
    Ok(())
}

#[test]
#[ignore = "timing; requires PRISM_FFMPEG with --enable-gpl"]
fn corner_pin_timing_at_1080p() -> TestResult {
    let corners = [0.1, 0.05, 0.95, 0.12, 0.02, 0.9, 0.85, 0.97];
    let perspective = perspective(corners);
    for (name, filter) in [
        ("perspective", perspective),
        (
            "geq",
            prism_render::lgpl_filters_for_tests::corner_pin_geq(corners, "pin"),
        ),
    ] {
        let started = std::time::Instant::now();
        frames("1920x1080", "rgba", &filter)?;
        println!(
            "{name}: {:.3} s per frame",
            started.elapsed().as_secs_f64() / 3.0
        );
    }
    Ok(())
}
