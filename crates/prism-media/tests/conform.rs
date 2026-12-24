//! Conforming variable-frame-rate media (`docs/QUESTIONS.md`, "Variable
//! frame rate"). Opt-in: needs `PRISM_FFMPEG` and `PRISM_FFPROBE`.
//!
//! The source is 2 s recorded at 30 fps, but with every third frame only in
//! its second half, as a phone drops frames when busy. Inspection must call
//! it variable; the conformed copy must have a constant 30 fps, 60 frames,
//! sound, and each frame where the source had it.

use prism_media::{
    ConformRequest, FfmpegConformer, FfprobeInspector, FrameRateEvidence, MediaError,
    PacketTimingEvidence, StreamKind, conform_rate,
};
use prism_timeline::RationalTime;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::AtomicBool;

type TestResult<T = ()> = Result<T, Box<dyn std::error::Error>>;

fn tool(name: &str) -> TestResult<PathBuf> {
    Ok(PathBuf::from(
        std::env::var_os(name).ok_or(format!("{name} is not set"))?,
    ))
}

/// A clock counting frames: frame `n` of the 30 fps original shows `n`.
fn variable_source(ffmpeg: &Path, folder: &Path) -> TestResult<PathBuf> {
    let path = folder.join("phone.mp4");
    let status = Command::new(ffmpeg)
        .args(["-v", "error", "-y"])
        .args(["-f", "lavfi", "-i", "testsrc2=s=320x180:r=30:d=2"])
        .args(["-f", "lavfi", "-i", "sine=f=440:r=48000:d=2"])
        .args([
            "-vf",
            "select='lt(n\\,30)+not(mod(n\\,3))'",
            "-fps_mode",
            "vfr",
        ])
        .args(["-c:v", "libx264", "-pix_fmt", "yuv420p", "-c:a", "aac"])
        .arg(&path)
        .status()?;
    if !status.success() {
        return Err("could not generate the source".into());
    }
    Ok(path)
}

/// Mean grey level of the frame shown at `seconds`, 16 by 9.
fn picture(ffmpeg: &Path, file: &Path, seconds: f64) -> TestResult<Vec<u8>> {
    let output = Command::new(ffmpeg)
        .args(["-v", "error", "-ss", &format!("{seconds}"), "-i"])
        .arg(file)
        .args(["-frames:v", "1", "-vf", "scale=16:9,format=gray"])
        .args(["-f", "rawvideo", "-"])
        .output()?;
    if output.stdout.len() != 144 {
        return Err(format!("no frame at {seconds}s").into());
    }
    Ok(output.stdout)
}

fn difference(left: &[u8], right: &[u8]) -> f64 {
    left.iter()
        .zip(right)
        .map(|(left, right)| f64::from(left.abs_diff(*right)))
        .sum::<f64>()
        / 144.0
}

#[test]
#[ignore = "requires PRISM_FFMPEG and PRISM_FFPROBE"]
fn a_variable_recording_is_found_and_conformed_to_a_constant_rate() -> TestResult {
    let (ffmpeg, ffprobe) = (tool("PRISM_FFMPEG")?, tool("PRISM_FFPROBE")?);
    let folder = std::env::temp_dir().join(format!("prism-conform-{}", std::process::id()));
    std::fs::create_dir_all(&folder)?;
    let source = variable_source(&ffmpeg, &folder)?;
    let inspector = FfprobeInspector::new(&ffprobe);
    let video = |path: &Path| -> TestResult<prism_media::VideoMetadata> {
        inspector
            .inspect(path)?
            .streams
            .into_iter()
            .find_map(|stream| match stream.kind {
                StreamKind::Video(video) => Some(video),
                _ => None,
            })
            .ok_or_else(|| "no picture".into())
    };
    let original = video(&source)?;
    assert_eq!(
        original.frame_rate_evidence,
        FrameRateEvidence::VariableLikely
    );
    assert_eq!(
        inspector.inspect_video_packet_timing(&source, 0)?.evidence,
        PacketTimingEvidence::ObservedVariable
    );
    let rate = conform_rate(original.nominal_frame_rate, original.average_frame_rate)
        .ok_or("no rate to conform to")?;
    assert_eq!(rate, RationalTime::new(30, 1)?, "the recording's own rate");

    let output = folder.join("phone conformed.mov");
    let request = ConformRequest {
        source: source.clone(),
        output: output.clone(),
        rate,
        audio: true,
    };
    let conformer = FfmpegConformer::new(&ffmpeg);
    assert_eq!(conformer.render(&request, &AtomicBool::new(false))?, output);
    let copy = video(&output)?;
    assert_eq!(copy.frame_rate_evidence, FrameRateEvidence::ConstantLikely);
    assert_eq!(copy.average_frame_rate, Some(rate));
    let timing = inspector.inspect_video_packet_timing(&output, 0)?;
    assert_eq!(timing.evidence, PacketTimingEvidence::ObservedConstant);
    assert_eq!(timing.packet_count, 60, "a frame on every tick of 2 s");
    let metadata = inspector.inspect(&output)?;
    assert!(
        metadata
            .streams
            .iter()
            .any(|stream| matches!(stream.kind, StreamKind::Audio(_))),
        "the sound is kept"
    );
    // Frames stay where they were: early on every frame matches, and later
    // each tick shows the source frame nearest it.
    for seconds in [0.5, 1.2, 1.5, 1.9] {
        let (before, after) = (
            picture(&ffmpeg, &source, seconds)?,
            picture(&ffmpeg, &output, seconds)?,
        );
        let error = difference(&before, &after);
        assert!(error < 8.0, "the picture at {seconds}s moved: {error}");
    }

    // Never over an existing file; a cancelled conform leaves nothing.
    assert!(matches!(
        conformer.render(&request, &AtomicBool::new(false)),
        Err(MediaError::ProxyDestinationExists(_))
    ));
    let cancelled = ConformRequest {
        output: folder.join("cancelled.mov"),
        ..request
    };
    assert!(matches!(
        conformer.render(&cancelled, &AtomicBool::new(true)),
        Err(MediaError::ProxyCancelled)
    ));
    assert!(!cancelled.output.exists());
    let leftovers = std::fs::read_dir(&folder)?
        .filter_map(Result::ok)
        .filter(|entry| entry.file_name().to_string_lossy().starts_with('.'))
        .count();
    assert_eq!(leftovers, 0, "no partial files are left behind");
    let _ = std::fs::remove_dir_all(&folder);
    Ok(())
}
