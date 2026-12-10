//! Opt-in check that auto-ducking reaches exported audio
//! (`docs/QUESTIONS.md`, "Auto-ducking"): a 440 Hz music bed ducks under a
//! voice track speaking (a 1 kHz tone) in the first half of every second,
//! in the full mix and in a single-track export of the music.

use prism_commands::{AudioCommand, Command, CommandEngine};
use prism_core::{ClipId, MediaAssetId, SequenceId, TrackId};
use prism_export::{BasicMp4Exporter, SequenceMp4ExportRequest, VideoAudioMp4ExportRequest};
use prism_media::FfmpegReferenceDecoder;
use prism_project::{Ducking, Project, SequenceCanvas, TrackKind};
use prism_timeline::RationalTime;
use std::{fs, path::Path, path::PathBuf, process::Command as Process};
use uuid::Uuid;

type TestResult<T = ()> = Result<T, Box<dyn std::error::Error>>;

/// Seconds of media and of timeline.
const SECONDS: i64 = 4;

/// Writes a clip with a grey picture and a quarter-scale sine at
/// `frequency`, silenced by `gate` when given.
fn make_clip(ffmpeg: &Path, frequency: u32, gate: Option<&str>, output: &Path) -> TestResult {
    let length = SECONDS.to_string();
    let gate = gate.map_or_else(String::new, |gate| {
        format!(",volume=volume=0:enable='{gate}'")
    });
    let status = Process::new(ffmpeg)
        .args(["-v", "error", "-y", "-f", "lavfi", "-i"])
        .arg(format!("color=c=gray:s=320x180:r=30:d={length}"))
        .args(["-f", "lavfi", "-i"])
        .arg(format!("sine=f={frequency}:d={length}:r=48000"))
        .arg("-filter_complex")
        .arg(format!(
            "[1]volume=2{gate},aformat=channel_layouts=stereo[a]"
        ))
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
        return Err("ffmpeg could not make a clip".into());
    }
    Ok(())
}

/// Tracks of the test sequence.
struct Tracks {
    video: TrackId,
    music: TrackId,
    voice: TrackId,
}

/// A sequence with the music on a video and an audio track and the voice
/// clip on a second audio track.
fn project(music: &Path, voice: &Path) -> TestResult<(Project, SequenceId, Tracks)> {
    let mut project = Project::new("Ducking");
    let sequence_id = SequenceId::new();
    let tracks = Tracks {
        video: TrackId::new(),
        music: TrackId::new(),
        voice: TrackId::new(),
    };
    let (music_id, voice_id) = (MediaAssetId::new(), MediaAssetId::new());
    let mut commands = vec![Command::CreateSequence {
        id: sequence_id,
        name: "Main".to_owned(),
    }];
    for (id, path) in [(music_id, music), (voice_id, voice)] {
        commands.push(Command::ImportMedia {
            id,
            source_path: path.to_string_lossy().into_owned(),
        });
    }
    for (id, kind) in [
        (tracks.video, TrackKind::Video),
        (tracks.music, TrackKind::Audio),
        (tracks.voice, TrackKind::Audio),
    ] {
        commands.push(Command::CreateTrack {
            sequence_id,
            id,
            kind,
        });
    }
    for (track_id, media_id) in [
        (tracks.video, music_id),
        (tracks.music, music_id),
        (tracks.voice, voice_id),
    ] {
        commands.push(Command::InsertClip {
            sequence_id,
            track_id,
            id: ClipId::new(),
            media_id,
            timeline_start: RationalTime::ZERO,
            source_start: RationalTime::ZERO,
            source_duration: RationalTime::new(SECONDS, 1)?,
        });
    }
    CommandEngine::execute_transaction(&mut project, "Setup", commands)?;
    project.set_sequence_canvas(sequence_id, SequenceCanvas::new(320, 180)?)?;
    Ok((project, sequence_id, tracks))
}

/// Decodes an export as mono samples and removes it.
fn decode(ffmpeg: &Path, output: &Path) -> TestResult<Vec<f32>> {
    let samples = FfmpegReferenceDecoder::new(ffmpeg).decode_audio_mono_f32(
        output,
        0,
        48_000,
        usize::try_from(SECONDS * 48_000)?,
    )?;
    fs::remove_file(output)?;
    Ok(samples)
}

/// Exports the whole mix.
fn export_mix(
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
    decode(tools.0, output)
}

