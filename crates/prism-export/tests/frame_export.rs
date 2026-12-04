//! Export Frame: one sequence frame as a PNG at the canvas size, composited
//! as video export renders it. Opt-in: needs `PRISM_FFMPEG` and `PRISM_FFPROBE`.

use prism_core::{ClipId, MediaAssetId, SequenceId, TrackId};
use prism_export::BasicMp4Exporter;
use prism_project::{
    Clip, ClipTransform, MediaAsset, Project, Sequence, SequenceCanvas, Track, TrackKind,
};
use prism_timeline::RationalTime;
use std::path::{Path, PathBuf};
use std::process::Command;

type TestResult<T = ()> = Result<T, Box<dyn std::error::Error>>;

fn solid(ffmpeg: &Path, folder: &Path, colour: &str) -> TestResult<PathBuf> {
    let path = folder.join(format!("{colour}.mp4"));
    let status = Command::new(ffmpeg)
        .args(["-v", "error", "-y", "-f", "lavfi", "-i"])
        .arg(format!("color=c={colour}:size=320x180:rate=30:duration=2"))
        .args(["-c:v", "libx264", "-pix_fmt", "yuv420p"])
        .arg(&path)
        .status()?;
    if !status.success() {
        return Err(format!("could not generate {colour}").into());
    }
    Ok(path)
}

/// The PNG's size and centre pixel.
fn inspect(ffmpeg: &Path, ffprobe: &Path, file: &Path) -> TestResult<((u32, u32), [u8; 3])> {
    let probe = Command::new(ffprobe)
        .args([
            "-v",
            "error",
            "-show_entries",
            "stream=codec_name,width,height",
            "-of",
            "csv=p=0",
        ])
        .arg(file)
        .output()?;
    let text = String::from_utf8(probe.stdout)?;
    let fields: Vec<&str> = text.trim().split(',').collect();
    if fields.first() != Some(&"png") {
        return Err(format!("not a PNG: {text}").into());
    }
    let size = (fields[1].parse()?, fields[2].parse()?);
    let pixel = Command::new(ffmpeg)
        .args(["-v", "error", "-i"])
        .arg(file)
        .args([
            "-vf", "crop=2:2", "-f", "rawvideo", "-pix_fmt", "rgb24", "-",
        ])
        .output()?;
    match pixel.stdout.get(..3) {
        Some([red, green, blue]) => Ok((size, [*red, *green, *blue])),
        _ => Err("no pixel".into()),
    }
}

/// A 320 × 180 sequence: 2 s of red, then 2 s of blue.
fn red_then_blue(ffmpeg: &Path, folder: &Path) -> TestResult<(Project, SequenceId)> {
    let (red, blue) = (
        solid(ffmpeg, folder, "red")?,
        solid(ffmpeg, folder, "blue")?,
    );
    let (red_id, blue_id, sequence_id) =
        (MediaAssetId::new(), MediaAssetId::new(), SequenceId::new());
    let mut project = Project::new("Frame");
    for (id, path) in [(red_id, &red), (blue_id, &blue)] {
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
    let clip = |media_id, start| Clip {
        speed: prism_project::NORMAL_SPEED,
        id: ClipId::new(),
        media_id,
        timeline_start: RationalTime::from_integer(start),
        source_start: RationalTime::ZERO,
        source_duration: RationalTime::from_integer(2),
        transform: ClipTransform::default(),
    };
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
                clips: vec![clip(red_id, 0), clip(blue_id, 2)],
                locked: false,
                visible: true,
                muted: false,
            }],
        },
    );
    project.validate()?;
    project.set_sequence_canvas(sequence_id, SequenceCanvas::new(320, 180)?)?;
    Ok((project, sequence_id))
}

