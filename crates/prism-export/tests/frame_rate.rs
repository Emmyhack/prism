//! Opt-in checks that Interpret Footage's frame rate is exported
//! (`docs/QUESTIONS.md`, "Interpret Footage: frame rate (#668)"): a 60 fps
//! source whose brightness counts its frames, with a tone in its first
//! 0.8 s, read at 24 fps plays two and a half times slower, picture and
//! sound together, while read at its own rate it plays as filmed.

use prism_commands::{Command, CommandEngine};
use prism_core::{ClipId, MediaAssetId, SequenceId, TrackId};
use prism_export::{BasicMp4Exporter, SequenceExportOptions, SequenceMp4ExportRequest};
use prism_project::{MediaFrameRate, Project, SequenceCanvas, TrackKind};
use prism_timeline::RationalTime;
use std::{fs, path::Path, path::PathBuf, process::Command as Process};

type TestResult<T = ()> = Result<T, Box<dyn std::error::Error>>;

const SIZE: usize = 64;

fn tool(name: &str) -> TestResult<PathBuf> {
    Ok(PathBuf::from(
        std::env::var_os(name).ok_or(format!("{name} is not set"))?,
    ))
}

/// Two seconds at 60 fps, frame `n` grey at `2n`, with a 1 kHz tone for
/// its first 0.8 s and silence after.
fn make(ffmpeg: &Path, output: &Path) -> TestResult {
    let status = Process::new(ffmpeg)
        .args(["-v", "error", "-nostdin", "-y", "-f", "lavfi", "-i"])
        .arg(format!(
            "color=c=black:s={SIZE}x{SIZE}:r=60:d=2,geq=lum='2*N':cb=128:cr=128,format=yuv420p"
        ))
        .args(["-f", "lavfi", "-i"])
        .arg("sine=f=1000:r=48000:d=0.8,apad=whole_dur=2")
        .args([
            "-map", "0:v", "-map", "1:a", "-c:v", "libx264", "-qp", "0", "-g", "1", "-c:a", "aac",
            "-t", "2",
        ])
        .arg(output)
        .status()?;
    if !status.success() {
        return Err("ffmpeg could not make the source".into());
    }
    Ok(())
}

/// Exports two seconds of `source`, picture and sound, read at `rate`.
fn export_as(
    ffmpeg: &Path,
    ffprobe: &Path,
    (source, rate): (&Path, Option<MediaFrameRate>),
    output: &Path,
) -> TestResult {
    let mut project = Project::new("Rates");
    let (media_id, sequence_id) = (MediaAssetId::new(), SequenceId::new());
    let (video, audio) = (TrackId::new(), TrackId::new());
    let clip = |track_id| Command::InsertClip {
        sequence_id,
        track_id,
        id: ClipId::new(),
        media_id,
        timeline_start: RationalTime::ZERO,
        source_start: RationalTime::ZERO,
        source_duration: RationalTime::from_integer(2),
    };
    CommandEngine::execute_transaction(
        &mut project,
        "Setup",
        vec![
            Command::ImportMedia {
                id: media_id,
                source_path: source.to_string_lossy().into_owned(),
            },
            Command::CreateSequence {
                id: sequence_id,
                name: "Main".to_owned(),
            },
            Command::CreateTrack {
                sequence_id,
                id: video,
                kind: TrackKind::Video,
            },
            Command::CreateTrack {
                sequence_id,
                id: audio,
                kind: TrackKind::Audio,
            },
            clip(video),
            clip(audio),
            Command::SetMediaFrameRate {
                media_id,
                frame_rate: rate,
            },
        ],
    )?;
    project.set_sequence_canvas(sequence_id, SequenceCanvas::new(64, 64)?)?;
    BasicMp4Exporter::new(ffmpeg, ffprobe).export_sequence_with_options(
        &project,
        sequence_id,
        &SequenceMp4ExportRequest {
            width: 64,
            height: 64,
            frame_rate: RationalTime::from_integer(25),
            video_bitrate_kbps: 4_000,
            audio_bitrate_kbps: 128,
            output: output.to_path_buf(),
        },
        &SequenceExportOptions::default(),
        None,
        |_| {},
    )?;
    Ok(())
}

