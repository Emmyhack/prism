//! Opt-in check of `measure_clip_loudness` (`docs/QUESTIONS.md`, "Match
//! loudness"): a clip measures as it sounds on its own, whatever the track,
//! master, mute and solo controls say, and its own gain counts.

use prism_commands::{AudioCommand, Command, CommandEngine};
use prism_core::{ClipId, MediaAssetId, SequenceId, TrackId};
use prism_export::measure_clip_loudness;
use prism_project::{AnimatedProperty, KeyframeInterpolation, Project};
use prism_timeline::RationalTime;
use std::{fs, path::Path, path::PathBuf, process::Command as Process};
use uuid::Uuid;

type TestResult<T = ()> = Result<T, Box<dyn std::error::Error>>;

/// A 4 s 1 kHz tone at `volume`, stereo PCM.
fn tone(ffmpeg: &Path, output: &Path, volume: f32) -> TestResult {
    let status = Process::new(ffmpeg)
        .args(["-v", "error", "-y", "-f", "lavfi", "-i"])
        .arg("sine=f=1000:d=4:r=48000")
        .arg("-af")
        .arg(format!("volume={volume},aformat=channel_layouts=stereo"))
        .args(["-c:a", "pcm_s16le"])
        .arg(output)
        .status()?;
    if !status.success() {
        return Err("ffmpeg could not make the tone".into());
    }
    Ok(())
}

#[test]
#[ignore = "requires PRISM_FFMPEG and PRISM_FFPROBE"]
#[allow(clippy::too_many_lines)]
fn a_clip_measures_as_it_sounds_on_its_own() -> TestResult {
    let ffmpeg = PathBuf::from(std::env::var_os("PRISM_FFMPEG").ok_or("PRISM_FFMPEG is not set")?);
    let ffprobe =
        PathBuf::from(std::env::var_os("PRISM_FFPROBE").ok_or("PRISM_FFPROBE is not set")?);
    let directory = std::env::temp_dir().join(format!("prism-clip-loudness-{}", Uuid::new_v4()));
    fs::create_dir(&directory)?;
    let (quiet_path, loud_path) = (directory.join("quiet.wav"), directory.join("loud.wav"));
    tone(&ffmpeg, &quiet_path, 0.1)?;
    tone(&ffmpeg, &loud_path, 0.8)?;

    let mut project = Project::new("Clip loudness");
    let sequence_id = SequenceId::new();
    let (quiet_media, loud_media) = (MediaAssetId::new(), MediaAssetId::new());
    let (first, second) = (TrackId::new(), TrackId::new());
    let (quiet, loud) = (ClipId::new(), ClipId::new());
    let mut commands = vec![
        Command::ImportMedia {
            id: quiet_media,
            source_path: quiet_path.to_string_lossy().into_owned(),
        },
        Command::ImportMedia {
            id: loud_media,
            source_path: loud_path.to_string_lossy().into_owned(),
        },
        Command::CreateSequence {
            id: sequence_id,
            name: "Main".to_owned(),
        },
    ];
    for id in [first, second] {
        commands.push(Command::CreateTrack {
            sequence_id,
            id,
            kind: prism_project::TrackKind::Audio,
        });
    }
    for (track_id, id, media_id) in [(first, quiet, quiet_media), (second, loud, loud_media)] {
        commands.push(Command::InsertClip {
            sequence_id,
            track_id,
            id,
            media_id,
            timeline_start: RationalTime::new(1, 1)?,
            source_start: RationalTime::ZERO,
            source_duration: RationalTime::new(4, 1)?,
        });
    }
    CommandEngine::execute_transaction(&mut project, "Setup", commands)?;
    let tools = (ffmpeg.as_path(), ffprobe.as_path());
    let measure = |project: &Project, clip| -> TestResult<f64> {
        measure_clip_loudness(tools, project, sequence_id, clip, None)?
            .ok_or_else(|| "the clip measured silent".into())
    };

    let quiet_lufs = measure(&project, quiet)?;
    let loud_lufs = measure(&project, loud)?;
    // 0.8 against 0.1: 18.1 dB apart; the loud tone does not leak into the
    // quiet one's measurement although they overlap.
    assert!(
        (loud_lufs - quiet_lufs - 18.06).abs() < 0.1,
        "{quiet_lufs} vs {loud_lufs}"
    );

    // Track gain, master gain, a mute and another track's solo change the
    // mix, not the clip.
    CommandEngine::execute_transaction(
        &mut project,
        "Mix",
        vec![
            Command::Audio(AudioCommand::SetTrackGain {
                sequence_id,
                track_id: first,
                gain: 0.25,
            }),
            Command::Audio(AudioCommand::SetMasterGain {
                sequence_id,
                gain: 2.0,
            }),
            Command::Audio(AudioCommand::SetTrackSolo {
                sequence_id,
                track_id: second,
                solo: true,
            }),
            Command::SetTrackMuted {
                sequence_id,
                track_id: first,
                muted: true,
            },
        ],
    )?;
    let mixed = measure(&project, quiet)?;
    assert!((mixed - quiet_lufs).abs() < 0.01, "{mixed} vs {quiet_lufs}");

    // The clip's own gain counts: half is 6 dB down.
    CommandEngine::execute_transaction(
        &mut project,
        "Clip gain",
        vec![Command::SetClipKeyframe {
            sequence_id,
            track_id: first,
            clip_id: quiet,
            property: AnimatedProperty::AudioGain,
            time: RationalTime::ZERO,
            value: 0.5,
            interpolation: KeyframeInterpolation::Linear,
        }],
    )?;
    let halved = measure(&project, quiet)?;
    assert!(
        (quiet_lufs - halved - 6.02).abs() < 0.05,
        "{quiet_lufs} vs {halved}"
    );
    // Unknown clips are None.
    assert!(measure_clip_loudness(tools, &project, sequence_id, ClipId::new(), None)?.is_none());
    fs::remove_dir_all(&directory)?;
    Ok(())
}
