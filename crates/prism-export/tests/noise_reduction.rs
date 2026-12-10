//! Opt-in check that Noise Reduction reaches exported audio
//! (`docs/QUESTIONS.md`, "Noise reduction"): a clip of steady white noise
//! with a 1 kHz tone in the first half of every second exports with the
//! noise between the tones turned down and the tones kept.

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

/// Writes the noisy clip: a grey picture, white noise at 0.02 and
/// `FFmpeg`'s sine (1/8) at a quarter.
fn make_fixture(ffmpeg: &Path, output: &Path) -> TestResult {
    let length = SECONDS.to_string();
    let status = Process::new(ffmpeg)
        .args(["-v", "error", "-y", "-f", "lavfi", "-i"])
        .arg(format!("color=c=gray:s=320x180:r=30:d={length}"))
        .args(["-f", "lavfi", "-i"])
        .arg(format!(
            "anoisesrc=d={length}:c=white:a=0.02:r=48000:seed=7"
        ))
        .args(["-f", "lavfi", "-i"])
        .arg(format!("sine=f=1000:d={length}:r=48000"))
        .arg("-filter_complex")
        .arg(
            "[2]volume=0.25,volume=volume=0:enable='gte(mod(t,1),0.5)'[tone];\
             [1][tone]amix=inputs=2:normalize=0,aformat=channel_layouts=stereo[a]",
        )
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
        return Err("ffmpeg could not make the noisy clip".into());
    }
    Ok(())
}

/// A sequence with the clip on a video and an audio track; returns the
/// project, sequence, audio track and audio clip.
fn project(fixture: &Path) -> TestResult<(Project, SequenceId, TrackId, ClipId)> {
    let mut project = Project::new("Noise reduction");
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

/// Over fractions `from`..`to` of seconds 1 to 3: the RMS, and the
/// amplitude of the 1 kHz tone (its projection on a sine and cosine).
fn measure(samples: &[f32], from: f64, to: f64) -> (f32, f32) {
    let (mut power, mut sine, mut cosine, mut count) = (0.0_f64, 0.0_f64, 0.0_f64, 0.0_f64);
    for second in 1..3_usize {
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let (start, end) = (
            second * 48_000 + (from * 48_000.0) as usize,
            second * 48_000 + (to * 48_000.0) as usize,
        );
        for (frame, sample) in samples.iter().enumerate().take(end).skip(start) {
            #[allow(clippy::cast_precision_loss)]
            let phase = std::f64::consts::TAU * 1000.0 * frame as f64 / 48_000.0;
            let sample = f64::from(*sample);
            power += sample * sample;
            sine += sample * phase.sin();
            cosine += sample * phase.cos();
            count += 1.0;
        }
    }
    let count = count.max(1.0);
    #[allow(clippy::cast_possible_truncation)]
    let measured = (
        (power / count).sqrt() as f32,
        (2.0 * sine.hypot(cosine) / count) as f32,
    );
    measured
}

#[test]
#[ignore = "requires PRISM_FFMPEG and PRISM_FFPROBE"]
fn noise_reduction_quiets_noise_between_tones_in_an_export() -> TestResult {
    let ffmpeg = PathBuf::from(std::env::var_os("PRISM_FFMPEG").ok_or("PRISM_FFMPEG is not set")?);
    let ffprobe =
        PathBuf::from(std::env::var_os("PRISM_FFPROBE").ok_or("PRISM_FFPROBE is not set")?);
    let directory = std::env::temp_dir().join(format!("prism-denoise-{}", Uuid::new_v4()));
    fs::create_dir(&directory)?;
    let fixture = directory.join("noisy.mov");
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
            effects: vec![AudioEffect::new(AudioEffectKind::NoiseReduction {
                reduction_db: 18.0,
                sensitivity_db: 6.0,
            })],
        },
    )?;
    let wet = export(tools, &project, sequence_id, &output)?;
    let db = |wet: f32, dry: f32| 20.0 * (wet / dry).log10();
    // The tone is only about 7 dB over the noise as a whole.
    let gaps = db(measure(&wet, 0.65, 0.95).0, measure(&dry, 0.65, 0.95).0);
    let tones = db(measure(&wet, 0.05, 0.45).1, measure(&dry, 0.05, 0.45).1);
    assert!(gaps < -10.0, "the noise between tones changed {gaps} dB");
    assert!(tones.abs() < 1.0, "the tones changed {tones} dB");
    fs::remove_dir_all(&directory)?;
    Ok(())
}
