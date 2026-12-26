//! Which effects an adjustment layer's colour table can carry (#560): for
//! each, `FFmpeg` running the effect on an RGBA picture, as the export graph
//! runs an adjustment layer's effects over the stack, against the effect's
//! colour table looked up for each pixel of the same picture. Opt-in: needs
//! `PRISM_FFMPEG`.

use prism_project::{HueRange, SecondaryKey, VideoEffect, VideoEffectKind};
use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::process::Command;

type TestResult<T = ()> = Result<T, Box<dyn std::error::Error>>;

fn ffmpeg() -> TestResult<PathBuf> {
    Ok(PathBuf::from(
        std::env::var_os("PRISM_FFMPEG").ok_or("PRISM_FFMPEG is not set")?,
    ))
}

/// One RGBA frame of the lavfi `source`, made opaque as the composited stack
/// always is, through `filters`.
fn frame(ffmpeg: &Path, source: &str, filters: &str) -> TestResult<Vec<u8>> {
    let output = Command::new(ffmpeg)
        .args(["-v", "error", "-nostdin", "-f", "lavfi", "-i", source])
        .arg("-filter_complex")
        .arg(format!(
            "[0:v:0]format=rgb24,format=rgba{filters},format=rgba[out]"
        ))
        .args([
            "-map",
            "[out]",
            "-frames:v",
            "1",
            "-f",
            "rawvideo",
            "-pix_fmt",
            "rgba",
            "-",
        ])
        .output()?;
    if !output.status.success() {
        return Err(String::from_utf8_lossy(&output.stderr).into_owned().into());
    }
    Ok(output.stdout)
}

/// The largest channel difference between `filters` run by `FFmpeg` and
/// their table, over a test pattern, a field of gradients and colour bars;
/// any change to alpha, which a table cannot carry, counts in full.
fn table_error(ffmpeg: &Path, filters: &str) -> TestResult<u8> {
    let table = prism_export::adjustment_colour_table(ffmpeg, filters)?;
    let mut worst = 0;
    for source in [
        "testsrc2=s=320x180:r=25",
        "gradients=s=320x180:c0=red:c1=blue:c2=green:c3=yellow:n=4:speed=0:seed=7",
        "rgbtestsrc=s=320x180",
    ] {
        let original = frame(ffmpeg, source, "")?;
        let direct = frame(ffmpeg, source, filters)?;
        for (pixel, expected) in original.chunks_exact(4).zip(direct.chunks_exact(4)) {
            let looked_up = table.look_up([pixel[0], pixel[1], pixel[2]]);
            for channel in 0..3 {
                worst = worst.max(looked_up[channel].abs_diff(expected[channel]));
            }
            if pixel[3] != expected[3] {
                worst = u8::MAX;
            }
        }
    }
    Ok(worst)
}

/// A 5-point `.cube` LUT that bends each channel differently.
fn write_cube(path: &Path) -> TestResult {
    let mut text = String::from("LUT_3D_SIZE 5\n");
    for blue in 0..5 {
        for green in 0..5 {
            for red in 0..5 {
                let [r, g, b] = [red, green, blue].map(|value| f64::from(value) / 4.0);
                let _ = writeln!(
                    text,
                    "{:.6} {:.6} {:.6}",
                    r.powf(0.7),
                    0.2 + 0.7 * g,
                    1.0 - 0.5 * b
                );
            }
        }
    }
    std::fs::write(path, text)?;
    Ok(())
}

fn basic(exposure: f32, contrast: f32, saturation: f32) -> VideoEffectKind {
    VideoEffectKind::BasicColor {
        exposure,
        contrast,
        saturation,
        temperature: 0.0,
        tint: 0.0,
    }
}

/// The effects to check, by name.
fn candidates(lut: prism_core::LutId) -> Vec<(&'static str, VideoEffectKind)> {
    let mut ranges = [HueRange::NEUTRAL; 6];
    ranges[0] = HueRange {
        hue: 20.0,
        saturation: 0.4,
        luminance: -0.2,
    };
    ranges[4] = HueRange {
        hue: -15.0,
        saturation: -0.3,
        luminance: 0.1,
    };
    vec![
        ("exposure", basic(0.7, 0.0, 0.0)),
        ("contrast", basic(0.0, 0.4, 0.0)),
        ("saturation", basic(0.0, 0.0, -0.5)),
        ("exposure, contrast and saturation", basic(-0.4, -0.3, 0.6)),
        ("black and white", VideoEffectKind::BlackAndWhite),
        (
            "colour match",
            VideoEffectKind::ColourMatch {
                gain: [1.2, 0.9, 1.05],
                offset: [0.02, -0.03, 0.0],
            },
        ),
        (
            "HSL secondary",
            VideoEffectKind::HslSecondary {
                key: SecondaryKey {
                    hue: 210.0,
                    saturation: 0.6,
                    lightness: 0.5,
                    range: 0.3,
                    softness: 0.2,
                },
                hue: 30.0,
                saturation: -0.4,
                brightness: 0.1,
            },
        ),
        (
            "hue and saturation",
            VideoEffectKind::HueSaturation { ranges },
        ),
        (
            "LUT",
            VideoEffectKind::Lut {
                lut,
                intensity: 1.0,
            },
        ),
        (
            "LUT at 60%",
            VideoEffectKind::Lut {
                lut,
                intensity: 0.6,
            },
        ),
        ("invert", VideoEffectKind::Invert { amount: 0.7 }),
        ("posterize", VideoEffectKind::Posterize { levels: 5.0 }),
        (
            "tint",
            VideoEffectKind::Tint {
                black: [0.1, 0.0, 0.3],
                white: [1.0, 0.9, 0.6],
                amount: 0.8,
            },
        ),
        ("gamma", VideoEffectKind::Gamma { gamma: 1.4 }),
        ("vibrance", VideoEffectKind::Vibrance { amount: 0.8 }),
    ]
}

