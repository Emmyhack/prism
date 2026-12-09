//! Clip blend modes reach exported pixels with the CPU compositor's math,
//! opacity scales the blended result, and Normal clips are unchanged.
//! Opt-in: needs `PRISM_FFMPEG` and `PRISM_FFPROBE`.

use prism_compositor::{BlendMode, Rgba, composite_over};
use prism_core::{ClipId, MediaAssetId, SequenceId, TrackId};
use prism_export::{BasicMp4Exporter, SequenceMp4ExportRequest};
use prism_project::{
    Clip, ClipBlendMode, ClipTransform, MediaAsset, NORMAL_SPEED, Project, Sequence,
    SequenceCanvas, Track, TrackKind,
};
use prism_timeline::RationalTime;
use std::path::{Path, PathBuf};
use std::process::Command;

type TestResult<T = ()> = Result<T, Box<dyn std::error::Error>>;

const BELOW: [u8; 3] = [200, 100, 50];
const ABOVE: [u8; 3] = [100, 150, 200];

fn tool(name: &str) -> TestResult<PathBuf> {
    Ok(PathBuf::from(
        std::env::var_os(name).ok_or(format!("{name} is not set"))?,
    ))
}

fn solid(ffmpeg: &Path, [red, green, blue]: [u8; 3], path: &Path) -> TestResult {
    let status = Command::new(ffmpeg)
        .args(["-v", "error", "-y", "-f", "lavfi", "-i"])
        .arg(format!(
            "color=c=0x{red:02x}{green:02x}{blue:02x}:s=320x180:r=30:d=6"
        ))
        .args(["-c:v", "libx264", "-pix_fmt", "yuv444p", "-qp", "0"])
        .arg(path)
        .status()?;
    if status.success() {
        Ok(())
    } else {
        Err("could not generate a source".into())
    }
}

/// The average red, green and blue (0 to 255) of the frame centre at `seconds`.
fn mean_rgb(ffmpeg: &Path, file: &Path, seconds: f64) -> TestResult<[f64; 3]> {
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
    let mut sums = [0.0; 3];
    for pixel in pixels.chunks_exact(3) {
        for (sum, value) in sums.iter_mut().zip(pixel) {
            *sum += f64::from(*value);
        }
    }
    Ok(sums.map(|sum| sum / (160.0 * 90.0)))
}

/// What the CPU compositor makes of `ABOVE` at `opacity` over `BELOW`.
fn expected(mode: BlendMode, opacity: f32) -> TestResult<[f64; 3]> {
    let colour = |[red, green, blue]: [u8; 3], alpha: f32| {
        Rgba::new(
            f32::from(red) / 255.0,
            f32::from(green) / 255.0,
            f32::from(blue) / 255.0,
            alpha,
        )
    };
    let result = composite_over(colour(BELOW, 1.0)?, colour(ABOVE, opacity)?, mode)?;
    Ok([result.red, result.green, result.blue].map(|value| f64::from(value) * 255.0))
}

fn clip(media_id: MediaAssetId, start: i64, opacity: f32) -> Clip {
    Clip {
        id: ClipId::new(),
        media_id,
        timeline_start: RationalTime::from_integer(start),
        source_start: RationalTime::from_integer(start),
        source_duration: RationalTime::from_integer(1),
        speed: NORMAL_SPEED,
        transform: ClipTransform {
            opacity,
            ..ClipTransform::default()
        },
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

const CASES: [(ClipBlendMode, BlendMode, f32); 6] = [
    (ClipBlendMode::Normal, BlendMode::Normal, 1.0),
    (ClipBlendMode::Multiply, BlendMode::Multiply, 1.0),
    (ClipBlendMode::Screen, BlendMode::Screen, 1.0),
    (ClipBlendMode::Add, BlendMode::Additive, 1.0),
    (ClipBlendMode::Overlay, BlendMode::Overlay, 1.0),
    (ClipBlendMode::Multiply, BlendMode::Multiply, 0.5),
];

/// `BELOW` on V1 for 6 s; `ABOVE` on V2 as six 1 s clips, one per case.
fn project(below: &Path, above: &Path) -> TestResult<(Project, SequenceId)> {
    let (below_id, above_id, sequence_id) =
        (MediaAssetId::new(), MediaAssetId::new(), SequenceId::new());
    let mut project = Project::new("Blend");
    for (id, path) in [(below_id, below), (above_id, above)] {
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
    let mut base = clip(below_id, 0, 1.0);
    base.source_duration = RationalTime::from_integer(6);
    let mut clips = Vec::new();
    for (start, (mode, _, opacity)) in (0..).zip(CASES) {
        let above_clip = clip(above_id, start, opacity);
        project.set_clip_blend_mode(above_clip.id, mode);
        clips.push(above_clip);
    }
    project.sequences.insert(
        sequence_id,
        Sequence {
            id: sequence_id,
            name: "Main".to_owned(),
            markers: Vec::new(),
            transitions: Vec::new(),
            titles: Vec::new(),
            tracks: vec![track(vec![base]), track(clips)],
        },
    );
    project.validate()?;
    project.set_sequence_canvas(sequence_id, SequenceCanvas::new(320, 180)?)?;
    Ok((project, sequence_id))
}

#[test]
#[ignore = "requires PRISM_FFMPEG and PRISM_FFPROBE"]
fn blend_modes_match_the_compositor_in_export() -> TestResult {
    let (ffmpeg, ffprobe) = (tool("PRISM_FFMPEG")?, tool("PRISM_FFPROBE")?);
    let folder = std::env::temp_dir().join(format!("prism-blend-{}", std::process::id()));
    std::fs::create_dir_all(&folder)?;
    let (below, above) = (folder.join("below.mp4"), folder.join("above.mp4"));
    solid(&ffmpeg, BELOW, &below)?;
    solid(&ffmpeg, ABOVE, &above)?;
    let (project, sequence_id) = project(&below, &above)?;
    let output = folder.join("blend.mp4");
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
    for (second, (mode, compositor_mode, opacity)) in (0_u32..).zip(CASES) {
        let actual = mean_rgb(&ffmpeg, &output, f64::from(second) + 0.5)?;
        let wanted = expected(compositor_mode, opacity)?;
        for (actual, wanted) in actual.iter().zip(wanted) {
            assert!(
                (actual - wanted).abs() < 8.0,
                "{mode:?} at opacity {opacity}: exported {actual:.1}, compositor {wanted:.1} \
                 (all channels {:?})",
                mean_rgb(&ffmpeg, &output, f64::from(second) + 0.5)?
            );
        }
    }
    let _ = std::fs::remove_dir_all(&folder);
    Ok(())
}