#[test]
#[ignore = "requires PRISM_FFMPEG and PRISM_FFPROBE"]
fn exports_one_composited_frame_as_png() -> TestResult {
    let ffmpeg = PathBuf::from(std::env::var_os("PRISM_FFMPEG").ok_or("PRISM_FFMPEG is not set")?);
    let ffprobe =
        PathBuf::from(std::env::var_os("PRISM_FFPROBE").ok_or("PRISM_FFPROBE is not set")?);
    let folder = std::env::temp_dir().join(format!("prism-frame-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir(&folder)?;
    let (project, sequence_id) = red_then_blue(&ffmpeg, &folder)?;
    let exporter = BasicMp4Exporter::new(&ffmpeg, &ffprobe);
    let rate = RationalTime::new(30, 1)?;
    let (first, second) = (folder.join("at-1s.png"), folder.join("at-3s.png"));
    exporter.export_sequence_frame(
        &project,
        sequence_id,
        RationalTime::from_integer(1),
        rate,
        &first,
    )?;
    exporter.export_sequence_frame(
        &project,
        sequence_id,
        RationalTime::from_integer(3),
        rate,
        &second,
    )?;
    let (size, red_pixel) = inspect(&ffmpeg, &ffprobe, &first)?;
    assert_eq!(size, (320, 180), "the canvas size");
    assert!(
        red_pixel[0] > 200 && red_pixel[2] < 60,
        "red at 1 s: {red_pixel:?}"
    );
    let (_, blue_pixel) = inspect(&ffmpeg, &ffprobe, &second)?;
    assert!(
        blue_pixel[2] > 200 && blue_pixel[0] < 60,
        "blue at 3 s: {blue_pixel:?}"
    );
    // An existing file is not replaced, and times past the end are refused.
    assert!(
        exporter
            .export_sequence_frame(
                &project,
                sequence_id,
                RationalTime::from_integer(1),
                rate,
                &first
            )
            .is_err()
    );
    assert!(
        exporter
            .export_sequence_frame(
                &project,
                sequence_id,
                RationalTime::from_integer(9),
                rate,
                &folder.join("late.png")
            )
            .is_err()
    );
    std::fs::remove_dir_all(folder)?;
    Ok(())
}

#[test]
#[ignore = "requires PRISM_FFMPEG and PRISM_FFPROBE"]
fn exports_original_source_dimensions_and_uses_source_time() -> TestResult {
    let ffmpeg = PathBuf::from(std::env::var_os("PRISM_FFMPEG").ok_or("PRISM_FFMPEG is not set")?);
    let ffprobe =
        PathBuf::from(std::env::var_os("PRISM_FFPROBE").ok_or("PRISM_FFPROBE is not set")?);
    let folder = std::env::temp_dir().join(format!("prism-source-frame-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir(&folder)?;
    let source = folder.join("red then blue.mp4");
    let status = Command::new(&ffmpeg)
        .args(["-v", "error", "-f", "lavfi", "-i"])
        .arg("color=red:s=352x192:r=30:d=1[r];color=blue:s=352x192:r=30:d=1[b];[r][b]concat")
        .args(["-c:v", "libx264", "-pix_fmt", "yuv420p"])
        .arg(&source)
        .status()?;
    assert!(status.success());
    let exporter = BasicMp4Exporter::new(&ffmpeg, &ffprobe);
    let early = folder.join("early.png");
    let late = folder.join("late.png");
    exporter.export_source_frame(&source, RationalTime::new(1, 2)?, &early)?;
    exporter.export_source_frame(&source, RationalTime::new(3, 2)?, &late)?;
    let (size, red) = inspect(&ffmpeg, &ffprobe, &early)?;
    let (_, blue) = inspect(&ffmpeg, &ffprobe, &late)?;
    assert_eq!(size, (352, 192));
    assert!(red[0] > 200 && red[2] < 60);
    assert!(blue[2] > 200 && blue[0] < 60);
    assert!(
        exporter
            .export_source_frame(&source, RationalTime::ZERO, &early)
            .is_err()
    );
    let beyond = folder.join("beyond.png");
    assert!(
        exporter
            .export_source_frame(&source, RationalTime::from_integer(8), &beyond)
            .is_err()
    );
    assert!(!beyond.exists());
    std::fs::remove_dir_all(folder)?;
    Ok(())
}