/// Every effect `prism_export::adjustment_grade` accepts beyond the clip
/// layers' colour-only effects gives exactly the picture `FFmpeg` gives
/// (`docs/QUESTIONS.md`, "Wider colour grades (#560)").
#[test]
#[ignore = "requires PRISM_FFMPEG"]
fn colour_tables_carry_effects_that_only_map_colours() -> TestResult {
    let ffmpeg = ffmpeg()?;
    let folder = std::env::temp_dir().join(format!(
        "prism-grades-{}",
        prism_core::SequenceId::new().as_uuid()
    ));
    std::fs::create_dir(&folder)?;
    let cube = folder.join("bend.cube");
    write_cube(&cube)?;
    let lut = prism_core::LutId::new();
    let luts = BTreeMap::from([(lut, cube.to_string_lossy().into_owned())]);
    for (name, kind) in candidates(lut) {
        let filters =
            prism_render::ffmpeg_effect_filters(&[VideoEffect::new(kind)], 1.0, &luts, "fx");
        assert!(
            prism_export::adjustment_grade(&[VideoEffect::new(kind)], &luts).is_some(),
            "{name} is a grade"
        );
        let worst = table_error(&ffmpeg, &filters)?;
        eprintln!("{name}: {worst}/255");
        assert_eq!(worst, 0, "{name} differs by {worst}/255 through its table");
    }
    std::fs::remove_dir_all(&folder)?;
    Ok(())
}

/// A masked grade is its masks' coverage apart from its colours (#562):
/// `FFmpeg` running the whole stack on an opaque picture gives the colour
/// table's colours and the mask picture's alpha at every pixel.
#[test]
#[ignore = "requires PRISM_FFMPEG"]
fn a_masked_grade_is_its_table_and_its_coverage() -> TestResult {
    let ffmpeg = ffmpeg()?;
    let ellipse = VideoEffect::new(VideoEffectKind::Mask {
        center_x: 0.4,
        center_y: 0.55,
        width: 0.6,
        height: 0.7,
        roundness: 0.8,
        feather: 0.25,
        invert: 0.0,
    });
    let path = VideoEffect::new(VideoEffectKind::PathMask {
        points: prism_project::DEFAULT_MASK_POINTS,
        count: 4,
        feather: 0.05,
        expansion: 0.02,
        invert: 0.0,
        shapes: prism_project::MaskShapes::one(4),
    });
    let effects = [
        ellipse,
        VideoEffect::new(basic(0.4, 0.2, -0.3)),
        path,
        VideoEffect::new(VideoEffectKind::Gamma { gamma: 1.3 }),
    ];
    let luts = BTreeMap::new();
    let grade = prism_export::adjustment_grade(&effects, &luts).ok_or("a masked grade")?;
    let mask_filters = grade.mask.clone().ok_or("the grade has masks")?;
    let whole = prism_render::ffmpeg_effect_filters(&effects, 1.0, &luts, "fx");
    let table = prism_export::adjustment_colour_table(&ffmpeg, &grade.filters)?;
    let coverage = prism_export::adjustment_mask(&ffmpeg, &(mask_filters, 320, 180))?;
    let (mut worst_colour, mut worst_alpha) = (0, 0);
    for source in ["testsrc2=s=320x180:r=25", "rgbtestsrc=s=320x180"] {
        let original = frame(&ffmpeg, source, "")?;
        let direct = frame(&ffmpeg, source, &whole)?;
        for ((pixel, expected), covered) in original
            .chunks_exact(4)
            .zip(direct.chunks_exact(4))
            .zip(coverage.rgba.chunks_exact(4))
        {
            let looked_up = table.look_up([pixel[0], pixel[1], pixel[2]]);
            for channel in 0..3 {
                worst_colour = worst_colour.max(looked_up[channel].abs_diff(expected[channel]));
            }
            worst_alpha = worst_alpha.max(covered[3].abs_diff(expected[3]));
        }
    }
    assert!(
        coverage.rgba.chunks_exact(4).any(|pixel| pixel[3] == 0)
            && coverage.rgba.chunks_exact(4).any(|pixel| pixel[3] == 255),
        "the coverage has clear and covered parts"
    );
    eprintln!("masked grade: colours {worst_colour}/255, alpha {worst_alpha}/255");
    assert_eq!((worst_colour, worst_alpha), (0, 0));
    Ok(())
}
