//! A Mask or Path Mask effect cuts the clip's transparency in export: the clip shows
//! inside the shape and the track beneath shows outside it, or the other
//! way round when inverted. Opt-in: needs `PRISM_FFMPEG` and `PRISM_FFPROBE`.

use prism_core::{ClipId, MediaAssetId, SequenceId, TrackId};
use prism_export::{BasicMp4Exporter, SequenceMp4ExportRequest};
use prism_project::{
    Clip, ClipTransform, MaskPoint, MaskShapes, MediaAsset, NORMAL_SPEED, Project, Sequence,
    SequenceCanvas, ShapeMode, Track, TrackKind, VideoEffect, VideoEffectKind,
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

/// Red on V1 for 2 s; blue on V2 masked by `mask` (given the invert
/// setting) for the first second and inverted for the second.
fn project(
    red: &Path,
    blue: &Path,
    stack: impl Fn(f32) -> Vec<VideoEffectKind>,
) -> TestResult<(Project, SequenceId)> {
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
            stack(invert).into_iter().map(VideoEffect::new).collect(),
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

/// Exports red under blue masked by `mask` into a new folder named `name`;
/// the export and the folder.
fn export(name: &str, mask: impl Fn(f32) -> VideoEffectKind) -> TestResult<(PathBuf, PathBuf)> {
    export_stack(name, |invert| vec![mask(invert)])
}

/// As [`export`], with a stack of effects on the blue clip.
fn export_stack(
    name: &str,
    stack: impl Fn(f32) -> Vec<VideoEffectKind>,
) -> TestResult<(PathBuf, PathBuf)> {
    let (ffmpeg, ffprobe) = (tool("PRISM_FFMPEG")?, tool("PRISM_FFPROBE")?);
    let folder = std::env::temp_dir().join(format!("prism-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&folder)?;
    let (red, blue) = (folder.join("red.mp4"), folder.join("blue.mp4"));
    solid(&ffmpeg, "red", &red)?;
    solid(&ffmpeg, "blue", &blue)?;
    let (project, sequence_id) = project(&red, &blue, stack)?;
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
    Ok((output, folder))
}

#[test]
#[ignore = "requires PRISM_FFMPEG and PRISM_FFPROBE"]
fn a_mask_shows_the_track_beneath_outside_its_shape() -> TestResult {
    let ffmpeg = tool("PRISM_FFMPEG")?;
    let (output, folder) = export("mask", |invert| VideoEffectKind::Mask {
        center_x: 0.5,
        center_y: 0.5,
        width: 0.5,
        height: 0.5,
        roundness: 1.0,
        feather: 0.05,
        invert,
    })?;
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

#[test]
#[ignore = "requires PRISM_FFMPEG and PRISM_FFPROBE"]
fn a_path_mask_shows_the_track_beneath_outside_its_path() -> TestResult {
    let ffmpeg = tool("PRISM_FFMPEG")?;
    // A triangle with its tip at the top middle.
    let triangle = [
        MaskPoint::corner(0.5, 0.1),
        MaskPoint::corner(0.9, 0.9),
        MaskPoint::corner(0.1, 0.9),
    ];
    let (output, folder) = export("path-mask", |invert| {
        VideoEffectKind::path_mask(&triangle, 0.0, 0.0, invert)
            .unwrap_or(VideoEffectKind::BlackAndWhite)
    })?;
    // Inside, low in the middle; outside, high to the left of the tip.
    let inside = pixel(&ffmpeg, &output, 0.5, 160, 140)?;
    let outside = pixel(&ffmpeg, &output, 0.5, 100, 40)?;
    assert!(
        is_blue(inside),
        "inside the path the clip shows: {inside:?}"
    );
    assert!(
        is_red(outside),
        "outside it the track beneath shows: {outside:?}"
    );
    let inside = pixel(&ffmpeg, &output, 1.5, 160, 140)?;
    let outside = pixel(&ffmpeg, &output, 1.5, 100, 40)?;
    assert!(is_red(inside), "inverted, the inside is clear: {inside:?}");
    assert!(
        is_blue(outside),
        "inverted, the outside shows the clip: {outside:?}"
    );
    let _ = std::fs::remove_dir_all(&folder);
    Ok(())
}

#[test]
#[ignore = "requires PRISM_FFMPEG and PRISM_FFPROBE"]
fn a_path_masks_point_feathers_soften_only_their_edge() -> TestResult {
    let ffmpeg = tool("PRISM_FFMPEG")?;
    // A square over most of the picture whose left corners feather 0.2.
    let corner = |x: f32, y: f32, feather: f32| MaskPoint {
        feather,
        ..MaskPoint::corner(x, y)
    };
    let square = [
        corner(0.1, 0.1, 0.2),
        corner(0.9, 0.1, 0.0),
        corner(0.9, 0.9, 0.0),
        corner(0.1, 0.9, 0.2),
    ];
    let (output, folder) = export("point-feather", |invert| {
        VideoEffectKind::path_mask(&square, 0.0, 0.0, invert)
            .unwrap_or(VideoEffectKind::BlackAndWhite)
    })?;
    // Half way into the left feather the clip and the track beneath blend;
    // just inside the sharp right edge the clip shows whole.
    let [red, _, blue] = pixel(&ffmpeg, &output, 0.5, 64, 90)?;
    assert!(
        red > 60 && blue > 60,
        "the left edge is soft: {:?}",
        [red, blue]
    );
    let right = pixel(&ffmpeg, &output, 0.5, 284, 90)?;
    assert!(is_blue(right), "the right edge is sharp: {right:?}");
    let _ = std::fs::remove_dir_all(&folder);
    Ok(())
}

#[test]
#[ignore = "requires PRISM_FFMPEG and PRISM_FFPROBE"]
fn a_path_mask_of_two_shapes_cuts_a_hole() -> TestResult {
    let ffmpeg = tool("PRISM_FFMPEG")?;
    // A large square with a smaller one cut out of its middle.
    let square = |left: f32, top: f32, right: f32, bottom: f32| {
        [
            MaskPoint::corner(left, top),
            MaskPoint::corner(right, top),
            MaskPoint::corner(right, bottom),
            MaskPoint::corner(left, bottom),
        ]
    };
    let points = [square(0.1, 0.1, 0.9, 0.9), square(0.4, 0.4, 0.6, 0.6)].concat();
    let shapes =
        MaskShapes::new(&[(4, ShapeMode::Add), (4, ShapeMode::Subtract)]).ok_or("no shapes")?;
    let (output, folder) = export("path-mask-hole", |invert| {
        VideoEffectKind::path_mask_with_shapes(&points, shapes, (0.0, 0.0, invert))
            .unwrap_or(VideoEffectKind::BlackAndWhite)
    })?;
    // In the ring, in the hole, and outside both.
    let ring = pixel(&ffmpeg, &output, 0.5, 64, 90)?;
    let hole = pixel(&ffmpeg, &output, 0.5, 160, 90)?;
    let outside = pixel(&ffmpeg, &output, 0.5, 16, 9)?;
    assert!(is_blue(ring), "the ring shows the clip: {ring:?}");
    assert!(is_red(hole), "the hole shows the track beneath: {hole:?}");
    assert!(
        is_red(outside),
        "outside shows the track beneath: {outside:?}"
    );
    let ring = pixel(&ffmpeg, &output, 1.5, 64, 90)?;
    let hole = pixel(&ffmpeg, &output, 1.5, 160, 90)?;
    assert!(is_red(ring), "inverted, the ring is clear: {ring:?}");
    assert!(is_blue(hole), "inverted, the hole shows the clip: {hole:?}");
    let _ = std::fs::remove_dir_all(&folder);
    Ok(())
}

#[test]
#[ignore = "requires PRISM_FFMPEG and PRISM_FFPROBE"]
fn refine_edge_chokes_and_spreads_a_mask() -> TestResult {
    let ffmpeg = tool("PRISM_FFMPEG")?;
    // A hard 160 x 90 rectangle (x 80 to 240), choked by 20 pixels in the
    // first second and spread by 20 in the second.
    let (output, folder) = export_stack("refine", |second| {
        vec![
            VideoEffectKind::Mask {
                center_x: 0.5,
                center_y: 0.5,
                width: 0.5,
                height: 0.5,
                roundness: 0.0,
                feather: 0.0,
                invert: 0.0,
            },
            VideoEffectKind::RefineEdge {
                choke: if second > 0.5 { -20.0 } else { 20.0 },
                soften: 0.0,
                contrast: 0.0,
            },
        ]
    })?;
    let centre = pixel(&ffmpeg, &output, 0.5, 160, 90)?;
    let inner = pixel(&ffmpeg, &output, 0.5, 90, 90)?;
    assert!(is_blue(centre), "the middle stays: {centre:?}");
    assert!(is_red(inner), "choked, the edge moves in: {inner:?}");
    let outer = pixel(&ffmpeg, &output, 1.5, 70, 90)?;
    let far = pixel(&ffmpeg, &output, 1.5, 20, 90)?;
    assert!(is_blue(outer), "spread, the edge moves out: {outer:?}");
    assert!(is_red(far), "but no further: {far:?}");
    let _ = std::fs::remove_dir_all(&folder);
    Ok(())
}

#[test]
#[ignore = "requires PRISM_FFMPEG and PRISM_FFPROBE"]
fn luma_and_colour_masks_keep_by_brightness_and_colour() -> TestResult {
    let ffmpeg = tool("PRISM_FFMPEG")?;
    // Pure blue is dark, so a mask of the bright half clears it, and its
    // inverse keeps it.
    let (output, folder) = export("luma", |invert| VideoEffectKind::LumaMask {
        low: 0.5,
        high: 1.0,
        softness: 0.05,
        invert,
    })?;
    let kept = pixel(&ffmpeg, &output, 0.5, 160, 90)?;
    let inverted = pixel(&ffmpeg, &output, 1.5, 160, 90)?;
    assert!(is_red(kept), "dark blue is outside the range: {kept:?}");
    assert!(is_blue(inverted), "inverted, it is kept: {inverted:?}");
    let _ = std::fs::remove_dir_all(&folder);
    // A blue key keeps the blue clip; inverted, it clears it.
    let (output, folder) = export("colour-mask", |invert| VideoEffectKind::ColourMask {
        key: prism_project::SecondaryKey {
            hue: 240.0,
            saturation: 1.0,
            lightness: 0.5,
            range: 0.2,
            softness: 0.05,
        },
        invert,
    })?;
    let kept = pixel(&ffmpeg, &output, 0.5, 160, 90)?;
    let inverted = pixel(&ffmpeg, &output, 1.5, 160, 90)?;
    assert!(is_blue(kept), "blue is the key: {kept:?}");
    assert!(is_red(inverted), "inverted, it is cleared: {inverted:?}");
    let _ = std::fs::remove_dir_all(&folder);
    Ok(())
}