/// The brightness [`grey`] reads for source frame `n`: the source's grey
/// `2n` is limited-range video, which full-range grey stretches.
fn shown(n: u16) -> u8 {
    u8::try_from((2 * n).saturating_sub(16) * 255 / 219).unwrap_or(u8::MAX)
}

/// The brightness at the middle of the frame `at` seconds in.
fn grey(ffmpeg: &Path, file: &Path, at: &str) -> TestResult<u8> {
    let output = Process::new(ffmpeg)
        .args(["-v", "error", "-nostdin", "-ss", at, "-i"])
        .arg(file)
        .args([
            "-frames:v",
            "1",
            "-vf",
            "format=gray",
            "-f",
            "rawvideo",
            "-",
        ])
        .output()?;
    if output.stdout.len() != SIZE * SIZE {
        return Err(format!("ffmpeg decoded {} bytes, not a frame", output.stdout.len()).into());
    }
    Ok(output.stdout[SIZE * (SIZE / 2) + SIZE / 2])
}

/// The loudest sample, as a fraction of full scale, from 1.4 s to 1.6 s.
fn peak_late(ffmpeg: &Path, file: &Path) -> TestResult<f64> {
    let output = Process::new(ffmpeg)
        .args(["-v", "error", "-nostdin", "-ss", "1.4", "-t", "0.2", "-i"])
        .arg(file)
        .args(["-vn", "-ac", "1", "-f", "s16le", "-"])
        .output()?;
    let peak = output
        .stdout
        .chunks_exact(2)
        .map(|pair| i16::from_le_bytes([pair[0], pair[1]]).unsigned_abs())
        .max()
        .ok_or("no sound")?;
    Ok(f64::from(peak) / f64::from(i16::MAX))
}

/// The length of `file`'s sound, in seconds.
fn sound_seconds(ffprobe: &Path, file: &Path) -> TestResult<f64> {
    let output = Process::new(ffprobe)
        .args([
            "-v",
            "error",
            "-select_streams",
            "a:0",
            "-show_entries",
            "stream=duration",
            "-of",
            "csv=p=0",
        ])
        .arg(file)
        .output()?;
    Ok(String::from_utf8(output.stdout)?.trim().parse()?)
}

#[test]
#[ignore = "requires PRISM_FFMPEG and PRISM_FFPROBE"]
fn a_source_read_at_another_frame_rate_plays_at_that_rate() -> TestResult {
    let ffmpeg = tool("PRISM_FFMPEG")?;
    let ffprobe = tool("PRISM_FFPROBE")?;
    let folder = std::env::temp_dir().join(format!("prism-frame-rate-{}", std::process::id()));
    let _ = fs::remove_dir_all(&folder);
    fs::create_dir_all(&folder)?;
    let source = folder.join("fast.mp4");
    make(&ffmpeg, &source)?;

    // At its own rate, one second in is frame 60, and the
    // tone has ended by 1.4 s.
    let own = folder.join("own.mp4");
    export_as(&ffmpeg, &ffprobe, (&source, None), &own)?;
    let at_one = grey(&ffmpeg, &own, "1")?;
    assert!(at_one.abs_diff(shown(60)) <= 6, "as filmed: {at_one}");
    assert!(peak_late(&ffmpeg, &own)? < 0.01, "the tone has ended");

    // Read at 24 fps, one second in is file time 0.4 s: frame 24. The tone, 0.8 s of file, now lasts two seconds, and the clip
    // is still two seconds long.
    let slow = MediaFrameRate::new(
        RationalTime::from_integer(24),
        RationalTime::from_integer(60),
    )
    .ok_or("rate")?;
    let read_slow = folder.join("slow.mp4");
    export_as(&ffmpeg, &ffprobe, (&source, Some(slow)), &read_slow)?;
    let at_one = grey(&ffmpeg, &read_slow, "1")?;
    assert!(at_one.abs_diff(shown(24)) <= 4, "read at 24 fps: {at_one}");
    let at_half = grey(&ffmpeg, &read_slow, "0.5")?;
    assert!(
        at_half.abs_diff(shown(12)) <= 4,
        "half a second in: {at_half}"
    );
    assert!(
        peak_late(&ffmpeg, &read_slow)? > 0.03,
        "the tone still plays"
    );
    let length = sound_seconds(&ffprobe, &read_slow)?;
    assert!((length - 2.0).abs() < 0.1, "still two seconds: {length}");
    fs::remove_dir_all(&folder)?;
    Ok(())
}
