//! Opt-in checks of Clip Enable (`docs/QUESTIONS.md`, "Clip Enable
//! (#682)"): a dark clip with a 440 Hz tone lies under a bright clip with a
//! 1 kHz tone. With the bright clips disabled, the export shows the dark
//! picture and holds only 440 Hz, as does the mix loudness measurement
//! hears; enabled again, the bright picture and both tones return.

use prism_commands::{Command, CommandEngine};
use prism_core::{ClipId, MediaAssetId, SequenceId, TrackId};
use prism_export::{
    BasicMp4Exporter, SequenceExportOptions, SequenceMp4ExportRequest, render_sequence_audio,
};
use prism_project::{Project, SequenceCanvas, TrackKind};
use prism_timeline::RationalTime;
use std::{fs, path::Path, path::PathBuf, process::Command as Process};

type TestResult<T = ()> = Result<T, Box<dyn std::error::Error>>;

const SIZE: usize = 64;

fn tool(name: &str) -> TestResult<PathBuf> {
    Ok(PathBuf::from(
        std::env::var_os(name).ok_or(format!("{name} is not set"))?,
    ))
}

/// Two seconds of flat `luma` with a `frequency` tone throughout.
fn make(ffmpeg: &Path, (luma, frequency): (u8, u32), output: &Path) -> TestResult {
    let status = Process::new(ffmpeg)
        .args(["-v", "error", "-nostdin", "-y", "-f", "lavfi", "-i"])
        .arg(format!(
            "color=c=black:s={SIZE}x{SIZE}:r=25:d=2,geq=lum={luma}:cb=128:cr=128,format=yuv420p"
        ))
        .args(["-f", "lavfi", "-i"])
        .arg(format!("sine=f={frequency}:r=48000:d=2"))
        .args([
            "-map",
            "0:v",
            "-map",
            "1:a",
            "-c:v",
            "libx264",
            "-qp",
            "0",
            "-c:a",
            "pcm_s16le",
            "-t",
            "2",
        ])
        .arg(output)
        .status()?;
    if !status.success() {
        return Err("ffmpeg could not make a source".into());
    }
    Ok(())
}

/// The project: dark under bright, picture and sound, and the bright
/// clips' IDs.
fn project(dark: &Path, bright: &Path) -> TestResult<(Project, SequenceId, Vec<ClipId>)> {
    let mut project = Project::new("Enable");
    let sequence_id = SequenceId::new();
    let tracks = [
        TrackId::new(),
        TrackId::new(),
        TrackId::new(),
        TrackId::new(),
    ];
    let (dark_media, bright_media) = (MediaAssetId::new(), MediaAssetId::new());
    let mut commands = vec![
        Command::ImportMedia {
            id: dark_media,
            source_path: dark.to_string_lossy().into_owned(),
        },
        Command::ImportMedia {
            id: bright_media,
            source_path: bright.to_string_lossy().into_owned(),
        },
        Command::CreateSequence {
            id: sequence_id,
            name: "Main".to_owned(),
        },
    ];
    let kinds = [
        TrackKind::Video,
        TrackKind::Video,
        TrackKind::Audio,
        TrackKind::Audio,
    ];
    for (id, kind) in tracks.into_iter().zip(kinds) {
        commands.push(Command::CreateTrack {
            sequence_id,
            id,
            kind,
        });
    }
    let mut bright_clips = Vec::new();
    for (track_id, media_id) in [
        (tracks[0], dark_media),
        (tracks[1], bright_media),
        (tracks[2], dark_media),
        (tracks[3], bright_media),
    ] {
        let id = ClipId::new();
        if media_id == bright_media {
            bright_clips.push(id);
        }
        commands.push(Command::InsertClip {
            sequence_id,
            track_id,
            id,
            media_id,
            timeline_start: RationalTime::ZERO,
            source_start: RationalTime::ZERO,
            source_duration: RationalTime::from_integer(2),
        });
    }
    CommandEngine::execute_transaction(&mut project, "Setup", commands)?;
    project.set_sequence_canvas(sequence_id, SequenceCanvas::new(64, 64)?)?;
    Ok((project, sequence_id, bright_clips))
}

fn export(
    tools: (&Path, &Path),
    project: &Project,
    sequence_id: SequenceId,
    output: &Path,
) -> TestResult {
    BasicMp4Exporter::new(tools.0, tools.1).export_sequence_with_options(
        project,
        sequence_id,
        &SequenceMp4ExportRequest {
            width: 64,
            height: 64,
            frame_rate: RationalTime::from_integer(25),
            video_bitrate_kbps: 4_000,
            audio_bitrate_kbps: 192,
            output: output.to_path_buf(),
        },
        &SequenceExportOptions::default(),
        None,
        |_| {},
    )?;
    Ok(())
}

