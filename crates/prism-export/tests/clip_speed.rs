//! Re-timed clips export at their timeline length with picture and sound in
//! sync and the pitch kept. Opt-in: needs `PRISM_FFMPEG` and `PRISM_FFPROBE`.
//!
//! The source is 4 s: red with a 440 Hz tone for 2 s, then blue and silent.
//! Wherever the clip plays, the change from red to blue and from tone to
//! silence must land at the same exported moment.

use prism_core::{ClipId, MediaAssetId, SequenceId, TrackId};
use prism_export::{BasicMp4Exporter, SequenceMp4ExportRequest};
use prism_project::{
    Clip, ClipTransform, MediaAsset, Project, Sequence, SequenceCanvas, Track, TrackKind,
};
use prism_timeline::RationalTime;
use std::path::{Path, PathBuf};
use std::process::Command;

type TestResult<T = ()> = Result<T, Box<dyn std::error::Error>>;

struct Tools {
    ffmpeg: PathBuf,
    ffprobe: PathBuf,
}

fn tools() -> TestResult<Tools> {
    let tool = |name: &str| -> TestResult<PathBuf> {
        Ok(PathBuf::from(
            std::env::var_os(name).ok_or(format!("{name} is not set"))?,
        ))
    };
    Ok(Tools {
        ffmpeg: tool("PRISM_FFMPEG")?,
        ffprobe: tool("PRISM_FFPROBE")?,
    })
}

fn source(ffmpeg: &Path, folder: &Path) -> TestResult<PathBuf> {
    let path = folder.join("red-tone-blue-silence.mp4");
    let status = Command::new(ffmpeg)
        .args(["-v", "error", "-y"])
        .args(["-f", "lavfi", "-i", "color=c=red:s=320x180:r=30:d=2"])
        .args(["-f", "lavfi", "-i", "color=c=blue:s=320x180:r=30:d=2"])
        .args(["-f", "lavfi", "-i", "sine=f=440:r=48000:d=2"])
        .args(["-f", "lavfi", "-i", "anullsrc=r=48000:cl=mono:d=2"])
        .args([
            "-filter_complex",
            "[0:v][2:a][1:v][3:a]concat=n=2:v=1:a=1[v][a]",
            "-map",
            "[v]",
            "-map",
            "[a]",
            "-c:v",
            "libx264",
            "-pix_fmt",
            "yuv420p",
            "-c:a",
            "aac",
        ])
        .arg(&path)
        .status()?;
    if !status.success() {
        return Err("could not generate the source".into());
    }
    Ok(path)
}

fn clip(media_id: MediaAssetId, source_start: i64, speed: RationalTime) -> Clip {
    Clip {
        id: ClipId::new(),
        media_id,
        timeline_start: RationalTime::ZERO,
        source_start: RationalTime::from_integer(source_start),
        source_duration: RationalTime::from_integer(4 - source_start),
        speed,
        transform: ClipTransform::default(),
    }
}

/// Exports the source from `source_start` at `speed` on linked-style video
/// and audio tracks, returning the output path and its duration.
fn export(
    tools: &Tools,
    folder: &Path,
    media: &Path,
    source_start: i64,
    (speed, maintain_pitch): (RationalTime, bool),
) -> TestResult<(PathBuf, f64)> {
    let media_id = MediaAssetId::new();
    let sequence_id = SequenceId::new();
    let mut project = Project::new("Speed");
    project.media.insert(
        media_id,
        MediaAsset {
            id: media_id,
            source_path: media.to_string_lossy().into_owned(),
            proxy_path: None,
            proxy_source_fingerprint: None,
        },
    );
    let sound = clip(media_id, source_start, speed);
    let track = |kind, clip| Track {
        id: TrackId::new(),
        kind,
        clips: vec![clip],
        locked: false,
        visible: true,
        muted: false,
    };
    project.sequences.insert(
        sequence_id,
        Sequence {
            id: sequence_id,
            name: "Main".to_owned(),
            markers: Vec::new(),
            transitions: Vec::new(),
            titles: Vec::new(),
            tracks: vec![
                track(TrackKind::Video, clip(media_id, source_start, speed)),
                track(TrackKind::Audio, sound.clone()),
            ],
        },
    );
    project.set_clip_maintain_pitch(sound.id, maintain_pitch);
    project.validate()?;
    project.set_sequence_canvas(sequence_id, SequenceCanvas::new(320, 180)?)?;
    let output = folder.join(format!(
        "speed-{}-{}-{maintain_pitch}.mp4",
        speed.value(),
        speed.timescale()
    ));
    let report = BasicMp4Exporter::new(&tools.ffmpeg, &tools.ffprobe).export_sequence(
        &project,
        sequence_id,
        &SequenceMp4ExportRequest {
            width: 320,
            height: 180,
            frame_rate: RationalTime::new(30, 1)?,
            video_bitrate_kbps: 1_000,
            audio_bitrate_kbps: 192,
            output: output.clone(),
        },
    )?;
    assert!(report.has_audio, "the export has sound");
    Ok((output, report.duration.as_seconds_f64()))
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

/// The exported sound as 48 kHz mono samples.
fn samples(ffmpeg: &Path, file: &Path) -> TestResult<Vec<f32>> {
    let output = Command::new(ffmpeg)
        .args(["-v", "error", "-i"])
        .arg(file)
        .args([
            "-map", "0:a:0", "-ac", "1", "-ar", "48000", "-f", "f32le", "-",
        ])
        .output()?;
    Ok(output
        .stdout
        .chunks_exact(4)
        .map(|bytes| f32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]))
        .collect())
}

