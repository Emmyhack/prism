//! Masks that limit an effect (`docs/QUESTIONS.md`, "Masks that limit an
//! effect") reach exported pixels: Black & White limited to the left half
//! greys only the left half; two limiting masks combine; a mask that does
//! not limit still cuts the clip. Opt-in: needs `PRISM_FFMPEG` and
//! `PRISM_FFPROBE`.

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

/// A hard-edged rectangle mask covering `[left, right]` of the width and
/// `[top, bottom]` of the height.
fn rectangle(left: f32, right: f32, top: f32, bottom: f32, limits_next: bool) -> VideoEffect {
    VideoEffect {
        enabled: true,
        kind: VideoEffectKind::Mask {
            center_x: f32::midpoint(left, right),
            center_y: f32::midpoint(top, bottom),
            width: right - left,
            height: bottom - top,
            roundness: 0.0,
            feather: 0.0,
            invert: 0.0,
        },
        limits_next,
    }
}

fn grey() -> VideoEffect {
    VideoEffect::new(VideoEffectKind::BlackAndWhite)
}

/// Three 1 s clips of a colourful source, each with a stack.
fn project(media: &Path) -> TestResult<(Project, SequenceId)> {
    let (media_id, sequence_id) = (MediaAssetId::new(), SequenceId::new());
    let mut project = Project::new("Effect masks");
    project.media.insert(
        media_id,
        MediaAsset {
            id: media_id,
            source_path: media.to_string_lossy().into_owned(),
            proxy_path: None,
            proxy_source_fingerprint: None,
        },
    );
    let clips: Vec<Clip> = (0..3)
        .map(|start| Clip {
            id: ClipId::new(),
            media_id,
            timeline_start: RationalTime::from_integer(start),
            source_start: RationalTime::ZERO,
            source_duration: RationalTime::from_integer(1),
            speed: NORMAL_SPEED,
            transform: ClipTransform::default(),
        })
        .collect();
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
    // Left half limits Black & White.
    project.set_clip_effects(ids[0], vec![rectangle(0.0, 0.5, 0.0, 1.0, true), grey()]);
    // Left half and the top right quarter, together.
    project.set_clip_effects(
        ids[1],
        vec![
            rectangle(0.0, 0.5, 0.0, 1.0, true),
            rectangle(0.5, 1.0, 0.0, 0.5, true),
            grey(),
        ],
    );
    // An ordinary mask: the clip shows only in the left half.
    project.set_clip_effects(ids[2], vec![rectangle(0.0, 0.5, 0.0, 1.0, false)]);
    project.validate()?;
    project.set_sequence_canvas(sequence_id, SequenceCanvas::new(320, 180)?)?;
    Ok((project, sequence_id))
}

/// Mean colourfulness (|R-G| + |G-B|) and brightness of a 60 × 40 patch
/// at (`x`, `y`) of the frame at `seconds`.
fn patch(ffmpeg: &Path, file: &Path, seconds: f64, x: u32, y: u32) -> TestResult<(f64, f64)> {
    let output = Command::new(ffmpeg)
        .args(["-v", "error", "-ss", &format!("{seconds}"), "-i"])
        .arg(file)
        .args([
            "-frames:v",
            "1",
            "-vf",
            &format!("crop=60:40:{x}:{y},format=rgb24"),
        ])
        .args(["-f", "rawvideo", "-"])
        .output()?;
    let pixels = output.stdout;
    if pixels.len() != 60 * 40 * 3 {
        return Err(format!("no frame at {seconds}s").into());
    }
    let (mut colour, mut light) = (0.0, 0.0);
    for pixel in pixels.chunks_exact(3) {
        let [red, green, blue] = [pixel[0], pixel[1], pixel[2]].map(f64::from);
        colour += (red - green).abs() + (green - blue).abs();
        light += (red + green + blue) / 3.0;
    }
    let count = 60.0 * 40.0;
    Ok((colour / count, light / count))
}

#[test]
#[ignore = "requires PRISM_FFMPEG and PRISM_FFPROBE"]
fn a_mask_limits_its_effect_to_its_inside() -> TestResult {
    let (ffmpeg, ffprobe) = (tool("PRISM_FFMPEG")?, tool("PRISM_FFPROBE")?);
    let folder = std::env::temp_dir().join(format!("prism-effect-masks-{}", std::process::id()));
    std::fs::create_dir_all(&folder)?;
    let media = folder.join("bars.mp4");
    // Still colour bars, so every frame and patch is colourful.
    let status = Command::new(&ffmpeg)
        .args(["-v", "error", "-y", "-f", "lavfi", "-i"])
        .arg("smptehdbars=s=320x180:r=30:d=1")
        .args(["-c:v", "libx264", "-pix_fmt", "yuv420p"])
        .arg(&media)
        .status()?;
    if !status.success() {
        return Err("could not generate the source".into());
    }
    let (project, sequence_id) = project(&media)?;
    let output = folder.join("masks.mp4");
    let request = SequenceMp4ExportRequest {
        width: 320,
        height: 180,
        frame_rate: RationalTime::new(30, 1)?,
        video_bitrate_kbps: 4_000,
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
    // Patches clear of the mask edges: left (40, 20), top right (220, 20)
    // and lower right (230, 95), in the bars' colourful middle band (their
    // bottom rows are partly grey).
    let (left, top_right, lower_right) = ((40, 20), (220, 20), (230, 95));
    let at = |seconds: f64, (x, y): (u32, u32)| patch(&ffmpeg, &output, seconds, x, y);

    let (left_colour, _) = at(0.5, left)?;
    let (right_colour, _) = at(0.5, top_right)?;
    assert!(left_colour < 8.0, "greyed inside the mask: {left_colour}");
    assert!(right_colour > 60.0, "colour outside it: {right_colour}");

    let (inside_first, _) = at(1.5, left)?;
    let (top, _) = at(1.5, top_right)?;
    assert!(
        inside_first < 8.0,
        "the first mask still greys the left: {inside_first}"
    );
    let (lower, _) = at(1.5, lower_right)?;
    assert!(top < 8.0, "the second mask greys the top right: {top}");
    assert!(lower > 60.0, "outside both masks keeps colour: {lower}");

    let (kept, kept_light) = at(2.5, left)?;
    let (_, cut_light) = at(2.5, top_right)?;
    assert!(kept > 60.0, "an ordinary mask keeps the inside: {kept}");
    assert!(kept_light > 40.0);
    assert!(cut_light < 20.0, "and cuts the outside: {cut_light}");
    std::fs::remove_dir_all(&folder)?;
    Ok(())
}
