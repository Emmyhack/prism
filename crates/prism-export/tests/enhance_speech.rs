//! Opt-in check that Enhance Speech reaches exported audio and cleans up a
//! voice (`docs/QUESTIONS.md`, "Enhance Speech"). The voice is the system's
//! text-to-speech (`say`, on macOS; without it the test is skipped), put in
//! a room with a 0.7 s reverb and under pink noise by `FFmpeg`. Against the
//! clean voice, the export with Enhance Speech has far less sound where the
//! voice is silent (the room's ring and the noise) and keeps the voice.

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
const SECONDS: i64 = 6;

/// Frames per level measurement (20 ms).
const WINDOW: usize = 960;

const LINES: &str = "Welcome back to the workshop. Today we are fitting the new \
    shelves in the kitchen, and I will show you how to find the studs.";

fn ffmpeg_ok(ffmpeg: &Path, args: &[&str]) -> TestResult {
    let status = Process::new(ffmpeg)
        .args(["-v", "error", "-y"])
        .args(args)
        .status()?;
    if !status.success() {
        return Err(format!("ffmpeg failed: {args:?}").into());
    }
    Ok(())
}

/// Writes the clean voice (a WAV) and the voice in the room (a clip with a
/// grey picture); false when there is no `say`.
fn make_fixtures(ffmpeg: &Path, work: &Path) -> TestResult<bool> {
    let spoken = work.join("voice.aiff");
    let Ok(status) = Process::new("say")
        .args(["-v", "Daniel", "-o"])
        .arg(&spoken)
        .arg(LINES)
        .status()
    else {
        return Ok(false);
    };
    if !status.success() {
        return Ok(false);
    }
    let path = |name: &str| work.join(name).to_string_lossy().into_owned();
    let length = SECONDS.to_string();
    ffmpeg_ok(
        ffmpeg,
        &[
            "-i",
            &path("voice.aiff"),
            "-af",
            &format!("aformat=channel_layouts=stereo:sample_rates=48000,apad,atrim=0:{length}"),
            "-c:a",
            "pcm_s16le",
            &path("clean.wav"),
        ],
    )?;
    // The room: the direct sound, then a tail of noise falling 60 dB in
    // 0.7 s, about as loud in all as the direct sound.
    ffmpeg_ok(
        ffmpeg,
        &[
            "-f",
            "lavfi",
            "-i",
            "aevalsrc='if(eq(n\\,0)\\,1\\,0)+0.03*(random(0)*2-1)*exp(-6.9*t/0.7)':s=48000:d=0.8",
            "-c:a",
            "pcm_f32le",
            &path("room.wav"),
        ],
    )?;
    ffmpeg_ok(
        ffmpeg,
        &[
            "-f",
            "lavfi",
            "-i",
            &format!("color=c=gray:s=320x180:r=30:d={length}"),
            "-i",
            &path("clean.wav"),
            "-i",
            &path("room.wav"),
            "-f",
            "lavfi",
            "-i",
            "anoisesrc=color=pink:amplitude=0.01:r=48000:seed=3",
            "-filter_complex",
            "[1][2]afir=gtype=none:irnorm=-1:irfmt=mono[wet];\
             [wet][3]amix=inputs=2:normalize=0:duration=first,\
             aformat=channel_layouts=stereo[a]",
            "-map",
            "0",
            "-map",
            "[a]",
            "-c:v",
            "mpeg4",
            "-c:a",
            "pcm_s16le",
            "-t",
            &length,
            &path("roomy.mov"),
        ],
    )?;
    Ok(true)
}

/// A sequence with the roomy clip on a video and an audio track; returns
/// the project, sequence, audio track and audio clip.
fn project(fixture: &Path) -> TestResult<(Project, SequenceId, TrackId, ClipId)> {
    let mut project = Project::new("Enhance Speech");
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

/// Each window's mean square.
fn powers(samples: &[f32]) -> Vec<f64> {
    samples
        .chunks_exact(WINDOW)
        .map(|window| {
            window
                .iter()
                .map(|sample| f64::from(*sample).powi(2))
                .sum::<f64>()
                / f64::from(u32::try_from(WINDOW).unwrap_or(1))
        })
        .collect()
}

/// The mix's level, in dB, over the windows where the clean voice is
/// `speaking` (within 20 dB of its loudest) or not (60 dB or more below
/// it); the first second is left out while the effect settles.
fn level(mix: &[f64], clean: &[f64], speaking: bool) -> f64 {
    let loudest = clean.iter().copied().fold(0.0_f64, f64::max);
    let picked: Vec<f64> = mix
        .iter()
        .zip(clean)
        .skip(48_000 / WINDOW)
        .filter(|(_, clean)| {
            if speaking {
                **clean > loudest * 0.01
            } else {
                **clean < loudest * 1e-6
            }
        })
        .map(|(mix, _)| *mix)
        .collect();
    #[allow(clippy::cast_precision_loss)]
    let mean = picked.iter().sum::<f64>() / picked.len().max(1) as f64;
    10.0 * (mean + 1e-20).log10()
}

#[test]
#[ignore = "requires PRISM_FFMPEG and PRISM_FFPROBE"]
fn enhance_speech_turns_down_room_and_noise_in_an_export() -> TestResult {
    let ffmpeg = PathBuf::from(std::env::var_os("PRISM_FFMPEG").ok_or("PRISM_FFMPEG is not set")?);
    let ffprobe =
        PathBuf::from(std::env::var_os("PRISM_FFPROBE").ok_or("PRISM_FFPROBE is not set")?);
    let directory = std::env::temp_dir().join(format!("prism-enhance-{}", Uuid::new_v4()));
    fs::create_dir(&directory)?;
    if !make_fixtures(&ffmpeg, &directory)? {
        fs::remove_dir_all(&directory)?;
        return Ok(());
    }
    let clean = powers(&FfmpegReferenceDecoder::new(&ffmpeg).decode_audio_mono_f32(
        &directory.join("clean.wav"),
        0,
        48_000,
        usize::try_from(SECONDS * 48_000)?,
    )?);
    let (mut project, sequence_id, track_id, clip_id) = project(&directory.join("roomy.mov"))?;
    let output = directory.join("mix.mp4");
    let tools = (&ffmpeg, &ffprobe);
    let dry = powers(&export(tools, &project, sequence_id, &output)?);
    CommandEngine::execute(
        &mut project,
        Command::SetClipAudioEffects {
            sequence_id,
            track_id,
            clip_id,
            effects: vec![AudioEffect::new(AudioEffectKind::EnhanceSpeech {
                amount: 100.0,
            })],
        },
    )?;
    let wet = powers(&export(tools, &project, sequence_id, &output)?);
    // Where the voice is silent the dry mix holds the room's ring and the
    // noise; how far that sits under the voice is what Enhance improves.
    let below = |mix: &[f64]| level(mix, &clean, true) - level(mix, &clean, false);
    let gained = below(&wet) - below(&dry);
    let voice = level(&wet, &clean, true) - level(&dry, &clean, true);
    assert!(
        gained > 10.0,
        "the silences fell only {gained:.1} dB further"
    );
    assert!(voice.abs() < 2.0, "the voice changed {voice:.1} dB");
    fs::remove_dir_all(&directory)?;
    Ok(())
}
