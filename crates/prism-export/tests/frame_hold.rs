//! A held clip exports as one still frame for its whole length. Opt-in:
//! needs `PRISM_FFMPEG` and `PRISM_FFPROBE`.
//!
//! The source is 4 s: red for 2 s, then blue. The first clip plays source
//! 0-2 s (red) but holds the frame at 3 s (blue); the second plays source
//! 0-2 s normally. The export must be blue for 2 s, then red.

use prism_core::{ClipId, MediaAssetId, SequenceId, TrackId};
use prism_export::{BasicMp4Exporter, ExportError, SequenceMp4ExportRequest};
use prism_project::{
    Clip, ClipTransform, MediaAsset, NORMAL_SPEED, Project, Sequence, SequenceCanvas, Track,
    TrackKind, Transition, TransitionAlignment, TransitionKind,
};
use prism_timeline::RationalTime;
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

fn clip(media_id: MediaAssetId, timeline_start: i64) -> Clip {
    Clip {
        id: ClipId::new(),
        media_id,
        timeline_start: RationalTime::from_integer(timeline_start),
        source_start: RationalTime::ZERO,
        source_duration: RationalTime::from_integer(2),
        speed: NORMAL_SPEED,
        transform: ClipTransform::default(),
    }
}

/// A sequence with a held clip at 0-2 s and a normal clip at 2-4 s.
fn project(media: &Path) -> TestResult<(Project, SequenceId, ClipId, ClipId)> {
    let (media_id, sequence_id) = (MediaAssetId::new(), SequenceId::new());
    let mut project = Project::new("Hold");
    project.media.insert(
        media_id,
        MediaAsset {
            id: media_id,
            source_path: media.to_string_lossy().into_owned(),
            proxy_path: None,
            proxy_source_fingerprint: None,
        },
    );
    let (held, normal) = (clip(media_id, 0), clip(media_id, 2));
    let (held_id, normal_id) = (held.id, normal.id);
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
                clips: vec![held, normal],
                locked: false,
                visible: true,
                muted: false,
            }],
        },
    );
    project.set_clip_hold(held_id, Some(RationalTime::from_integer(3)));
    project.validate()?;
    project.set_sequence_canvas(sequence_id, SequenceCanvas::new(320, 180)?)?;
    Ok((project, sequence_id, held_id, normal_id))
}

fn request(output: &Path) -> TestResult<SequenceMp4ExportRequest> {
    Ok(SequenceMp4ExportRequest {
        width: 320,
        height: 180,
        frame_rate: RationalTime::new(30, 1)?,
        video_bitrate_kbps: 1_000,
        audio_bitrate_kbps: 192,
        output: output.to_path_buf(),
    })
}

#[test]
#[ignore = "requires PRISM_FFMPEG and PRISM_FFPROBE"]
fn a_held_clip_exports_its_frame_for_its_whole_length() -> TestResult {
    let (ffmpeg, ffprobe) = (tool("PRISM_FFMPEG")?, tool("PRISM_FFPROBE")?);
    let folder = std::env::temp_dir().join(format!("prism-frame-hold-{}", std::process::id()));
    std::fs::create_dir_all(&folder)?;
    let media = source(&ffmpeg, &folder)?;
    let (mut project, sequence_id, held_id, normal_id) = project(&media)?;
    let exporter = BasicMp4Exporter::new(&ffmpeg, &ffprobe);
    let output = folder.join("held.mp4");
    let report = exporter.export_sequence(&project, sequence_id, &request(&output)?)?;
    assert!((report.duration.as_seconds_f64() - 4.0).abs() < 0.1);
    // The held clip plays source 0-2 s (red) but shows the blue frame at 3 s.
    for at in [0.1, 1.0, 1.9] {
        assert!(redness(&ffmpeg, &output, at)? < -100, "blue at {at}s");
    }
    for at in [2.1, 3.0, 3.9] {
        assert!(redness(&ffmpeg, &output, at)? > 100, "red at {at}s");
    }

    // A dissolve onto a held clip is refused rather than exported wrong.
    if let Some(sequence) = project.sequences.get_mut(&sequence_id) {
        sequence.transitions.push(Transition {
            id: prism_core::TransitionId::new(),
            kind: TransitionKind::Dissolve,
            outgoing_clip: held_id,
            incoming_clip: normal_id,
            duration: RationalTime::new(1, 2)?,
            alignment: TransitionAlignment::Centered,
        });
    }
    let refused =
        exporter.export_sequence(&project, sequence_id, &request(&folder.join("no.mp4"))?);
    assert!(
        matches!(refused, Err(ExportError::DissolveOnHeldClip)),
        "{refused:?}"
    );
    let _ = std::fs::remove_dir_all(&folder);
    Ok(())
}
