//! Opt-in check that the De-esser reaches exported audio
//! (`docs/QUESTIONS.md`, "De-esser"): a 300 Hz voice tone with a loud
//! 9 kHz sibilant tone exports with the sibilance turned down and the voice
//! kept.

use prism_commands::{Command, CommandEngine};
use prism_core::{ClipId, MediaAssetId, SequenceId, TrackId};
use prism_export::{BasicMp4Exporter, SequenceMp4ExportRequest};
use prism_media::FfmpegReferenceDecoder;
use prism_project::{AudioEffect, AudioEffectKind, Project, SequenceCanvas, TrackKind};
use prism_timeline::RationalTime;
use std::{fs, path::Path, path::PathBuf, process::Command as Process};
use uuid::Uuid;

type TestResult<T = ()> = Result<T, Box<dyn std::error::Error>>;

/// Seconds of media and of timeline.
const SECONDS: i64 = 4;

/// Writes the sibilant clip: a grey picture, and `FFmpeg`'s sines (1/8) at
/// 300 Hz and 9 kHz, each doubled.
fn make_fixture(ffmpeg: &Path, output: &Path) -> TestResult {
    let length = SECONDS.to_string();
    let mut command = Process::new(ffmpeg);
    command
        .args(["-v", "error", "-y", "-f", "lavfi", "-i"])
        .arg(format!("color=c=gray:s=320x180:r=30:d={length}"));
    for frequency in [300, 9000] {
        command
            .args(["-f", "lavfi", "-i"])
            .arg(format!("sine=f={frequency}:d={length}:r=48000"));
    }
    let status = command
        .arg("-filter_complex")
        .arg("[1][2]amix=inputs=2:normalize=0,volume=2,aformat=channel_layouts=stereo[a]")
        .args([
            "-map",
            "0",
            "-map",
            "[a]",
            "-c:v",
            "mpeg4",
            "-c:a",
            "pcm_s16le",
        ])
        .arg(output)
        .status()?;
    if !status.success() {
        return Err("ffmpeg could not make the sibilant clip".into());
    }
    Ok(())
}

/// A sequence with the clip on a video and an audio track; returns the
/// project, sequence, audio track and audio clip.
fn project(fixture: &Path) -> TestResult<(Project, SequenceId, TrackId, ClipId)> {
    let mut project = Project::new("De-esser");
    let (media_id, sequence_id) = (MediaAssetId::new(), SequenceId::new());
    let (video, audio, clip_id) = (TrackId::new(), TrackId::new(), ClipId::new());
    let mut commands = vec![
        Command::ImportMedia {
            id: media_id,
            source_path: fixture.to_string_lossy().into_owned(),
        },
        Command::CreateSequence {
            id: sequence_id,
            name: "Main".to_owned(),
        },
    ];
    for (id, kind) in [(video, TrackKind::Video), (audio, TrackKind::Audio)] {
        commands.push(Command::CreateTrack {
            sequence_id,
            id,
            kind,
        });
    }
    for (track_id, id) in [(video, ClipId::new()), (audio, clip_id)] {
        commands.push(Command::InsertClip {
            sequence_id,
            track_id,
            id,
            media_id,
            timeline_start: RationalTime::ZERO,
            source_start: RationalTime::ZERO,
            source_duration: RationalTime::new(SECONDS, 1)?,
        });
    }
    CommandEngine::execute_transaction(&mut project, "Setup", commands)?;
    project.set_sequence_canvas(sequence_id, SequenceCanvas::new(320, 180)?)?;
    Ok((project, sequence_id, audio, clip_id))
}

/// Exports and decodes the mix as mono samples.
fn export(
    tools: (&PathBuf, &PathBuf),
    project: &Project,
    sequence_id: SequenceId,
    output: &Path,
) -> TestResult<Vec<f32>> {
    BasicMp4Exporter::new(tools.0, tools.1).export_sequence(
        project,
        sequence_id,
        &SequenceMp4ExportRequest {
            width: 320,
            height: 180,
            frame_rate: RationalTime::new(30, 1)?,
            video_bitrate_kbps: 500,
            audio_bitrate_kbps: 256,
            output: output.to_path_buf(),
        },
    )?;
    let samples = FfmpegReferenceDecoder::new(tools.0).decode_audio_mono_f32(
        output,
        0,
        48_000,
        usize::try_from(SECONDS * 48_000)?,
    )?;
    fs::remove_file(output)?;
    Ok(samples)
}

/// Amplitude at `frequency` over seconds 1 to 3, by projection on a sine
/// and cosine.
fn level(samples: &[f32], frequency: f64) -> f64 {
    let (mut sine, mut cosine, mut count) = (0.0_f64, 0.0_f64, 0.0_f64);
    for (frame, sample) in samples.iter().enumerate().take(3 * 48_000).skip(48_000) {
        #[allow(clippy::cast_precision_loss)]
        let phase = std::f64::consts::TAU * frequency * frame as f64 / 48_000.0;
        sine += f64::from(*sample) * phase.sin();
        cosine += f64::from(*sample) * phase.cos();
        count += 1.0;
    }
    2.0 * sine.hypot(cosine) / count.max(1.0)
}

#[test]
#[ignore = "requires PRISM_FFMPEG and PRISM_FFPROBE"]
fn the_de_esser_turns_down_sibilance_and_keeps_the_voice_in_an_export() -> TestResult {
    let ffmpeg = PathBuf::from(std::env::var_os("PRISM_FFMPEG").ok_or("PRISM_FFMPEG is not set")?);
    let ffprobe =
        PathBuf::from(std::env::var_os("PRISM_FFPROBE").ok_or("PRISM_FFPROBE is not set")?);
    let directory = std::env::temp_dir().join(format!("prism-de-ess-{}", Uuid::new_v4()));
    fs::create_dir(&directory)?;
    let fixture = directory.join("sibilant.mov");
    make_fixture(&ffmpeg, &fixture)?;
    let (mut project, sequence_id, track_id, clip_id) = project(&fixture)?;
    let output = directory.join("mix.mp4");
    let tools = (&ffmpeg, &ffprobe);
    let dry = export(tools, &project, sequence_id, &output)?;
    CommandEngine::execute(
        &mut project,
        Command::SetClipAudioEffects {
            sequence_id,
            track_id,
            clip_id,
            effects: vec![AudioEffect::new(AudioEffectKind::DeEsser {
                frequency_hz: 6000.0,
                threshold_db: -30.0,
                reduction_db: 8.0,
            })],
        },
    )?;
    let wet = export(tools, &project, sequence_id, &output)?;
    let db = |frequency| 20.0 * (level(&wet, frequency) / level(&dry, frequency)).log10();
    // 9 kHz is half an octave above the shelf: most of the 8 dB.
    assert!(
        (-8.5..-5.0).contains(&db(9000.0)),
        "9 kHz sibilance changed {} dB",
        db(9000.0)
    );
    assert!(db(300.0).abs() < 0.5, "the voice changed {} dB", db(300.0));
    fs::remove_dir_all(&directory)?;
    Ok(())
}
