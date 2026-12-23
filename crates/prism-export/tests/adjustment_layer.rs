//! Adjustment layers (`docs/QUESTIONS.md`, "Adjustment layers") in a real
//! export: an adjustment clip on V2 with Black & White turns the red V1
//! clip grey during its span only, at half opacity half way, and leaves the
//! title-free V3 clip above it untouched. Opt-in: needs `PRISM_FFMPEG` and
//! `PRISM_FFPROBE`.

use prism_commands::{Command, CommandEngine};
use prism_core::{ClipId, MediaAssetId, SequenceId, TrackId};
use prism_export::{BasicMp4Exporter, SequenceMp4ExportRequest};
use prism_project::{
    ClipTransform, Project, SequenceCanvas, TrackKind, VideoEffect, VideoEffectKind,
};
use prism_timeline::RationalTime;
use std::path::{Path, PathBuf};
use std::process::Command as Process;

type TestResult<T = ()> = Result<T, Box<dyn std::error::Error>>;

fn tool(name: &str) -> TestResult<PathBuf> {
    Ok(PathBuf::from(
        std::env::var_os(name).ok_or(format!("{name} is not set"))?,
    ))
}

fn solid(ffmpeg: &Path, colour: &str, size: &str, path: &Path) -> TestResult {
    let status = Process::new(ffmpeg)
        .args(["-v", "error", "-y", "-f", "lavfi", "-i"])
        .arg(format!("color=c={colour}:s={size}:r=30:d=4"))
        .args(["-c:v", "libx264", "-pix_fmt", "yuv444p", "-qp", "0"])
        .arg(path)
        .status()?;
    if status.success() {
        Ok(())
    } else {
        Err("could not generate a source".into())
    }
}

fn pixel(ffmpeg: &Path, file: &Path, seconds: f64, x: usize, y: usize) -> TestResult<[u8; 3]> {
    let output = Process::new(ffmpeg)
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

/// Red on V1 for 4 s; an adjustment layer with Black & White on V2 from 1 s
/// to 3 s, fully opaque until 2 s then at half opacity; a quarter-size blue
/// clip on V3 in the middle throughout.
fn project(red: &Path, blue: &Path) -> TestResult<(Project, SequenceId)> {
    let mut project = Project::new("Adjust");
    let (red_id, blue_id, layer) = (
        MediaAssetId::new(),
        MediaAssetId::new(),
        MediaAssetId::new(),
    );
    let sequence_id = SequenceId::new();
    let tracks = [TrackId::new(), TrackId::new(), TrackId::new()];
    let (full, half, corner) = (ClipId::new(), ClipId::new(), ClipId::new());
    let mut commands = vec![
        Command::ImportMedia {
            id: red_id,
            source_path: red.to_string_lossy().into_owned(),
        },
        Command::ImportMedia {
            id: blue_id,
            source_path: blue.to_string_lossy().into_owned(),
        },
        Command::AddAdjustmentLayer { id: layer },
        Command::CreateSequence {
            id: sequence_id,
            name: "Main".to_owned(),
        },
    ];
    for id in tracks {
        commands.push(Command::CreateTrack {
            sequence_id,
            id,
            kind: TrackKind::Video,
        });
    }
    let insert = |track_id, id, media_id, start: i64, length: i64| Command::InsertClip {
        sequence_id,
        track_id,
        id,
        media_id,
        timeline_start: RationalTime::from_integer(start),
        source_start: RationalTime::ZERO,
        source_duration: RationalTime::from_integer(length),
    };
    commands.extend([
        insert(tracks[0], ClipId::new(), red_id, 0, 4),
        insert(tracks[1], full, layer, 1, 1),
        insert(tracks[1], half, layer, 2, 1),
        insert(tracks[2], corner, blue_id, 0, 4),
    ]);
    for clip_id in [full, half] {
        commands.push(Command::SetClipEffects {
            sequence_id,
            track_id: tracks[1],
            clip_id,
            effects: vec![VideoEffect::new(VideoEffectKind::BlackAndWhite)],
        });
    }
    commands.push(Command::SetClipTransform {
        sequence_id,
        track_id: tracks[2],
        clip_id: corner,
        transform: ClipTransform {
            scale_x: 0.25,
            scale_y: 0.25,
            ..ClipTransform::default()
        },
    });
    commands.push(Command::SetClipTransform {
        sequence_id,
        track_id: tracks[1],
        clip_id: half,
        transform: ClipTransform {
            opacity: 0.5,
            ..ClipTransform::default()
        },
    });
    CommandEngine::execute_transaction(&mut project, "Build", commands)?;
    project.set_sequence_canvas(sequence_id, SequenceCanvas::new(320, 180)?)?;
    Ok((project, sequence_id))
}

#[test]
#[ignore = "requires PRISM_FFMPEG and PRISM_FFPROBE"]
fn an_adjustment_layer_changes_the_tracks_beneath_during_its_span() -> TestResult {
    let (ffmpeg, ffprobe) = (tool("PRISM_FFMPEG")?, tool("PRISM_FFPROBE")?);
    let folder = std::env::temp_dir().join(format!("prism-adjustment-{}", std::process::id()));
    std::fs::create_dir_all(&folder)?;
    let (red, blue) = (folder.join("red.mp4"), folder.join("blue.mp4"));
    solid(&ffmpeg, "red", "320x180", &red)?;
    solid(&ffmpeg, "blue", "64x36", &blue)?;
    let (project, sequence_id) = project(&red, &blue)?;
    let output = folder.join("adjusted.mp4");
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
    let grey = |[red, green, blue]: [u8; 3]| red.abs_diff(green) < 12 && green.abs_diff(blue) < 12;
    let below = |seconds| pixel(&ffmpeg, &output, seconds, 40, 40);
    let above = |seconds| pixel(&ffmpeg, &output, seconds, 160, 90);
    let (before, during, faded, after) = (below(0.5)?, below(1.5)?, below(2.5)?, below(3.5)?);
    let red = |[r, g, b]: [u8; 3]| r > 200 && g < 50 && b < 50;
    assert!(
        red(before) && red(after),
        "outside its span V1 is red: {before:?} {after:?}"
    );
    assert!(grey(during), "during it V1 turns grey: {during:?}");
    // Half opacity: half way between red and its grey.
    assert!(
        !grey(faded) && !red(faded) && faded[0] > during[0],
        "at half opacity V1 is half grey: {faded:?}"
    );
    let blue = above(1.5)?;
    assert!(
        blue[2] > 200 && blue[0] < 50,
        "the track above keeps its colour: {blue:?}"
    );
    // A still frame is filtered too.
    let still = folder.join("still.png");
    BasicMp4Exporter::new(&ffmpeg, &ffprobe).export_sequence_frame(
        &project,
        sequence_id,
        RationalTime::new(3, 2)?,
        RationalTime::new(30, 1)?,
        &still,
    )?;
    let frame = pixel(&ffmpeg, &still, 0.0, 40, 40)?;
    assert!(grey(frame), "the still frame is grey under it: {frame:?}");
    // One track alone cannot show what lies beneath a layer.
    let track = project.sequences[&sequence_id].tracks[0].id;
    assert!(matches!(
        prism_export::plan_single_video_track(&project, sequence_id, track),
        Err(prism_export::ExportError::AdjustmentLayerNotExported(_))
    ));
    std::fs::remove_dir_all(&folder)?;
    Ok(())
}
