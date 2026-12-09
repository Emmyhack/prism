//! A Mask effect cuts the clip's transparency in export: the clip shows
//! inside the shape and the track beneath shows outside it, or the other
//! way round when inverted. Opt-in: needs `PRISM_FFMPEG` and `PRISM_FFPROBE`.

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

fn solid(ffmpeg: &Path, colour: &str, path: &Path) -> TestResult {
    let status = Command::new(ffmpeg)
        .args(["-v", "error", "-y", "-f", "lavfi", "-i"])
        .arg(format!("color=c={colour}:s=320x180:r=30:d=2"))
        .args(["-c:v", "libx264", "-pix_fmt", "yuv444p", "-qp", "0"])
        .arg(path)
        .status()?;
    if status.success() {
        Ok(())
    } else {
        Err("could not generate a source".into())
    }
}

/// The red, green and blue (0 to 255) at pixel (`x`, `y`) of the frame at
/// `seconds`.
fn pixel(ffmpeg: &Path, file: &Path, seconds: f64, x: usize, y: usize) -> TestResult<[u8; 3]> {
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
    let start = (y * 320 + x) * 3;
    let rgb = output
        .stdout
        .get(start..start + 3)
        .ok_or(format!("no frame at {seconds}s"))?;
    Ok([rgb[0], rgb[1], rgb[2]])
}

fn clip(media_id: MediaAssetId, start: i64) -> Clip {
    Clip {
        id: ClipId::new(),
        media_id,
        timeline_start: RationalTime::from_integer(start),
        source_start: RationalTime::ZERO,
        source_duration: RationalTime::from_integer(1),
        speed: NORMAL_SPEED,
        transform: ClipTransform::default(),
    }
}

fn track(clips: Vec<Clip>) -> Track {
    Track {
        id: TrackId::new(),
        kind: TrackKind::Video,
        clips,
        locked: false,
        visible: true,
        muted: false,
    }
}

/// Red on V1 for 2 s; blue on V2 masked to a centred ellipse for the first
/// second and to the same ellipse inverted for the second.
fn project(red: &Path, blue: &Path) -> TestResult<(Project, SequenceId)> {
    let (red_id, blue_id, sequence_id) =
        (MediaAssetId::new(), MediaAssetId::new(), SequenceId::new());
    let mut project = Project::new("Masks");
    for (id, path) in [(red_id, red), (blue_id, blue)] {
        project.media.insert(
            id,
            MediaAsset {
                id,
                source_path: path.to_string_lossy().into_owned(),
                proxy_path: None,
                proxy_source_fingerprint: None,
            },
        );
    }
    let mut base = clip(red_id, 0);
    base.source_duration = RationalTime::from_integer(2);
    let (inside, outside) = (clip(blue_id, 0), clip(blue_id, 1));
    for (id, invert) in [(inside.id, 0.0), (outside.id, 1.0)] {
        project.set_clip_effects(
            id,
            vec![VideoEffect::new(VideoEffectKind::Mask {
                center_x: 0.5,
                center_y: 0.5,
                width: 0.5,
                height: 0.5,
                roundness: 1.0,
                feather: 0.05,
                invert,
            })],
        );
    }
    project.sequences.insert(
        sequence_id,
        Sequence {
            id: sequence_id,
            name: "Main".to_owned(),
            markers: Vec::new(),
            transitions: Vec::new(),
            titles: Vec::new(),
            tracks: vec![track(vec![base]), track(vec![inside, outside])],
        },
    );
    project.validate()?;
    project.set_sequence_canvas(sequence_id, SequenceCanvas::new(320, 180)?)?;
    Ok((project, sequence_id))
}

fn is_red([red, green, blue]: [u8; 3]) -> bool {
    red > 200 && green < 50 && blue < 50
}

fn is_blue([red, green, blue]: [u8; 3]) -> bool {
    blue > 200 && red < 50 && green < 50
}

#[test]
#[ignore = "requires PRISM_FFMPEG and PRISM_FFPROBE"]
fn a_mask_shows_the_track_beneath_outside_its_shape() -> TestResult {
    let (ffmpeg, ffprobe) = (tool("PRISM_FFMPEG")?, tool("PRISM_FFPROBE")?);
    let folder = std::env::temp_dir().join(format!("prism-mask-{}", std::process::id()));
    std::fs::create_dir_all(&folder)?;
    let (red, blue) = (folder.join("red.mp4"), folder.join("blue.mp4"));
    solid(&ffmpeg, "red", &red)?;
    solid(&ffmpeg, "blue", &blue)?;
    let (project, sequence_id) = project(&red, &blue)?;
    let output = folder.join("masked.mp4");
    BasicMp4Exporter::new(&ffmpeg, &ffprobe).export_sequence_with_control(
        &project,
        sequence_id,
        &SequenceMp4ExportRequest {
            width: 320,
            height: 180,
            frame_rate: RationalTime::new(30, 1)?,
            video_bitrate_kbps: 4_000,
            audio_bitrate_kbps: 192,
            output: output.clone(),
        },
        None,
        |_| {},
    )?;
    // The ellipse is 160 x 90 around the centre (160, 90).
    let centre = pixel(&ffmpeg, &output, 0.5, 160, 90)?;
    let corner = pixel(&ffmpeg, &output, 0.5, 10, 10)?;
    let beside = pixel(&ffmpeg, &output, 0.5, 60, 90)?;
    assert!(
        is_blue(centre),
        "inside the mask the clip shows: {centre:?}"
    );
    assert!(
        is_red(corner),
        "outside it the track beneath shows: {corner:?}"
    );
    assert!(is_red(beside), "just outside the ellipse: {beside:?}");
    let centre = pixel(&ffmpeg, &output, 1.5, 160, 90)?;
    let corner = pixel(&ffmpeg, &output, 1.5, 10, 10)?;
    assert!(is_red(centre), "inverted, the inside is clear: {centre:?}");
    assert!(
        is_blue(corner),
        "inverted, the outside shows the clip: {corner:?}"
    );
    let _ = std::fs::remove_dir_all(&folder);
    Ok(())
}
