//! Nested sequences export through intermediate renders, nests within nests
//! included. Opt-in: needs `PRISM_FFMPEG` and `PRISM_FFPROBE`.
//!
//! "Inner" plays a 4 s source: red for 2 s, then blue. "Middle" nests Inner
//! from 1 s to 3 s, and "Outer" nests Middle from 0.5 s to 2 s. So Outer at
//! t shows source 1.5 s + t: red before 0.5 s, blue after.

use prism_commands::{Command, CommandEngine};
use prism_core::{ClipId, MediaAssetId, SequenceId, TrackId};
use prism_export::{BasicMp4Exporter, SequenceMp4ExportRequest};
use prism_project::{Project, SequenceCanvas, TrackKind};
use prism_timeline::RationalTime;
use std::path::{Path, PathBuf};
use std::process::Command as Process;

type TestResult<T = ()> = Result<T, Box<dyn std::error::Error>>;

fn tool(name: &str) -> TestResult<PathBuf> {
    Ok(PathBuf::from(
        std::env::var_os(name).ok_or(format!("{name} is not set"))?,
    ))
}

fn source(ffmpeg: &Path, folder: &Path) -> TestResult<PathBuf> {
    let path = folder.join("red-blue.mp4");
    let status = Process::new(ffmpeg)
        .args(["-v", "error", "-y"])
        .args(["-f", "lavfi", "-i", "color=c=red:s=320x180:r=30:d=2"])
        .args(["-f", "lavfi", "-i", "color=c=blue:s=320x180:r=30:d=2"])
        .args([
            "-filter_complex",
            "[0:v][1:v]concat=n=2:v=1[v]",
            "-map",
            "[v]",
        ])
        .args(["-c:v", "libx264", "-pix_fmt", "yuv420p"])
        .arg(&path)
        .status()?;
    if !status.success() {
        return Err("could not generate the source".into());
    }
    Ok(path)
}

/// Red minus blue of the centre pixel of the frame at `seconds`.
fn redness(ffmpeg: &Path, file: &Path, seconds: f64) -> TestResult<i32> {
    let output = Process::new(ffmpeg)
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

/// A sequence with one video track holding one clip of `media` from
/// `source_start` for `duration`.
fn sequence(
    project: &mut Project,
    name: &str,
    media: MediaAssetId,
    source_start: RationalTime,
    duration: RationalTime,
) -> TestResult<SequenceId> {
    let (id, track) = (SequenceId::new(), TrackId::new());
    CommandEngine::execute_transaction(
        project,
        name,
        vec![
            Command::CreateSequence {
                id,
                name: name.to_owned(),
            },
            Command::CreateTrack {
                sequence_id: id,
                id: track,
                kind: TrackKind::Video,
            },
            Command::InsertClip {
                sequence_id: id,
                track_id: track,
                id: ClipId::new(),
                media_id: media,
                timeline_start: RationalTime::ZERO,
                source_start,
                source_duration: duration,
            },
        ],
    )?;
    project.set_sequence_canvas(id, SequenceCanvas::new(320, 180)?)?;
    Ok(id)
}

fn request(output: PathBuf) -> TestResult<SequenceMp4ExportRequest> {
    Ok(SequenceMp4ExportRequest {
        width: 320,
        height: 180,
        frame_rate: RationalTime::new(30, 1)?,
        video_bitrate_kbps: 1_000,
        audio_bitrate_kbps: 192,
        output,
    })
}

fn nest(project: &mut Project, sequence_id: SequenceId) -> TestResult<MediaAssetId> {
    let id = MediaAssetId::new();
    CommandEngine::execute(project, Command::NestSequence { id, sequence_id })?;
    Ok(id)
}

#[test]
#[ignore = "requires PRISM_FFMPEG and PRISM_FFPROBE"]
fn nests_within_nests_export_their_footage() -> TestResult {
    let (ffmpeg, ffprobe) = (tool("PRISM_FFMPEG")?, tool("PRISM_FFPROBE")?);
    let folder = std::env::temp_dir().join(format!("prism-nesting-{}", std::process::id()));
    std::fs::create_dir_all(&folder)?;
    let media = source(&ffmpeg, &folder)?;
    let mut project = Project::new("Nesting");
    let source_id = MediaAssetId::new();
    CommandEngine::execute(
        &mut project,
        Command::ImportMedia {
            id: source_id,
            source_path: media.to_string_lossy().into_owned(),
        },
    )?;
    let s = RationalTime::from_integer;
    let half = |n| RationalTime::new(n, 2);
    let inner = sequence(&mut project, "Inner", source_id, s(0), s(4))?;
    let inner_nest = nest(&mut project, inner)?;
    let middle = sequence(&mut project, "Middle", inner_nest, s(1), s(2))?;
    let middle_nest = nest(&mut project, middle)?;
    let outer = sequence(&mut project, "Outer", middle_nest, half(1)?, half(3)?)?;

    let exporter = BasicMp4Exporter::new(&ffmpeg, &ffprobe);
    let output = folder.join("outer.mp4");
    let report = exporter.export_sequence(&project, outer, &request(output.clone())?)?;
    assert!((report.duration.as_seconds_f64() - 1.5).abs() < 0.1);
    for at in [0.1, 0.3] {
        assert!(redness(&ffmpeg, &output, at)? > 100, "red at {at}s");
    }
    for at in [0.7, 1.0, 1.4] {
        assert!(redness(&ffmpeg, &output, at)? < -100, "blue at {at}s");
    }

    // Showing past the end of a nested sequence is refused.
    let late = sequence(&mut project, "Late", inner_nest, s(3), s(2))?;
    let error = exporter
        .export_sequence(&project, late, &request(folder.join("late.mp4"))?)
        .err()
        .ok_or("exported past the end")?;
    assert!(matches!(
        error,
        prism_export::ExportError::NestRangeBeyondSequence(_)
    ));
    let _ = std::fs::remove_dir_all(&folder);
    Ok(())
}
