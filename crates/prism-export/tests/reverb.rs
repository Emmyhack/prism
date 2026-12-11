//! Opt-in check that Reverb reaches exported audio (`docs/QUESTIONS.md`,
//! "Reverb"): a one-second tone rings on after it stops, then dies away.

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

/// Writes the clip: a grey picture and a 440 Hz tone for its first second,
/// then silence.
fn make_fixture(ffmpeg: &Path, output: &Path) -> TestResult {
    let length = SECONDS.to_string();
    let status = Process::new(ffmpeg)
        .args(["-v", "error", "-y", "-f", "lavfi", "-i"])
        .arg(format!("color=c=gray:s=320x180:r=30:d={length}"))
        .args(["-f", "lavfi", "-i"])
        .arg(format!(
            "aevalsrc=0.4*sin(2*PI*440*t)*lt(t\\,1):s=48000:d={length}"
        ))
        .args([
            "-af",
            "aformat=channel_layouts=stereo",
            "-c:v",
            "mpeg4",
            "-c:a",
            "pcm_s16le",
        ])
        .arg(output)
        .status()?;
    if !status.success() {
        return Err("ffmpeg could not make the clip".into());
    }
    Ok(())
}

/// A sequence with the clip on a video and an audio track; returns the
/// project, sequence, audio track and audio clip.
fn project(fixture: &Path) -> TestResult<(Project, SequenceId, TrackId, ClipId)> {
    let mut project = Project::new("Reverb");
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

/// RMS of `samples` from `from` to `to` seconds.
fn rms(samples: &[f32], from: f64, to: f64) -> f64 {
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let range = (from * 48_000.0) as usize..(to * 48_000.0) as usize;
    let part = &samples[range];
    #[allow(clippy::cast_precision_loss)]
    let count = part.len().max(1) as f64;
    (part.iter().map(|s| f64::from(*s).powi(2)).sum::<f64>() / count).sqrt()
}

#[test]
#[ignore = "requires PRISM_FFMPEG and PRISM_FFPROBE"]
fn reverb_rings_on_after_the_tone_in_an_export() -> TestResult {
    let ffmpeg = PathBuf::from(std::env::var_os("PRISM_FFMPEG").ok_or("PRISM_FFMPEG is not set")?);
    let ffprobe =
        PathBuf::from(std::env::var_os("PRISM_FFPROBE").ok_or("PRISM_FFPROBE is not set")?);
    let directory = std::env::temp_dir().join(format!("prism-reverb-{}", Uuid::new_v4()));
    fs::create_dir(&directory)?;
    let fixture = directory.join("tone.mov");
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
            effects: vec![AudioEffect::new(AudioEffectKind::Reverb {
                size: 1.0,
                damping: 0.5,
                mix: 50.0,
            })],
        },
    )?;
    let wet = export(tools, &project, sequence_id, &output)?;
    // Just after the tone stops the room still rings; dry is silent.
    let (dry_tail, wet_tail) = (rms(&dry, 1.1, 1.3), rms(&wet, 1.1, 1.3));
    assert!(dry_tail < 1e-3, "dry tail {dry_tail}");
    assert!(wet_tail > 5e-3, "wet tail {wet_tail}");
    // The tone itself is still there, half dry.
    let (dry_tone, wet_tone) = (rms(&dry, 0.3, 0.9), rms(&wet, 0.3, 0.9));
    assert!(wet_tone > dry_tone * 0.4, "{wet_tone} vs {dry_tone}");
    // Well over a second later it has died away.
    assert!(rms(&wet, 2.5, 3.5) < wet_tail * 1e-2);
    fs::remove_dir_all(&directory)?;
    Ok(())
}
