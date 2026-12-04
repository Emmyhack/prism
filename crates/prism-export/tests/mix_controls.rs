//! Opt-in check that Task 8 mix controls reach exported audio through the
//! shared mix renderer.

use prism_audio::AudioAnalysis;
use prism_commands::{AudioCommand, Command, CommandEngine};
use prism_core::{ClipId, MediaAssetId, SequenceId, TrackId};
use prism_export::{BasicMp4Exporter, SequenceMp4ExportRequest};
use prism_media::FfmpegReferenceDecoder;
use prism_project::{Project, SequenceCanvas, TrackKind};
use prism_timeline::RationalTime;
use std::{fs, path::PathBuf};
use uuid::Uuid;

type TestResult<T = ()> = Result<T, Box<dyn std::error::Error>>;

struct Setup {
    project: Project,
    sequence_id: SequenceId,
    audio: TrackId,
    spare: TrackId,
}

/// One video clip and one audio clip (source 0.1-0.7 s) of the fixture, plus
/// an empty second audio track.
fn setup(fixture: &str) -> TestResult<Setup> {
    let mut project = Project::new("Mix controls");
    let (media_id, sequence_id) = (MediaAssetId::new(), SequenceId::new());
    let (video, audio, spare) = (TrackId::new(), TrackId::new(), TrackId::new());
    let mut commands = vec![
        Command::ImportMedia {
            id: media_id,
            source_path: fixture.to_owned(),
        },
        Command::CreateSequence {
            id: sequence_id,
            name: "Main".to_owned(),
        },
    ];
    for (id, kind) in [
        (video, TrackKind::Video),
        (audio, TrackKind::Audio),
        (spare, TrackKind::Audio),
    ] {
        commands.push(Command::CreateTrack {
            sequence_id,
            id,
            kind,
        });
    }
    for track_id in [video, audio] {
        commands.push(Command::InsertClip {
            sequence_id,
            track_id,
            id: ClipId::new(),
            media_id,
            timeline_start: RationalTime::ZERO,
            source_start: RationalTime::new(1, 10)?,
            source_duration: RationalTime::new(3, 5)?,
        });
    }
    CommandEngine::execute_transaction(&mut project, "Setup", commands)?;
    project.set_sequence_canvas(sequence_id, SequenceCanvas::new(320, 180)?)?;
    Ok(Setup {
        project,
        sequence_id,
        audio,
        spare,
    })
}

/// Exports and returns (has audio, decoded mono RMS).
fn export(
    tools: (&PathBuf, &PathBuf),
    setup: &Setup,
    directory: &std::path::Path,
    name: &str,
) -> TestResult<(bool, f32)> {
    let output = directory.join(format!("{name}.mp4"));
    let report = BasicMp4Exporter::new(tools.0, tools.1).export_sequence(
        &setup.project,
        setup.sequence_id,
        &SequenceMp4ExportRequest {
            width: 320,
            height: 180,
            frame_rate: RationalTime::new(30, 1)?,
            video_bitrate_kbps: 1_000,
            audio_bitrate_kbps: 192,
            output: output.clone(),
        },
    )?;
    let rms = if report.has_audio {
        let mono = FfmpegReferenceDecoder::new(tools.0)
            .decode_audio_mono_f32(&output, 0, 48_000, 28_800)?;
        AudioAnalysis::analyze(&mono).rms
    } else {
        0.0
    };
    fs::remove_file(&output)?;
    Ok((report.has_audio, rms))
}

fn audio(setup: &mut Setup, command: AudioCommand) -> TestResult {
    CommandEngine::execute(&mut setup.project, Command::Audio(command))?;
    Ok(())
}

