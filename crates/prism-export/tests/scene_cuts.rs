//! Scene-cut detection (#568) on a source with known shot changes. Opt-in:
//! needs `PRISM_FFMPEG`.
//!
//! The source is 5.5 s at 30 fps: a moving test picture; at 2 s the same
//! picture a little brighter (a gentle change); at 3 s brighter again (a
//! clearer one); at 4 s a different picture (a hard cut).

use prism_core::SequenceId;
use prism_export::{ExportCancellation, ExportError, SceneSensitivity, detect_scene_cuts};
use prism_timeline::RationalTime;
use std::path::{Path, PathBuf};
use std::process::Command;

type TestResult<T = ()> = Result<T, Box<dyn std::error::Error>>;

fn ffmpeg() -> TestResult<PathBuf> {
    Ok(PathBuf::from(
        std::env::var_os("PRISM_FFMPEG").ok_or("PRISM_FFMPEG is not set")?,
    ))
}

fn source(ffmpeg: &Path) -> TestResult<PathBuf> {
    let path = std::env::temp_dir().join(format!(
        "prism-scene-cuts-{}.mp4",
        SequenceId::new().as_uuid()
    ));
    let picture = "testsrc2=size=640x360:rate=30";
    let status = Command::new(ffmpeg)
        .args(["-v", "error", "-f", "lavfi", "-i"])
        .arg(format!("{picture}:duration=2"))
        .args(["-f", "lavfi", "-i"])
        .arg(format!("{picture}:duration=1,lutyuv=y=val+20"))
        .args(["-f", "lavfi", "-i"])
        .arg(format!("{picture}:duration=1,lutyuv=y=val+50"))
        .args(["-f", "lavfi", "-i"])
        .arg("mandelbrot=size=640x360:rate=30,trim=duration=1.5,setpts=PTS-STARTPTS")
        .args([
            "-filter_complex",
            "[0:v]format=yuv420p[a];[1:v]format=yuv420p[b];[2:v]format=yuv420p[c];\
             [3:v]format=yuv420p[d];[a][b][c][d]concat=n=4:v=1[v]",
            "-map",
            "[v]",
            "-c:v",
            "libx264",
            "-preset",
            "ultrafast",
        ])
        .arg(&path)
        .status()?;
    if !status.success() {
        return Err("the source was not made".into());
    }
    Ok(path)
}

fn seconds(cuts: &[RationalTime]) -> Vec<f64> {
    cuts.iter().map(|cut| cut.as_seconds_f64()).collect()
}

/// Whether `found` are `expected`, each within a millisecond.
fn at(found: &[RationalTime], expected: &[f64]) -> bool {
    found.len() == expected.len()
        && found
            .iter()
            .zip(expected)
            .all(|(found, expected)| (found.as_seconds_f64() - expected).abs() < 0.001)
}

#[test]
#[ignore = "requires PRISM_FFMPEG"]
fn each_sensitivity_finds_the_cuts_it_should() -> TestResult {
    let ffmpeg = ffmpeg()?;
    let media = source(&ffmpeg)?;
    let whole = (RationalTime::ZERO, RationalTime::new(11, 2)?);
    for (sensitivity, expected) in [
        (SceneSensitivity::Low, &[4.0][..]),
        (SceneSensitivity::Medium, &[3.0, 4.0][..]),
        (SceneSensitivity::High, &[2.0, 3.0, 4.0][..]),
    ] {
        let mut reported = Vec::new();
        let cuts = detect_scene_cuts(&ffmpeg, &media, whole, sensitivity, None, |done| {
            reported.push(done);
        })?;
        eprintln!("{}: {:?}", sensitivity.name(), seconds(&cuts));
        assert!(
            at(&cuts, expected),
            "{}: {:?}",
            sensitivity.name(),
            seconds(&cuts)
        );
        assert_eq!(reported.last(), Some(&1.0), "progress ends at 1");
        assert!(reported.windows(2).all(|pair| pair[0] <= pair[1]));
    }
    // Only the clip's own range is read, and cuts are in source time.
    let middle = (RationalTime::new(5, 2)?, RationalTime::from_integer(1));
    let cuts = detect_scene_cuts(
        &ffmpeg,
        &media,
        middle,
        SceneSensitivity::Medium,
        None,
        |_| {},
    )?;
    assert!(at(&cuts, &[3.0]), "{:?}", seconds(&cuts));
    std::fs::remove_file(&media)?;
    Ok(())
}

#[test]
#[ignore = "requires PRISM_FFMPEG"]
fn a_cancelled_detection_stops() -> TestResult {
    let ffmpeg = ffmpeg()?;
    let media = source(&ffmpeg)?;
    let cancellation = ExportCancellation::new();
    cancellation.cancel();
    let result = detect_scene_cuts(
        &ffmpeg,
        &media,
        (RationalTime::ZERO, RationalTime::new(11, 2)?),
        SceneSensitivity::Medium,
        Some(&cancellation),
        |_| {},
    );
    assert!(matches!(result, Err(ExportError::Cancelled)), "{result:?}");
    std::fs::remove_file(&media)?;
    Ok(())
}