/// Exports the video track with only the music track.
fn export_music(
    tools: (&PathBuf, &PathBuf),
    project: &Project,
    (sequence_id, tracks): (SequenceId, &Tracks),
    output: &Path,
) -> TestResult<Vec<f32>> {
    BasicMp4Exporter::new(tools.0, tools.1).export_single_video_audio_track(
        project,
        sequence_id,
        tracks.video,
        tracks.music,
        &VideoAudioMp4ExportRequest {
            width: 320,
            height: 180,
            frame_rate: RationalTime::new(30, 1)?,
            video_bitrate_kbps: 500,
            audio_bitrate_kbps: 256,
            output: output.to_path_buf(),
        },
    )?;
    decode(tools.0, output)
}

/// Amplitude of the 440 Hz music over fractions `from`..`to` of seconds 1
/// to 3, by projection on a sine and cosine.
fn music_level(samples: &[f32], from: f64, to: f64) -> f64 {
    let (mut sine, mut cosine, mut count) = (0.0_f64, 0.0_f64, 0.0_f64);
    for second in 1..3_usize {
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let (start, end) = (
            second * 48_000 + (from * 48_000.0) as usize,
            second * 48_000 + (to * 48_000.0) as usize,
        );
        for (frame, sample) in samples.iter().enumerate().take(end).skip(start) {
            #[allow(clippy::cast_precision_loss)]
            let phase = std::f64::consts::TAU * 440.0 * frame as f64 / 48_000.0;
            sine += f64::from(*sample) * phase.sin();
            cosine += f64::from(*sample) * phase.cos();
            count += 1.0;
        }
    }
    2.0 * sine.hypot(cosine) / count.max(1.0)
}

/// Music level change in dB while the voice speaks and in the gaps.
fn ducked_db(wet: &[f32], dry: &[f32]) -> (f64, f64) {
    let db = |from, to| 20.0 * (music_level(wet, from, to) / music_level(dry, from, to)).log10();
    (db(0.1, 0.4), db(0.82, 0.92))
}

#[test]
#[ignore = "requires PRISM_FFMPEG and PRISM_FFPROBE"]
fn music_ducks_under_voice_in_the_mix_and_in_its_own_export() -> TestResult {
    let ffmpeg = PathBuf::from(std::env::var_os("PRISM_FFMPEG").ok_or("PRISM_FFMPEG is not set")?);
    let ffprobe =
        PathBuf::from(std::env::var_os("PRISM_FFPROBE").ok_or("PRISM_FFPROBE is not set")?);
    let directory = std::env::temp_dir().join(format!("prism-ducking-{}", Uuid::new_v4()));
    fs::create_dir(&directory)?;
    let (music, voice) = (directory.join("music.mov"), directory.join("voice.mov"));
    make_clip(&ffmpeg, 440, None, &music)?;
    make_clip(&ffmpeg, 1_000, Some("gte(mod(t,1),0.5)"), &voice)?;
    let (mut project, sequence_id, tracks) = project(&music, &voice)?;
    let output = directory.join("mix.mp4");
    let tools = (&ffmpeg, &ffprobe);
    let dry_mix = export_mix(tools, &project, sequence_id, &output)?;
    let dry_music = export_music(tools, &project, (sequence_id, &tracks), &output)?;
    let ducking = Ducking {
        depth_db: 12.0,
        threshold_db: -40.0,
        fade_ms: 50.0,
    };
    CommandEngine::execute_transaction(
        &mut project,
        "Ducking",
        vec![
            Command::Audio(AudioCommand::SetTrackDucking {
                sequence_id,
                track_id: tracks.voice,
                voice: true,
                ducking: None,
            }),
            Command::Audio(AudioCommand::SetTrackDucking {
                sequence_id,
                track_id: tracks.music,
                voice: false,
                ducking: Some(ducking),
            }),
        ],
    )?;
    let wet_mix = export_mix(tools, &project, sequence_id, &output)?;
    let wet_music = export_music(tools, &project, (sequence_id, &tracks), &output)?;
    for (name, wet, dry) in [
        ("mix", &wet_mix, &dry_mix),
        ("music", &wet_music, &dry_music),
    ] {
        let (speech, gaps) = ducked_db(wet, dry);
        assert!(
            (speech + 12.0).abs() < 0.5,
            "{name}: {speech} dB under speech"
        );
        assert!(gaps.abs() < 0.5, "{name}: {gaps} dB between speech");
    }
    fs::remove_dir_all(&directory)?;
    Ok(())
}
