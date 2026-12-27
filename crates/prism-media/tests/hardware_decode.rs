//! Hardware decoding (`docs/QUESTIONS.md`, "Hardware decoding"). Opt-in:
//! needs `PRISM_FFMPEG`.
//!
//! The choice is process-wide, so everything runs in one test, in order:
//! frames decoded in hardware match the software ones, and a file whose
//! hardware decode fails is decoded again in software and stays there.

use prism_media::{
    FfmpegReferenceDecoder, HardwareDecode, configure_hardware_decode, hardware_decode_arguments,
    hardware_decode_method, platform_methods,
};
use prism_timeline::RationalTime;
use std::path::{Path, PathBuf};
use std::process::Command;

type TestResult<T = ()> = Result<T, Box<dyn std::error::Error>>;

const WIDTH: u32 = 320;
const HEIGHT: u32 = 180;

fn ffmpeg() -> TestResult<PathBuf> {
    Ok(PathBuf::from(
        std::env::var_os("PRISM_FFMPEG").ok_or("PRISM_FFMPEG is not set")?,
    ))
}

/// Two seconds of a moving test pattern in H.264.
fn source(ffmpeg: &Path, folder: &Path) -> TestResult<PathBuf> {
    let path = folder.join("pattern.mp4");
    let status = Command::new(ffmpeg)
        .args(["-v", "error", "-y", "-f", "lavfi", "-i"])
        .arg(format!("testsrc2=s={WIDTH}x{HEIGHT}:r=30:d=2"))
        .args(["-c:v", "libx264", "-pix_fmt", "yuv420p"])
        .arg(&path)
        .status()?;
    if !status.success() {
        return Err("could not generate the source".into());
    }
    Ok(path)
}

fn frames(ffmpeg: &Path, path: &Path) -> TestResult<Vec<Vec<u8>>> {
    let decoder = FfmpegReferenceDecoder::new(ffmpeg);
    [RationalTime::new(1, 2)?, RationalTime::new(6, 5)?]
        .into_iter()
        .map(|time| {
            Ok(decoder
                .decode_video_frame_rgba(path, 0, time, WIDTH, HEIGHT)?
                .rgba)
        })
        .collect()
}

fn worst_difference(left: &[Vec<u8>], right: &[Vec<u8>]) -> u8 {
    left.iter()
        .zip(right)
        .flat_map(|(left, right)| left.iter().zip(right))
        .map(|(left, right)| left.abs_diff(*right))
        .max()
        .unwrap_or(0)
}

/// An `ffmpeg` that offers the platform's hardware decoder but fails every
/// decode that asks for it, passing everything else to the real one.
#[cfg(unix)]
fn failing_hardware(ffmpeg: &Path, folder: &Path, method: &str) -> TestResult<PathBuf> {
    use std::os::unix::fs::PermissionsExt;
    let script = folder.join("ffmpeg");
    std::fs::write(
        &script,
        format!(
            "#!/bin/sh\n\
             for argument in \"$@\"; do\n\
             case \"$argument\" in\n\
             -hwaccels) printf 'Hardware acceleration methods:\\n{method}\\n\\n'; exit 0 ;;\n\
             -hwaccel) echo 'hardware decoder failed' >&2; exit 1 ;;\n\
             esac\n\
             done\n\
             exec '{}' \"$@\"\n",
            ffmpeg.display()
        ),
    )?;
    std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755))?;
    Ok(script)
}

#[test]
#[ignore = "requires PRISM_FFMPEG"]
fn hardware_frames_match_software_and_failures_fall_back() -> TestResult {
    if std::env::var_os(prism_media::HARDWARE_DECODE_VARIABLE).is_some() {
        eprintln!("skipped: PRISM_HWACCEL is set");
        return Ok(());
    }
    let ffmpeg = ffmpeg()?;
    let folder = std::env::temp_dir().join(format!("prism-hwaccel-{}", std::process::id()));
    std::fs::create_dir_all(&folder)?;
    let path = source(&ffmpeg, &folder)?;

    assert_eq!(
        configure_hardware_decode(&ffmpeg, HardwareDecode::Off),
        None
    );
    assert!(hardware_decode_arguments(&path).is_empty());
    let software = frames(&ffmpeg, &path)?;

    match configure_hardware_decode(&ffmpeg, HardwareDecode::Auto) {
        Some(method) => {
            assert_eq!(hardware_decode_method(), Some(method));
            assert_eq!(hardware_decode_arguments(&path).len(), 2);
            let hardware = frames(&ffmpeg, &path)?;
            let worst = worst_difference(&software, &hardware);
            assert!(worst <= 2, "{method} frames differ by up to {worst}");
        }
        None => eprintln!("no hardware decoder here; comparing skipped"),
    }

    #[cfg(unix)]
    if let Some(method) = platform_methods(std::env::consts::OS).first() {
        let failing = failing_hardware(&ffmpeg, &folder, method)?;
        assert_eq!(
            configure_hardware_decode(&failing, HardwareDecode::Auto),
            Some(*method)
        );
        let other = folder.join("other.mp4");
        std::fs::copy(&path, &other)?;
        assert_eq!(hardware_decode_arguments(&other).len(), 2);
        // The hardware decode fails; the software retry gives the frames.
        let retried = frames(&failing, &other)?;
        assert_eq!(worst_difference(&software, &retried), 0);
        assert!(
            hardware_decode_arguments(&other).is_empty(),
            "the file stays in software"
        );
        // The setting itself is untouched for other files.
        assert_eq!(hardware_decode_arguments(&path).len(), 2);
    }

    configure_hardware_decode(&ffmpeg, HardwareDecode::Off);
    std::fs::remove_dir_all(&folder)?;
    Ok(())
}