#[test]
#[ignore = "requires PRISM_FFMPEG, PRISM_FFPROBE, and the generated media fixture"]
fn track_gain_and_solo_change_the_exported_mix() -> TestResult {
    let ffmpeg = PathBuf::from(std::env::var_os("PRISM_FFMPEG").ok_or("PRISM_FFMPEG is not set")?);
    let ffprobe =
        PathBuf::from(std::env::var_os("PRISM_FFPROBE").ok_or("PRISM_FFPROBE is not set")?);
    let fixture =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/media/av-ntsc-48k.mp4");
    let directory = std::env::temp_dir().join(format!("prism-mix-controls-{}", Uuid::new_v4()));
    fs::create_dir(&directory)?;
    let tools = (&ffmpeg, &ffprobe);
    let mut setup = setup(&fixture.to_string_lossy())?;
    let (sequence_id, track_id, spare) = (setup.sequence_id, setup.audio, setup.spare);

    let (has_audio, neutral) = export(tools, &setup, &directory, "neutral")?;
    assert!(has_audio && neutral > 0.01);

    audio(
        &mut setup,
        AudioCommand::SetTrackGain {
            sequence_id,
            track_id,
            gain: 0.5,
        },
    )?;
    let (_, halved) = export(tools, &setup, &directory, "halved")?;
    let ratio = halved / neutral;
    assert!(
        (ratio - 0.5).abs() < 0.01,
        "track gain 0.5 gave an RMS ratio of {ratio}"
    );

    // Soloing the empty track silences the clip's track: no audio stream.
    audio(
        &mut setup,
        AudioCommand::SetTrackSolo {
            sequence_id,
            track_id: spare,
            solo: true,
        },
    )?;
    let (has_audio, _) = export(tools, &setup, &directory, "soloed")?;
    assert!(!has_audio, "only the empty soloed track is audible");

    fs::remove_dir(&directory)?;
    Ok(())
}

#[test]
#[ignore = "requires PRISM_FFMPEG with h264_videotoolbox, PRISM_FFPROBE and the media fixture"]
fn non_gpl_h264_encoder_exports_the_same_picture() -> TestResult {
    let ffmpeg = PathBuf::from(std::env::var_os("PRISM_FFMPEG").ok_or("PRISM_FFMPEG is not set")?);
    let ffprobe =
        PathBuf::from(std::env::var_os("PRISM_FFPROBE").ok_or("PRISM_FFPROBE is not set")?);
    let listing = std::process::Command::new(&ffmpeg)
        .args(["-hide_banner", "-encoders"])
        .output()?;
    let listing = String::from_utf8_lossy(&listing.stdout);
    if prism_media::select_h264_encoder(&listing, Some("h264_videotoolbox")).is_none() {
        eprintln!("skipped: this FFmpeg has no h264_videotoolbox");
        return Ok(());
    }
    let fixture =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/media/av-ntsc-48k.mp4");
    let directory = std::env::temp_dir().join(format!("prism-lgpl-h264-{}", Uuid::new_v4()));
    fs::create_dir(&directory)?;
    let setup = setup(&fixture.to_string_lossy())?;
    let mut frames = Vec::new();
    for encoder in [
        prism_media::H264Encoder::X264,
        prism_media::H264Encoder::VideoToolbox,
    ] {
        let output = directory.join(format!("{}.mp4", encoder.ffmpeg_name()));
        let report = BasicMp4Exporter::new(&ffmpeg, &ffprobe)
            .with_h264_encoder(encoder)
            .export_sequence(
                &setup.project,
                setup.sequence_id,
                &SequenceMp4ExportRequest {
                    width: 320,
                    height: 180,
                    frame_rate: RationalTime::new(30, 1)?,
                    video_bitrate_kbps: 2_000,
                    audio_bitrate_kbps: 192,
                    output: output.clone(),
                },
            )?;
        assert!(report.has_video && report.has_audio);
        let metadata = prism_media::FfprobeInspector::new(&ffprobe).inspect(&output)?;
        assert!(
            metadata
                .streams
                .iter()
                .any(|stream| stream.codec.as_deref() == Some("h264"))
        );
        frames.push(
            FfmpegReferenceDecoder::new(&ffmpeg)
                .decode_video_frame_rgba(&output, 0, RationalTime::new(1, 2)?, 320, 180)?
                .rgba,
        );
    }
    #[allow(clippy::cast_precision_loss)]
    let mean_difference = frames[0]
        .iter()
        .zip(&frames[1])
        .map(|(a, b)| f64::from(a.abs_diff(*b)))
        .sum::<f64>()
        / frames[0].len() as f64;
    eprintln!("lgpl-h264 mean_pixel_difference={mean_difference:.3}");
    assert!(
        mean_difference < 6.0,
        "VideoToolbox picture differs by {mean_difference:.3}"
    );
    fs::remove_dir_all(directory)?;
    Ok(())
}