/// The brightness at the middle of the frame one second in.
fn grey(ffmpeg: &Path, file: &Path) -> TestResult<u8> {
    let output = Process::new(ffmpeg)
        .args(["-v", "error", "-nostdin", "-ss", "1", "-i"])
        .arg(file)
        .args([
            "-frames:v",
            "1",
            "-vf",
            "format=gray",
            "-f",
            "rawvideo",
            "-",
        ])
        .output()?;
    if output.stdout.len() != SIZE * SIZE {
        return Err(format!("ffmpeg decoded {} bytes, not a frame", output.stdout.len()).into());
    }
    Ok(output.stdout[SIZE * (SIZE / 2) + SIZE / 2])
}

/// The left channel of `file`'s audio at 48 kHz.
fn left(ffmpeg: &Path, file: &Path) -> TestResult<Vec<f32>> {
    let output = Process::new(ffmpeg)
        .args(["-v", "error", "-nostdin", "-i"])
        .arg(file)
        .args(["-af", "pan=mono|c0=c0", "-ar", "48000", "-f", "f32le", "-"])
        .output()?;
    Ok(output
        .stdout
        .chunks_exact(4)
        .map(|bytes| f32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]))
        .collect())
}

/// How strong `frequency` is in `samples` (48 kHz), by the Goertzel
/// algorithm, as an amplitude.
fn strength(samples: &[f32], frequency: u32) -> f64 {
    let omega = 2.0 * std::f64::consts::PI * f64::from(frequency) / 48_000.0;
    let coefficient = 2.0 * omega.cos();
    let (mut previous, mut before) = (0.0_f64, 0.0_f64);
    for sample in samples {
        let current = f64::from(*sample) + coefficient * previous - before;
        before = previous;
        previous = current;
    }
    let power = previous * previous + before * before - coefficient * previous * before;
    #[allow(clippy::cast_precision_loss)]
    let count = samples.len().max(1) as f64;
    2.0 * power.sqrt() / count
}

/// Which of 440 Hz and 1 kHz sound in `samples`.
fn tones(samples: &[f32]) -> Vec<u32> {
    [440, 1000]
        .into_iter()
        .filter(|tone| strength(samples, *tone) > 0.05)
        .collect()
}

#[test]
#[ignore = "requires PRISM_FFMPEG and PRISM_FFPROBE"]
fn a_disabled_clip_is_left_out_of_the_picture_and_the_mix() -> TestResult {
    let ffmpeg = tool("PRISM_FFMPEG")?;
    let ffprobe = tool("PRISM_FFPROBE")?;
    let tools = (ffmpeg.as_path(), ffprobe.as_path());
    let folder = std::env::temp_dir().join(format!("prism-clip-enable-{}", std::process::id()));
    let _ = fs::remove_dir_all(&folder);
    fs::create_dir_all(&folder)?;
    let (dark, bright) = (folder.join("dark.mov"), folder.join("bright.mov"));
    make(&ffmpeg, (60, 440), &dark)?;
    make(&ffmpeg, (200, 1000), &bright)?;
    let (mut project, sequence_id, bright_clips) = project(&dark, &bright)?;

    // Disabled: the dark picture under it, and its tone alone.
    CommandEngine::execute(
        &mut project,
        Command::SetClipsEnabled {
            sequence_id,
            clip_ids: bright_clips.clone(),
            enabled: false,
        },
    )?;
    let without = folder.join("without.mp4");
    export(tools, &project, sequence_id, &without)?;
    let shade = grey(&ffmpeg, &without)?;
    assert!((45..=75).contains(&shade), "dark shows: {shade}");
    assert_eq!(tones(&left(&ffmpeg, &without)?), [440]);
    let mix = render_sequence_audio(&ffmpeg, &ffprobe, &project, sequence_id)?;
    let left_mix: Vec<f32> = mix.chunks_exact(2).map(|frame| frame[0]).collect();
    assert_eq!(tones(&left_mix), [440], "as loudness measurement hears it");

    // Enabled again: the bright picture on top, and both tones.
    CommandEngine::execute(
        &mut project,
        Command::SetClipsEnabled {
            sequence_id,
            clip_ids: bright_clips,
            enabled: true,
        },
    )?;
    let with = folder.join("with.mp4");
    export(tools, &project, sequence_id, &with)?;
    let shade = grey(&ffmpeg, &with)?;
    assert!(shade >= 200, "bright shows: {shade}");
    assert_eq!(tones(&left(&ffmpeg, &with)?), [440, 1000]);
    fs::remove_dir_all(&folder)?;
    Ok(())
}
