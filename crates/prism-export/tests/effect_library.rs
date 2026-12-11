//! Every effect added to widen the library (`docs/QUESTIONS.md`, "Effect
//! library") runs in a real export and visibly changes the picture. Opt-in:
//! needs `PRISM_FFMPEG` and `PRISM_FFPROBE`.

use prism_core::{ClipId, MediaAssetId, SequenceId, TrackId};
use prism_export::{BasicMp4Exporter, SequenceMp4ExportRequest};
use prism_project::{
    Clip, ClipTransform, MediaAsset, NORMAL_SPEED, Project, Sequence, SequenceCanvas, Track,
    TrackKind, VideoEffect, VideoEffectKind,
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

/// The whole frame at `seconds` as RGB bytes.
fn frame(ffmpeg: &Path, file: &Path, seconds: f64) -> TestResult<Vec<u8>> {
    let output = Command::new(ffmpeg)
        .args(["-v", "error", "-ss", &format!("{seconds}"), "-i"])
        .arg(file)
        .args([
            "-frames:v",
            "1",
            "-vf",
            "format=rgb24",
            "-f",
            "rawvideo",
            "-",
        ])
        .output()?;
    if output.stdout.len() != 320 * 180 * 3 {
        return Err(format!("no frame at {seconds}s").into());
    }
    Ok(output.stdout)
}

/// Mean absolute difference per byte.
fn difference(first: &[u8], second: &[u8]) -> f64 {
    let total: f64 = first
        .iter()
        .zip(second)
        .map(|(a, b)| (f64::from(*a) - f64::from(*b)).abs())
        .sum();
    #[allow(clippy::cast_precision_loss)]
    let count = first.len() as f64;
    total / count
}

/// The new effects, each with settings that should show.
fn effects() -> Vec<VideoEffectKind> {
    vec![
        VideoEffectKind::Invert { amount: 1.0 },
        VideoEffectKind::Posterize { levels: 3.0 },
        VideoEffectKind::Mosaic { size: 24.0 },
        VideoEffectKind::DirectionalBlur {
            angle: 30.0,
            length: 30.0,
        },
        VideoEffectKind::Tint {
            black: [0.1, 0.0, 0.3],
            white: [1.0, 0.9, 0.5],
            amount: 1.0,
        },
        VideoEffectKind::Flip {
            horizontal: 1.0,
            vertical: 0.0,
        },
        VideoEffectKind::Crop {
            left: 0.25,
            top: 0.1,
            right: 0.25,
            bottom: 0.1,
        },
        VideoEffectKind::FindEdges,
        VideoEffectKind::Emboss,
        VideoEffectKind::LensDistortion { curvature: 0.6 },
        VideoEffectKind::Gamma { gamma: 2.5 },
        VideoEffectKind::CornerPin {
            corners: [0.2, 0.1, 0.9, 0.0, 0.0, 1.0, 0.7, 0.8],
        },
        VideoEffectKind::Vibrance { amount: -2.0 },
        VideoEffectKind::ChromaticAberration { amount: 12.0 },
    ]
}

/// One second of the same source with no effect, then one second per
/// effect in [`effects`].
fn project(media: &Path) -> TestResult<(Project, SequenceId)> {
    let (media_id, sequence_id) = (MediaAssetId::new(), SequenceId::new());
    let mut project = Project::new("Effect library");
    project.media.insert(
        media_id,
        MediaAsset {
            id: media_id,
            source_path: media.to_string_lossy().into_owned(),
            proxy_path: None,
            proxy_source_fingerprint: None,
        },
    );
    let kinds = effects();
    let mut clips = Vec::new();
    for index in 0..=kinds.len() {
        clips.push(Clip {
            id: ClipId::new(),
            media_id,
            timeline_start: RationalTime::from_integer(i64::try_from(index)?),
            source_start: RationalTime::ZERO,
            source_duration: RationalTime::from_integer(1),
            speed: NORMAL_SPEED,
            transform: ClipTransform::default(),
        });
    }
    for (clip, kind) in clips.iter().skip(1).zip(&kinds) {
        assert!(kind.is_valid(), "{kind:?}");
        project.set_clip_effects(clip.id, vec![VideoEffect::new(*kind)]);
    }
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
                clips,
                locked: false,
                visible: true,
                muted: false,
            }],
        },
    );
    project.set_sequence_canvas(sequence_id, SequenceCanvas::new(320, 180)?)?;
    project.validate()?;
    Ok((project, sequence_id))
}

#[test]
#[ignore = "requires PRISM_FFMPEG and PRISM_FFPROBE"]
fn every_new_effect_changes_the_exported_picture() -> TestResult {
    let (ffmpeg, ffprobe) = (tool("PRISM_FFMPEG")?, tool("PRISM_FFPROBE")?);
    let folder = std::env::temp_dir().join(format!("prism-library-{}", std::process::id()));
    std::fs::create_dir_all(&folder)?;
    let media = folder.join("source.mp4");
    let status = Command::new(&ffmpeg)
        .args(["-v", "error", "-y", "-f", "lavfi", "-i"])
        .arg("testsrc2=s=320x180:r=30:d=1")
        .args(["-c:v", "libx264", "-pix_fmt", "yuv420p", "-qp", "0"])
        .arg(&media)
        .status()?;
    if !status.success() {
        return Err("could not generate the source".into());
    }
    let (project, sequence_id) = project(&media)?;
    let output = folder.join("library.mp4");
    let request = SequenceMp4ExportRequest {
        width: 320,
        height: 180,
        frame_rate: RationalTime::new(30, 1)?,
        video_bitrate_kbps: 8_000,
        audio_bitrate_kbps: 192,
        output: output.clone(),
    };
    BasicMp4Exporter::new(&ffmpeg, &ffprobe).export_sequence_with_control(
        &project,
        sequence_id,
        &request,
        None,
        |_| {},
    )?;
    // testsrc2 moves, so compare each effect's frame with the plain frame
    // at the same source time.
    let plain = frame(&ffmpeg, &output, 0.5)?;
    for (index, kind) in effects().iter().enumerate() {
        #[allow(clippy::cast_precision_loss)]
        let seconds = index as f64 + 1.5;
        let changed = difference(&plain, &frame(&ffmpeg, &output, seconds)?);
        assert!(changed > 2.0, "{} changed only {changed:.2}", kind.name());
    }
    std::fs::remove_dir_all(&folder)?;
    Ok(())
}
