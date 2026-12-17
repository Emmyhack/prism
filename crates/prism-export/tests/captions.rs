//! Captions burn into the picture only while they are on screen, and the
//! sidecar `.srt` holds their text and timing. Opt-in: needs `PRISM_FFMPEG`
//! and `PRISM_FFPROBE`.

use prism_core::{CaptionId, ClipId, MediaAssetId, SequenceId, TrackId};
use prism_export::{
    BasicMp4Exporter, CaptionExport, CaptionSidecar, ExportError, SequenceMp4ExportRequest,
    sidecar_path,
};
use prism_project::{
    Caption, Clip, ClipTransform, MediaAsset, NORMAL_SPEED, Project, Sequence, SequenceCanvas,
    Track, TrackKind,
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

/// Brightest pixel of the bottom strip where captions sit, at `seconds`.
fn bottom_strip(ffmpeg: &Path, file: &Path, seconds: f64) -> TestResult<f64> {
    let output = Command::new(ffmpeg)
        .args(["-v", "error", "-ss", &format!("{seconds}"), "-i"])
        .arg(file)
        .args(["-frames:v", "1", "-vf", "crop=iw:30:0:ih*0.78,format=gray"])
        .args(["-f", "rawvideo", "-"])
        .output()?;
    if output.stdout.is_empty() {
        return Err(format!("no frame at {seconds}s").into());
    }
    Ok(output.stdout.iter().copied().max().map_or(0.0, f64::from))
}

fn project(media: &Path) -> TestResult<(Project, SequenceId)> {
    let (media_id, sequence_id) = (MediaAssetId::new(), SequenceId::new());
    let mut project = Project::new("Captions");
    project.media.insert(
        media_id,
        MediaAsset {
            id: media_id,
            source_path: media.to_string_lossy().into_owned(),
            proxy_path: None,
            proxy_source_fingerprint: None,
        },
    );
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
                clips: vec![Clip {
                    id: ClipId::new(),
                    media_id,
                    timeline_start: RationalTime::ZERO,
                    source_start: RationalTime::ZERO,
                    source_duration: RationalTime::from_integer(3),
                    speed: NORMAL_SPEED,
                    transform: ClipTransform::default(),
                }],
                locked: false,
                visible: true,
                muted: false,
            }],
        },
    );
    project.set_captions(
        sequence_id,
        vec![Caption {
            id: CaptionId::new(),
            start: RationalTime::from_integer(1),
            duration: RationalTime::from_integer(1),
            text: "Hello there".to_owned(),
            words: Vec::new(),
        }],
    );
    project.validate()?;
    project.set_sequence_canvas(sequence_id, SequenceCanvas::new(320, 180)?)?;
    Ok((project, sequence_id))
}

#[test]
#[ignore = "requires PRISM_FFMPEG and PRISM_FFPROBE"]
fn captions_burn_in_while_on_screen_and_write_a_sidecar() -> TestResult {
    let (ffmpeg, ffprobe) = (tool("PRISM_FFMPEG")?, tool("PRISM_FFPROBE")?);
    let folder = std::env::temp_dir().join(format!("prism-captions-{}", std::process::id()));
    std::fs::create_dir_all(&folder)?;
    let media = folder.join("blue.mp4");
    let status = Command::new(&ffmpeg)
        .args([
            "-v",
            "error",
            "-y",
            "-f",
            "lavfi",
            "-i",
            "color=c=blue:s=320x180:r=30:d=3",
        ])
        .args(["-c:v", "libx264", "-pix_fmt", "yuv420p"])
        .arg(&media)
        .status()?;
    if !status.success() {
        return Err("could not generate the source".into());
    }
    let (project, sequence_id) = project(&media)?;
    let output = folder.join("captioned.mp4");
    let request = SequenceMp4ExportRequest {
        width: 320,
        height: 180,
        frame_rate: RationalTime::new(30, 1)?,
        video_bitrate_kbps: 1_000,
        audio_bitrate_kbps: 192,
        output: output.clone(),
    };
    let both = CaptionExport {
        burn_in: true,
        sidecar: true,
        ..CaptionExport::default()
    };
    let exporter = BasicMp4Exporter::new(&ffmpeg, &ffprobe);
    exporter.export_sequence_with_captions(&project, sequence_id, &request, both, None, |_| {})?;

    // The caption's white text shows only from 1 s to 2 s; dark blue
    // otherwise.
    let (before, during, after) = (
        bottom_strip(&ffmpeg, &output, 0.5)?,
        bottom_strip(&ffmpeg, &output, 1.5)?,
        bottom_strip(&ffmpeg, &output, 2.5)?,
    );
    assert!(during > 200.0, "white text while shown: {during}");
    assert!(
        before < 80.0 && after < 80.0,
        "no caption outside it: {before} {after}"
    );
    assert_eq!(
        std::fs::read_to_string(sidecar_path(&output, CaptionSidecar::Srt))?,
        "1\n00:00:01,000 --> 00:00:02,000\nHello there\n\n"
    );

    // An existing sidecar is never replaced: refused before any work.
    let again = SequenceMp4ExportRequest {
        output: folder.join("captioned.mov"),
        ..request
    };
    std::fs::write(sidecar_path(&again.output, CaptionSidecar::Srt), "keep me")?;
    let refused =
        exporter.export_sequence_with_captions(&project, sequence_id, &again, both, None, |_| {});
    assert!(
        matches!(refused, Err(ExportError::SidecarExists(_))),
        "{refused:?}"
    );
    assert!(!again.output.exists());
    assert_eq!(
        std::fs::read_to_string(sidecar_path(&again.output, CaptionSidecar::Srt))?,
        "keep me"
    );
    let _ = std::fs::remove_dir_all(&folder);
    Ok(())
}
