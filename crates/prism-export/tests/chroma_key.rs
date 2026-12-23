//! Chroma Key (`docs/QUESTIONS.md`, "Chroma key") in a real export: a
//! green screen, in a light and a shaded part, shows the red track beneath,
//! while a grey subject with green spill stays; with spill suppression the
//! subject turns grey, without it the green tint stays. Opt-in: needs
//! `PRISM_FFMPEG` and `PRISM_FFPROBE`.

use prism_core::{ClipId, MediaAssetId, SequenceId, TrackId};
use prism_export::{BasicMp4Exporter, SequenceMp4ExportRequest};
use prism_project::{
    Clip, ClipTransform, GREEN_SCREEN, MediaAsset, NORMAL_SPEED, Project, Sequence, SequenceCanvas,
    Track, TrackKind, VideoEffect, VideoEffectKind,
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

/// Writes two seconds of `picture` (a lavfi graph) losslessly to `path`.
fn generate(ffmpeg: &Path, picture: &str, path: &Path) -> TestResult {
    let status = Command::new(ffmpeg)
        .args(["-v", "error", "-y", "-f", "lavfi", "-i", picture])
        .args([
            "-t", "2", "-c:v", "libx264", "-pix_fmt", "yuv444p", "-qp", "0",
        ])
        .arg(path)
        .status()?;
    if status.success() {
        Ok(())
    } else {
        Err("could not generate a source".into())
    }
}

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

fn clip(media_id: MediaAssetId, start: i64, seconds: i64) -> Clip {
    Clip {
        id: ClipId::new(),
        media_id,
        timeline_start: RationalTime::from_integer(start),
        source_start: RationalTime::ZERO,
        source_duration: RationalTime::from_integer(seconds),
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

fn is_red([red, green, blue]: [u8; 3]) -> bool {
    red > 200 && green < 50 && blue < 50
}

#[test]
#[ignore = "requires PRISM_FFMPEG and PRISM_FFPROBE"]
fn a_green_screen_keys_out_and_spill_is_taken_from_the_subject() -> TestResult {
    let (ffmpeg, ffprobe) = (tool("PRISM_FFMPEG")?, tool("PRISM_FFPROBE")?);
    let folder = std::env::temp_dir().join(format!("prism-chroma-key-{}", std::process::id()));
    std::fs::create_dir_all(&folder)?;
    let (red, screen) = (folder.join("red.mp4"), folder.join("screen.mp4"));
    generate(&ffmpeg, "color=c=red:s=320x180:r=30", &red)?;
    // A green screen, shaded darker on the left, with a grey subject that
    // has picked up green spill.
    generate(
        &ffmpeg,
        "color=c=0x2EB82E:s=320x180:r=30,\
         drawbox=x=0:y=0:w=60:h=180:color=0x1F7A1F:t=fill,\
         drawbox=x=120:y=50:w=80:h=80:color=0x96AA96:t=fill",
        &screen,
    )?;
    let (red_id, screen_id, sequence_id) =
        (MediaAssetId::new(), MediaAssetId::new(), SequenceId::new());
    let mut project = Project::new("Chroma key");
    for (id, path) in [(red_id, &red), (screen_id, &screen)] {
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
    // The first second takes out all the spill, the second none.
    let (despilled, tinted) = (clip(screen_id, 0, 1), clip(screen_id, 1, 1));
    for (id, spill) in [(despilled.id, 1.0), (tinted.id, 0.0)] {
        project.set_clip_effects(
            id,
            vec![VideoEffect::new(VideoEffectKind::ChromaKey {
                key: GREEN_SCREEN,
                spill,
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
            tracks: vec![
                track(vec![clip(red_id, 0, 2)]),
                track(vec![despilled, tinted]),
            ],
        },
    );
    project.validate()?;
    project.set_sequence_canvas(sequence_id, SequenceCanvas::new(320, 180)?)?;
    let output = folder.join("keyed.mp4");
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
    for seconds in [0.5, 1.5] {
        let screen = pixel(&ffmpeg, &output, seconds, 250, 20)?;
        let shaded = pixel(&ffmpeg, &output, seconds, 30, 90)?;
        assert!(is_red(screen), "the screen is keyed out: {screen:?}");
        assert!(
            is_red(shaded),
            "the shaded screen is keyed out too: {shaded:?}"
        );
    }
    let [red_level, green_level, blue_level] = pixel(&ffmpeg, &output, 0.5, 160, 90)?;
    assert!(
        red_level > 120 && green_level.abs_diff(red_level) < 15 && blue_level > 120,
        "despilled, the subject is grey: {:?}",
        [red_level, green_level, blue_level]
    );
    let [red_level, green_level, _] = pixel(&ffmpeg, &output, 1.5, 160, 90)?;
    assert!(
        red_level > 120 && green_level > red_level + 12,
        "without spill suppression the tint stays: {:?}",
        [red_level, green_level]
    );
    std::fs::remove_dir_all(&folder)?;
    Ok(())
}
