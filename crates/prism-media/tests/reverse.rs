//! Reversed renders play the source backwards, picture and sound. Opt-in:
//! needs `PRISM_FFMPEG`.
//!
//! The source is 4 s: red with a 440 Hz tone for 2 s, then blue and silent
//! for 2 s. Reversed, it must be blue and silent first, then red with the
//! tone, and keep its length.

use prism_media::{FfmpegReverseRenderer, MediaError, ReverseRequest};
use prism_timeline::RationalTime;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::AtomicBool;

type TestResult<T = ()> = Result<T, Box<dyn std::error::Error>>;

fn ffmpeg() -> TestResult<PathBuf> {
    Ok(PathBuf::from(
        std::env::var_os("PRISM_FFMPEG").ok_or("PRISM_FFMPEG is not set")?,
    ))
}

fn source(ffmpeg: &Path, folder: &Path) -> TestResult<PathBuf> {
    let path = folder.join("red-tone-blue-silence.mp4");
    let status = Command::new(ffmpeg)
        .args(["-v", "error", "-y"])
        .args(["-f", "lavfi", "-i", "color=c=red:s=160x90:r=30:d=2"])
        .args(["-f", "lavfi", "-i", "color=c=blue:s=160x90:r=30:d=2"])
        .args(["-f", "lavfi", "-i", "sine=f=440:r=48000:d=2"])
        .args(["-f", "lavfi", "-i", "anullsrc=r=48000:cl=mono:d=2"])
        .args([
            "-filter_complex",
            "[0:v][2:a][1:v][3:a]concat=n=2:v=1:a=1[v][a]",
        ])
        .args([
            "-map", "[v]", "-map", "[a]", "-c:v", "libx264", "-pix_fmt", "yuv420p",
        ])
        .args(["-c:a", "aac"])
        .arg(&path)
        .status()?;
    if !status.success() {
        return Err("could not generate the source".into());
    }
    Ok(path)
}

/// Red minus blue of the centre pixel of the frame at `seconds`.
fn redness(ffmpeg: &Path, file: &Path, seconds: f64) -> TestResult<i32> {
    let output = Command::new(ffmpeg)
        .args(["-v", "error", "-ss", &format!("{seconds}"), "-i"])
        .arg(file)
        .args(["-frames:v", "1", "-vf", "crop=2:2", "-f", "rawvideo"])
        .args(["-pix_fmt", "rgb24", "-"])
        .output()?;
    match output.stdout.get(..3) {
        Some([red, _, blue]) => Ok(i32::from(*red) - i32::from(*blue)),
        _ => Err(format!("no frame at {seconds}s").into()),
    }
}

/// Root-mean-square level of the sound from `from` for half a second.
fn loudness(ffmpeg: &Path, file: &Path, from: f64) -> TestResult<f64> {
    let output = Command::new(ffmpeg)
        .args(["-v", "error", "-ss", &format!("{from}"), "-t", "0.5", "-i"])
        .arg(file)
        .args(["-vn", "-ac", "1", "-ar", "48000", "-f", "f32le", "-"])
        .output()?;
    let samples: Vec<f64> = output
        .stdout
        .chunks_exact(4)
        .filter_map(|bytes| <[u8; 4]>::try_from(bytes).ok())
        .map(|bytes| f64::from(f32::from_le_bytes(bytes)))
        .collect();
    if samples.is_empty() {
        return Err(format!("no sound at {from}s").into());
    }
    #[allow(clippy::cast_precision_loss)]
    let mean = samples.iter().map(|sample| sample * sample).sum::<f64>() / samples.len() as f64;
    Ok(mean.sqrt())
}

fn duration(ffmpeg: &Path, file: &Path) -> TestResult<f64> {
    // Decode to null and read the last reported time.
    let output = Command::new(ffmpeg)
        .args(["-v", "info", "-i"])
        .arg(file)
        .args(["-f", "null", "-"])
        .output()?;
    let log = String::from_utf8_lossy(&output.stderr);
    let time = log
        .rsplit("time=")
        .next()
        .and_then(|rest| rest.split_whitespace().next())
        .ok_or("no duration")?;
    let mut seconds = 0.0;
    for part in time.split(':') {
        seconds = seconds * 60.0 + part.parse::<f64>()?;
    }
    Ok(seconds)
}

#[test]
#[ignore = "requires PRISM_FFMPEG"]
fn a_reversed_render_plays_picture_and_sound_backwards() -> TestResult {
    let ffmpeg = ffmpeg()?;
    let folder = std::env::temp_dir().join(format!("prism-reverse-{}", std::process::id()));
    std::fs::create_dir_all(&folder)?;
    let media = source(&ffmpeg, &folder)?;
    let output = folder.join("reversed.mov");
    let request = ReverseRequest {
        source: media,
        output: output.clone(),
        duration: RationalTime::from_integer(4),
        video: true,
        audio: true,
    };
    let renderer = FfmpegReverseRenderer::new(&ffmpeg);
    let mut reported = Vec::new();
    renderer.render(&request, &AtomicBool::new(false), |done| {
        reported.push(done);
    })?;
    assert_eq!(reported.len(), 5, "one report per 1 s chunk, then the join");
    assert!(
        reported.windows(2).all(|pair| pair[0] < pair[1]),
        "{reported:?}"
    );
    assert!((reported[4] - 1.0).abs() < f32::EPSILON);
    assert!(
        (duration(&ffmpeg, &output)? - 4.0).abs() < 0.1,
        "keeps its length"
    );
    for at in [0.2, 1.0, 1.8] {
        assert!(
            redness(&ffmpeg, &output, at)? < -100,
            "blue first, at {at}s"
        );
    }
    for at in [2.2, 3.0, 3.8] {
        assert!(redness(&ffmpeg, &output, at)? > 100, "then red, at {at}s");
    }
    assert!(loudness(&ffmpeg, &output, 0.5)? < 0.01, "silent first");
    assert!(
        loudness(&ffmpeg, &output, 3.0)? > 0.05,
        "then the tone (about 0.088 RMS)"
    );

    // It never replaces a file, and a cancelled render leaves nothing.
    assert!(matches!(
        renderer.render(&request, &AtomicBool::new(false), |_| {}),
        Err(MediaError::ProxyDestinationExists(_))
    ));
    let cancelled = ReverseRequest {
        output: folder.join("cancelled.mov"),
        ..request
    };
    assert!(matches!(
        renderer.render(&cancelled, &AtomicBool::new(true), |_| {}),
        Err(MediaError::ProxyCancelled)
    ));
    assert!(!cancelled.output.exists());
    let leftovers = std::fs::read_dir(&folder)?
        .filter_map(Result::ok)
        .filter(|entry| entry.file_name().to_string_lossy().starts_with('.'))
        .count();
    assert_eq!(leftovers, 0, "work folders are removed");
    let _ = std::fs::remove_dir_all(&folder);
    Ok(())
}