/// The window [`from`, `to`) seconds of `samples`.
fn window(samples: &[f32], from: f64, to: f64) -> &[f32] {
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let index = |seconds: f64| ((seconds * 48_000.0) as usize).min(samples.len());
    &samples[index(from)..index(to)]
}

#[allow(clippy::cast_precision_loss)]
fn rms(samples: &[f32]) -> f64 {
    let sum: f64 = samples.iter().map(|s| f64::from(*s).powi(2)).sum();
    (sum / samples.len().max(1) as f64).sqrt()
}

/// Frequency estimated from rising zero crossings.
#[allow(clippy::cast_precision_loss)]
fn frequency(samples: &[f32]) -> f64 {
    let rising = samples
        .windows(2)
        .filter(|pair| pair[0] < 0.0 && pair[1] >= 0.0)
        .count();
    rising as f64 * 48_000.0 / samples.len().max(1) as f64
}

/// Checks the export lasts `length` s, changes picture and sound at `cut` s
/// and plays the tone at `pitch` Hz.
fn assert_in_sync(
    ffmpeg: &Path,
    file: &Path,
    duration: f64,
    (length, cut): (f64, f64),
    pitch: f64,
) -> TestResult {
    assert!(
        (duration - length).abs() < 0.1,
        "lasts {length}s, not {duration}s"
    );
    let before = redness(ffmpeg, file, cut - 0.2)?;
    let after = redness(ffmpeg, file, cut + 0.2)?;
    assert!(before > 150, "red before {cut}s: {before}");
    assert!(after < -150, "blue after {cut}s: {after}");
    let sound = samples(ffmpeg, file)?;
    let tone = window(&sound, cut - 0.6, cut - 0.15);
    let quiet = window(&sound, cut + 0.15, cut + 0.6);
    assert!(rms(tone) > 0.05, "tone before {cut}s: {}", rms(tone));
    assert!(rms(quiet) < 0.01, "silence after {cut}s: {}", rms(quiet));
    let heard = frequency(tone);
    assert!(
        (heard - pitch).abs() < pitch * 0.03,
        "the tone at {pitch} Hz, not {heard}"
    );
    Ok(())
}

#[test]
#[ignore = "requires PRISM_FFMPEG and PRISM_FFPROBE"]
fn double_and_half_speed_clips_export_in_sync_with_the_pitch_kept() -> TestResult {
    let tools = tools()?;
    let folder = std::env::temp_dir().join(format!("prism-clip-speed-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir(&folder)?;
    let media = source(&tools.ffmpeg, &folder)?;
    // 2x: the 4 s source lasts 2 s and changes at 1 s.
    let double = (RationalTime::from_integer(2), true);
    let (file, duration) = export(&tools, &folder, &media, 0, double)?;
    assert_in_sync(&tools.ffmpeg, &file, duration, (2.0, 1.0), 440.0)?;
    // 1/2x from source 1 s: 3 s of source lasts 6 s and changes at 2 s.
    let half = (RationalTime::new(1, 2)?, true);
    let (file, duration) = export(&tools, &folder, &media, 1, half)?;
    assert_in_sync(&tools.ffmpeg, &file, duration, (6.0, 2.0), 440.0)?;
    std::fs::remove_dir_all(folder)?;
    Ok(())
}

/// With Maintain Audio Pitch off (#572) the tone follows the speed like
/// tape, and picture and sound still change together.
#[test]
#[ignore = "requires PRISM_FFMPEG and PRISM_FFPROBE"]
fn clips_without_maintained_pitch_play_like_tape_in_sync() -> TestResult {
    let tools = tools()?;
    let folder = std::env::temp_dir().join(format!("prism-clip-tape-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir(&folder)?;
    let media = source(&tools.ffmpeg, &folder)?;
    // 2x: an octave up.
    let double = (RationalTime::from_integer(2), false);
    let (file, duration) = export(&tools, &folder, &media, 0, double)?;
    assert_in_sync(&tools.ffmpeg, &file, duration, (2.0, 1.0), 880.0)?;
    // 1/2x from source 1 s: an octave down.
    let half = (RationalTime::new(1, 2)?, false);
    let (file, duration) = export(&tools, &folder, &media, 1, half)?;
    assert_in_sync(&tools.ffmpeg, &file, duration, (6.0, 2.0), 220.0)?;
    // 33.33% needs a sample rate of 15,998.4 Hz: the whole rate and a
    // pitch-kept remainder keep the length and the cut exact.
    let third = (RationalTime::new(3333, 10_000)?, false);
    let (file, duration) = export(&tools, &folder, &media, 1, third)?;
    assert_in_sync(
        &tools.ffmpeg,
        &file,
        duration,
        (3.0 / 0.3333, 1.0 / 0.3333),
        440.0 * 0.3333,
    )?;
    std::fs::remove_dir_all(folder)?;
    Ok(())
}
