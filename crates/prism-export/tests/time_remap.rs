//! A time-remapped clip exports each stretch at its own speed, freezes
//! included. Opt-in: needs `PRISM_FFMPEG` and `PRISM_FFPROBE`.
//!
//! The source is 4 s: red for 2 s, then blue. One 4 s clip plays it with the
//! remap (0 s, 0 s), (1 s, 0.5 s), (3 s, 0.5 s), (4 s, 4 s): half speed, a
//! 2 s freeze on a red frame, then 3.5 s of source in the last second. At
//! constant speed the clip would be blue from 2 s; remapped it stays red
//! until well into its last second.

use prism_core::{ClipId, MediaAssetId, SequenceId, TrackId};
use prism_export::{BasicMp4Exporter, SequenceMp4ExportRequest};
use prism_project::{
    Clip, ClipTransform, MediaAsset, NORMAL_SPEED, Project, Sequence, SequenceCanvas, Track,
    TrackKind,
};
use prism_timeline::{RationalTime, RetimePoint};
use std::path::{Path, PathBuf};
use std::process::Command;

type TestResult<T = ()> = Result<T, Box<dyn std::error::Error>>;

fn tool(name: &str) -> TestResult<PathBuf> {
    Ok(PathBuf::from(
        std::env::var_os(name).ok_or(format!("{name} is not set"))?,
    ))
}

fn source(ffmpeg: &Path, folder: &Path) -> TestResult<PathBuf> {
    let path = folder.join("red-blue.mp4");
    let status = Command::new(ffmpeg)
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

fn project(media: &Path) -> TestResult<(Project, SequenceId)> {
    let (media_id, sequence_id) = (MediaAssetId::new(), SequenceId::new());
    let mut project = Project::new("Remap");
    project.media.insert(
        media_id,
        MediaAsset {
            id: media_id,
            source_path: media.to_string_lossy().into_owned(),
            proxy_path: None,
            proxy_source_fingerprint: None,
        },
    );
    let clip = Clip {
        id: ClipId::new(),
        media_id,
        timeline_start: RationalTime::ZERO,
        source_start: RationalTime::ZERO,
        source_duration: RationalTime::from_integer(4),
        speed: NORMAL_SPEED,
        transform: ClipTransform::default(),
    };
    let clip_id = clip.id;
    project.sequences.insert(
        sequence_id,
        Sequence {
            id: sequence_id,
            name: "Main".to_owned(),
            markers: Vec::new(),
            transitions: Vec::new(),
            titles: Vec::new(),
            tracks: vec![Track {
                id: TrackId::new(),
                kind: TrackKind::Video,
                clips: vec![clip],
                locked: false,
                visible: true,
                muted: false,
            }],
        },
    );
    let half = RationalTime::new(1, 2)?;
    let point = |t: i64, source: RationalTime| RetimePoint {
        timeline_time: RationalTime::from_integer(t),
        source_time: source,
    };
    project.set_clip_time_remap(
        clip_id,
        Some(vec![
            point(0, RationalTime::ZERO),
            point(1, half),
            point(3, half),
            point(4, RationalTime::from_integer(4)),
        ]),
    );
    project.validate()?;
    project.set_sequence_canvas(sequence_id, SequenceCanvas::new(320, 180)?)?;
    Ok((project, sequence_id))
}

#[test]
#[ignore = "requires PRISM_FFMPEG and PRISM_FFPROBE"]
fn a_remapped_clip_exports_its_ramps_and_freeze() -> TestResult {
    let (ffmpeg, ffprobe) = (tool("PRISM_FFMPEG")?, tool("PRISM_FFPROBE")?);
    let folder = std::env::temp_dir().join(format!("prism-time-remap-{}", std::process::id()));
    std::fs::create_dir_all(&folder)?;
    let media = source(&ffmpeg, &folder)?;
    let (project, sequence_id) = project(&media)?;
    let exporter = BasicMp4Exporter::new(&ffmpeg, &ffprobe);
    let output = folder.join("remapped.mp4");
    let report = exporter.export_sequence(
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
    assert!((report.duration.as_seconds_f64() - 4.0).abs() < 0.1);
    // Half speed, then frozen on source 0.5 s: red, where constant speed
    // would already be blue at 2.5 s and 3.2 s.
    for at in [0.5, 1.5, 2.5, 2.9, 3.2] {
        assert!(redness(&ffmpeg, &output, at)? > 100, "red at {at}s");
    }
    // 3.5x speed through the rest: source 2.6 s and later is blue.
    for at in [3.6, 3.9] {
        assert!(redness(&ffmpeg, &output, at)? < -100, "blue at {at}s");
    }
    let _ = std::fs::remove_dir_all(&folder);
    Ok(())
}
