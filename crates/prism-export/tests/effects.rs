//! Video effects reach exported pixels, in both the plain and the transformed
//! clip paths, and a bypassed effect changes nothing. Opt-in: needs
//! `PRISM_FFMPEG` and `PRISM_FFPROBE`.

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

/// Mean colourfulness (|R-G| + |G-B|) and mean horizontal edge energy
/// ((pixel - right neighbour)^2, green) of the frame centre at `seconds`.
fn measure(ffmpeg: &Path, file: &Path, seconds: f64) -> TestResult<(f64, f64)> {
    let output = Command::new(ffmpeg)
        .args(["-v", "error", "-ss", &format!("{seconds}"), "-i"])
        .arg(file)
        .args(["-frames:v", "1", "-vf", "crop=160:90:80:45,format=rgb24"])
        .args(["-f", "rawvideo", "-"])
        .output()?;
    let pixels = output.stdout;
    if pixels.len() != 160 * 90 * 3 {
        return Err(format!("no frame at {seconds}s").into());
    }
    let mut colour = 0.0;
    let mut detail = 0.0;
    for row in pixels.chunks_exact(160 * 3) {
        for (index, pixel) in row.chunks_exact(3).enumerate() {
            let [red, green, blue] = [pixel[0], pixel[1], pixel[2]].map(f64::from);
            colour += (red - green).abs() + (green - blue).abs();
            if let Some(next) = row.get((index + 1) * 3..(index + 2) * 3) {
                detail += (f64::from(next[1]) - green).powi(2);
            }
        }
    }
    let count = 160.0 * 90.0;
    Ok((colour / count, detail / count))
}

fn clip(media_id: MediaAssetId, start: i64, transform: ClipTransform) -> Clip {
    Clip {
        id: ClipId::new(),
        media_id,
        timeline_start: RationalTime::from_integer(start),
        source_start: RationalTime::ZERO,
        source_duration: RationalTime::from_integer(1),
        speed: NORMAL_SPEED,
        transform,
    }
}

/// Four 1 s clips of the same colourful source: none, Black & White,
/// a bypassed Black & White, and a blur on a transformed clip.
fn project(media: &Path) -> TestResult<(Project, SequenceId)> {
    let (media_id, sequence_id) = (MediaAssetId::new(), SequenceId::new());
    let mut project = Project::new("Effects");
    project.media.insert(
        media_id,
        MediaAsset {
            id: media_id,
            source_path: media.to_string_lossy().into_owned(),
            proxy_path: None,
            proxy_source_fingerprint: None,
        },
    );
    let moved = ClipTransform {
        position_x: 1.0,
        ..ClipTransform::default()
    };
    let clips = vec![
        clip(media_id, 0, ClipTransform::default()),
        clip(media_id, 1, ClipTransform::default()),
        clip(media_id, 2, ClipTransform::default()),
        clip(media_id, 3, moved),
    ];
    let ids: Vec<ClipId> = clips.iter().map(|clip| clip.id).collect();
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
    project.set_clip_effects(
        ids[1],
        vec![VideoEffect::new(VideoEffectKind::BlackAndWhite)],
    );
    project.set_clip_effects(
        ids[2],
        vec![VideoEffect {
            enabled: false,
            kind: VideoEffectKind::BlackAndWhite,
        }],
    );
    project.set_clip_effects(
        ids[3],
        vec![VideoEffect::new(VideoEffectKind::GaussianBlur {
            radius: 20.0,
        })],
    );
    project.validate()?;
    project.set_sequence_canvas(sequence_id, SequenceCanvas::new(320, 180)?)?;
    Ok((project, sequence_id))
}

#[test]
#[ignore = "requires PRISM_FFMPEG and PRISM_FFPROBE"]
fn effects_change_exported_pixels_and_bypassed_ones_do_not() -> TestResult {
    let (ffmpeg, ffprobe) = (tool("PRISM_FFMPEG")?, tool("PRISM_FFPROBE")?);
    let folder = std::env::temp_dir().join(format!("prism-effects-{}", std::process::id()));
    std::fs::create_dir_all(&folder)?;
    let media = folder.join("bars.mp4");
    let status = Command::new(&ffmpeg)
        .args(["-v", "error", "-y", "-f", "lavfi", "-i"])
        .arg("testsrc2=s=320x180:r=30:d=1")
        .args(["-c:v", "libx264", "-pix_fmt", "yuv420p"])
        .arg(&media)
        .status()?;
    if !status.success() {
        return Err("could not generate the source".into());
    }
    let (project, sequence_id) = project(&media)?;
    let output = folder.join("effects.mp4");
    let request = SequenceMp4ExportRequest {
        width: 320,
        height: 180,
        frame_rate: RationalTime::new(30, 1)?,
        video_bitrate_kbps: 2_000,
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

    let plain = measure(&ffmpeg, &output, 0.5)?;
    let grey = measure(&ffmpeg, &output, 1.5)?;
    let bypassed = measure(&ffmpeg, &output, 2.5)?;
    let blurred = measure(&ffmpeg, &output, 3.5)?;
    assert!(plain.0 > 40.0, "the source is colourful: {plain:?}");
    assert!(grey.0 < 6.0, "Black & White removes colour: {grey:?}");
    assert!(
        (bypassed.0 - plain.0).abs() < plain.0 * 0.1,
        "a bypassed effect changes nothing: {bypassed:?} vs {plain:?}"
    );
    assert!(
        blurred.1 < plain.1 * 0.3,
        "the blur softens detail on a transformed clip: {blurred:?} vs {plain:?}"
    );
    let _ = std::fs::remove_dir_all(&folder);
    Ok(())
}