#[test]
#[ignore = "requires PRISM_FFMPEG, PRISM_FFPROBE, and the generated media fixture"]
fn audio_clip_effects_change_the_exported_mix() -> TestResult {
    let ffmpeg = PathBuf::from(std::env::var_os("PRISM_FFMPEG").ok_or("PRISM_FFMPEG is not set")?);
    let ffprobe =
        PathBuf::from(std::env::var_os("PRISM_FFPROBE").ok_or("PRISM_FFPROBE is not set")?);
    let fixture =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/media/av-ntsc-48k.mp4");
    let directory = std::env::temp_dir().join(format!("prism-clip-fx-{}", Uuid::new_v4()));
    fs::create_dir(&directory)?;
    let tools = (&ffmpeg, &ffprobe);
    let mut setup = setup(&fixture.to_string_lossy())?;
    let (sequence_id, track_id) = (setup.sequence_id, setup.audio);
    let clip_id = setup
        .project
        .sequences
        .get(&sequence_id)
        .ok_or("no sequence")?
        .tracks
        .iter()
        .find(|track| track.id == track_id)
        .and_then(|track| track.clips.first())
        .ok_or("no audio clip")?
        .id;
    let (_, neutral) = export(tools, &setup, &directory, "neutral")?;
    // The fixture is a 1 kHz sine: the mid bell at -12 dB sits on it.
    let effects = |enabled| {
        vec![prism_project::AudioEffect {
            enabled,
            kind: prism_project::AudioEffectKind::Equalizer {
                low_db: 0.0,
                mid_db: -12.0,
                high_db: 0.0,
            },
        }]
    };
    CommandEngine::execute(
        &mut setup.project,
        Command::SetClipAudioEffects {
            sequence_id,
            track_id,
            clip_id,
            effects: effects(true),
        },
    )?;
    let (_, cut) = export(tools, &setup, &directory, "cut")?;
    let ratio = cut / neutral;
    assert!(
        (ratio - 10.0_f32.powf(-12.0 / 20.0)).abs() < 0.03,
        "a -12 dB bell on the tone gave an RMS ratio of {ratio}"
    );
    let key = |time, value| Command::SetClipKeyframe {
        sequence_id,
        track_id,
        clip_id,
        property: prism_project::AnimatedProperty::Effect {
            effect: 0,
            setting: 1,
        },
        time,
        value,
        interpolation: prism_project::KeyframeInterpolation::Linear,
    };
    CommandEngine::execute_transaction(
        &mut setup.project,
        "Animate EQ",
        vec![
            key(RationalTime::ZERO, 0.0),
            key(RationalTime::new(3, 10)?, -12.0),
        ],
    )?;
    let (_, automated) = export(tools, &setup, &directory, "automated")?;
    assert!(
        automated > cut * 1.5 && automated < neutral * 0.8,
        "automated EQ should sit between the static mixes: {cut}, {automated}, {neutral}"
    );
    // Bypassed, the export is unchanged.
    CommandEngine::execute(
        &mut setup.project,
        Command::SetClipAudioEffects {
            sequence_id,
            track_id,
            clip_id,
            effects: effects(false),
        },
    )?;
    let (_, bypassed) = export(tools, &setup, &directory, "bypassed")?;
    assert!((bypassed - neutral).abs() < 1e-6, "{bypassed} vs {neutral}");
    fs::remove_dir(&directory)?;
    Ok(())
}
