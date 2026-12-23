//! Dip to Black and Dip to White reach exported pixels along the curve
//! Program preview draws (`docs/QUESTIONS.md`, "Dip transitions"). Opt-in:
//! needs `PRISM_FFMPEG` and `PRISM_FFPROBE`.

use prism_core::{ClipId, MediaAssetId, SequenceId, TrackId, TransitionId};
use prism_export::{BasicMp4Exporter, SequenceMp4ExportRequest};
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

/// The mean green value of the centre of frame `index`.
fn level(ffmpeg: &Path, file: &Path, index: u32) -> TestResult<f64> {
    let output = Command::new(ffmpeg)
        .args(["-v", "error", "-i"])
        .arg(file)
        .args([
            "-vf",
            &format!("select=eq(n\\,{index}),crop=160:90:80:45,format=rgb24"),
        ])
        .args(["-frames:v", "1", "-f", "rawvideo", "-"])
        .output()?;
    if output.stdout.len() != 160 * 90 * 3 {
        return Err(format!("no frame {index}").into());
    }
    let sum: f64 = output
        .stdout
        .chunks_exact(3)
        .map(|pixel| f64::from(pixel[1]))
        .sum();
    Ok(sum / (160.0 * 90.0))
}

/// Two 1 s clips of a 3 s grey source, each with a second of spare media
/// on the far side of the cut, joined by a 0.6 s centred `kind`.
fn project(media: &Path, kind: TransitionKind) -> (Project, SequenceId) {
    let (media_id, sequence_id) = (MediaAssetId::new(), SequenceId::new());
    let mut project = Project::new("Dips");
    project.media.insert(
        media_id,
        MediaAsset {
            id: media_id,
            source_path: media.to_string_lossy().into_owned(),
            proxy_path: None,
            proxy_source_fingerprint: None,
        },
    );
    let clip = |start: i64, source: i64| Clip {
        id: ClipId::new(),
        media_id,
        timeline_start: RationalTime::from_integer(start),
        source_start: RationalTime::from_integer(source),
        source_duration: RationalTime::from_integer(1),
        speed: NORMAL_SPEED,
        transform: ClipTransform::default(),
    };
    let (outgoing, incoming) = (clip(0, 0), clip(1, 2));
    let transition = Transition {
        id: TransitionId::new(),
        outgoing_clip: outgoing.id,
        incoming_clip: incoming.id,
        duration: RationalTime::new(3, 5).unwrap_or(RationalTime::ZERO),
        alignment: TransitionAlignment::Centered,
        kind,
    };
    project.sequences.insert(
        sequence_id,
        Sequence {
            id: sequence_id,
            name: "Main".to_owned(),
            markers: Vec::new(),
            transitions: vec![transition],
            titles: Vec::new(),
            tracks: vec![Track {
                id: TrackId::new(),
                kind: TrackKind::Video,
                clips: vec![outgoing, incoming],
                locked: false,
                visible: true,
                muted: false,
            }],
        },
    );
    (project, sequence_id)
}

#[test]
#[ignore = "requires PRISM_FFMPEG and PRISM_FFPROBE"]
fn dips_pass_through_black_and_white_as_preview_draws_them() -> TestResult {
    let (ffmpeg, ffprobe) = (tool("PRISM_FFMPEG")?, tool("PRISM_FFPROBE")?);
    let folder = std::env::temp_dir().join(format!("prism-dips-{}", std::process::id()));
    std::fs::create_dir_all(&folder)?;
    let media = folder.join("grey.mp4");
    let status = Command::new(&ffmpeg)
        .args(["-v", "error", "-y", "-f", "lavfi", "-i"])
        .arg("color=c=0x808080:s=320x180:r=30:d=3")
        .args(["-c:v", "libx264", "-pix_fmt", "yuv420p"])
        .arg(&media)
        .status()?;
    if !status.success() {
        return Err("could not generate the source".into());
    }
    let grey = 128.0_f32;
    // At 30 fps the window is frames 21 to 39: frame 21 starts it, frame 22
    // is 1/18 through, frame 30 halfway and frame 45 past it.
    for (kind, colour) in [
        (TransitionKind::Dissolve, 0.0_f32),
        (TransitionKind::DipToBlack, 0.0),
        (TransitionKind::DipToWhite, 255.0),
    ] {
        let (mut project, sequence_id) = project(&media, kind);
        project.set_sequence_canvas(sequence_id, SequenceCanvas::new(320, 180)?)?;
        project.validate()?;
        let output = folder.join(format!("{}.mp4", kind.name()));
        let request = SequenceMp4ExportRequest {
            width: 320,
            height: 180,
            frame_rate: RationalTime::new(30, 1)?,
            video_bitrate_kbps: 2_000,
            audio_bitrate_kbps: 192,
            output: output.clone(),
        };
        BasicMp4Exporter::new(&ffmpeg, &ffprobe).export_sequence(
            &project,
            sequence_id,
            &request,
        )?;
        for index in [21_u16, 22, 24, 30, 36, 45] {
            let progress = (f32::from(index) - 21.0).min(18.0) / 18.0;
            let [from, to, through] = kind.video_weights(progress);
            let expected = f64::from((from + to) * grey + through * colour);
            let found = level(&ffmpeg, &output, u32::from(index))?;
            assert!(
                (found - expected).abs() < 6.0,
                "{} at frame {index}: expected {expected:.1}, found {found:.1}",
                kind.name()
            );
        }
    }
    let _ = std::fs::remove_dir_all(&folder);
    Ok(())
}
