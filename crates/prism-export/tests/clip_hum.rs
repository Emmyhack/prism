//! Opt-in check of `detect_clip_hum` (`docs/QUESTIONS.md`, "Hum
//! detection"): hum under noise is found at its frequency through real
//! decoding, even with a Hum Removal already on the clip, and clean audio
//! has none.

use prism_commands::{Command, CommandEngine};
use prism_core::{ClipId, MediaAssetId, SequenceId, TrackId};
use prism_export::detect_clip_hum;
use prism_project::{AudioEffect, AudioEffectKind, Project};
use prism_timeline::RationalTime;
use std::{fs, path::Path, path::PathBuf, process::Command as Process};
use uuid::Uuid;

type TestResult<T = ()> = Result<T, Box<dyn std::error::Error>>;

/// 5 s of noise in syllables, with hum at `hum` Hz and two harmonics.
fn recording(ffmpeg: &Path, output: &Path, hum: Option<f32>) -> TestResult {
    let buzz = hum.map_or_else(String::new, |hum| {
        format!("+0.02*sin(2*PI*{hum}*t)+0.01*sin(4*PI*{hum}*t)+0.007*sin(6*PI*{hum}*t)")
    });
    let status = Process::new(ffmpeg)
        .args(["-v", "error", "-y", "-f", "lavfi", "-i"])
        .arg(format!(
            "aevalsrc=0.2*(random(0)-0.5)*pow(0.5+0.5*sin(2*PI*3.3*t)\\,2){buzz}:s=48000:d=5"
        ))
        .args(["-af", "aformat=channel_layouts=stereo", "-c:a", "pcm_s16le"])
        .arg(output)
        .status()?;
    if !status.success() {
        return Err("ffmpeg could not make the recording".into());
    }
    Ok(())
}

#[test]
#[ignore = "requires PRISM_FFMPEG and PRISM_FFPROBE"]
fn hum_is_found_at_its_frequency_and_clean_audio_has_none() -> TestResult {
    let ffmpeg = PathBuf::from(std::env::var_os("PRISM_FFMPEG").ok_or("PRISM_FFMPEG is not set")?);
    let ffprobe =
        PathBuf::from(std::env::var_os("PRISM_FFPROBE").ok_or("PRISM_FFPROBE is not set")?);
    let directory = std::env::temp_dir().join(format!("prism-clip-hum-{}", Uuid::new_v4()));
    fs::create_dir(&directory)?;
    let sources = [Some(60.3), Some(50.0), None];
    let mut project = Project::new("Clip hum");
    let sequence_id = SequenceId::new();
    let mut commands = vec![Command::CreateSequence {
        id: sequence_id,
        name: "Main".to_owned(),
    }];
    let mut clips = Vec::new();
    for (index, hum) in sources.into_iter().enumerate() {
        let path = directory.join(format!("take-{index}.wav"));
        recording(&ffmpeg, &path, hum)?;
        let (media_id, track_id, id) = (MediaAssetId::new(), TrackId::new(), ClipId::new());
        commands.extend([
            Command::ImportMedia {
                id: media_id,
                source_path: path.to_string_lossy().into_owned(),
            },
            Command::CreateTrack {
                sequence_id,
                id: track_id,
                kind: prism_project::TrackKind::Audio,
            },
            Command::InsertClip {
                sequence_id,
                track_id,
                id,
                media_id,
                timeline_start: RationalTime::ZERO,
                source_start: RationalTime::ZERO,
                source_duration: RationalTime::new(5, 1)?,
            },
        ]);
        clips.push((id, hum));
    }
    CommandEngine::execute_transaction(&mut project, "Setup", commands)?;
    // The 50 Hz take already has a Hum Removal; the check hears past it.
    project.set_clip_audio_effects(
        clips[1].0,
        vec![AudioEffect::new(AudioEffectKind::HumRemoval {
            frequency_hz: 50.0,
            harmonics: 4.0,
            reduction_db: 60.0,
        })],
    );
    let tools = (ffmpeg.as_path(), ffprobe.as_path());
    for (clip, hum) in clips {
        let found = detect_clip_hum(tools, &project, sequence_id, clip, None)?;
        match hum {
            Some(hum) => {
                let found = found.ok_or(format!("no hum found at {hum} Hz"))?;
                assert!(
                    (found.frequency_hz - hum).abs() < 0.06,
                    "{hum} Hz found as {found:?}"
                );
                assert!(found.harmonics >= 2, "{found:?}");
            }
            None => assert_eq!(found, None, "clean audio"),
        }
    }
    assert_eq!(
        detect_clip_hum(tools, &project, sequence_id, ClipId::new(), None)?,
        None
    );
    fs::remove_dir_all(&directory)?;
    Ok(())
}
