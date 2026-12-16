//! Opt-in check that track inserts reach exported audio (`docs/QUESTIONS.md`,
//! "Track inserts"): half a second of tone, then silence, exports silent
//! after the tone with no inserts, but rings on with a reverb inserted on
//! the track, since a track's chain runs on past its clips.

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
const SECONDS: i64 = 2;

/// Writes the clip: a grey picture, a 440 Hz tone for half a second and
/// then silence.
fn make_fixture(ffmpeg: &Path, output: &Path) -> TestResult {
    let length = SECONDS.to_string();
    let status = Process::new(ffmpeg)
        .args(["-v", "error", "-y", "-f", "lavfi", "-i"])
        .arg(format!("color=c=gray:s=320x180:r=30:d={length}"))
        .args(["-f", "lavfi", "-i"])
        .arg(format!("sine=f=440:d={length}:r=48000"))
        .arg("-filter_complex")
        .arg("[1]volume=0.4,volume=volume=0:enable='gte(t,0.5)',aformat=channel_layouts=stereo[a]")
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
        return Err("ffmpeg could not make the tone clip".into());
    }
    Ok(())
}

/// A sequence with the clip on a video and an audio track; returns the
/// project, sequence, audio track and audio clip.
fn project(fixture: &Path) -> TestResult<(Project, SequenceId, TrackId, ClipId)> {
    let mut project = Project::new("Track inserts");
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

fn peak(samples: &[f32]) -> f32 {
    samples
        .iter()
        .fold(0.0_f32, |most, sample| most.max(sample.abs()))
}

#[test]
#[ignore = "requires PRISM_FFMPEG and PRISM_FFPROBE"]
fn a_reverb_insert_rings_on_past_the_clip_in_an_export() -> TestResult {
    let ffmpeg = PathBuf::from(std::env::var_os("PRISM_FFMPEG").ok_or("PRISM_FFMPEG is not set")?);
    let ffprobe =
        PathBuf::from(std::env::var_os("PRISM_FFPROBE").ok_or("PRISM_FFPROBE is not set")?);
    let directory = std::env::temp_dir().join(format!("prism-inserts-{}", Uuid::new_v4()));
    fs::create_dir(&directory)?;
    let fixture = directory.join("tone.mov");
    make_fixture(&ffmpeg, &fixture)?;
    let (mut project, sequence_id, track_id, _) = project(&fixture)?;
    let output = directory.join("mix.mp4");
    let tools = (&ffmpeg, &ffprobe);
    // 100 to 300 ms after the tone stops.
    let after = 28_800..38_400;
    let dry = export(tools, &project, sequence_id, &output)?;
    CommandEngine::execute(
        &mut project,
        Command::SetTrackAudioEffects {
            sequence_id,
            track_id,
            effects: vec![AudioEffect::new(AudioEffectKind::Reverb {
                size: 0.8,
                damping: 0.3,
                mix: 60.0,
            })],
        },
    )?;
    let wet = export(tools, &project, sequence_id, &output)?;
    let tone = peak(&dry[2_400..21_600]);
    assert!(tone > 0.01, "the tone exports: {tone}");
    assert!(
        peak(&dry[after.clone()]) < tone * 0.01,
        "silent after the tone without inserts"
    );
    let tail = peak(&wet[after]);
    assert!(
        tail > tone * 0.05,
        "the track's reverb rings on: {tail} after {tone}"
    );
    // The tone itself is still there, under the room.
    assert!(peak(&wet[2_400..21_600]) > tone * 0.5);
    fs::remove_dir_all(&directory)?;
    Ok(())
}
