//! Audio clip effects: range checks, audio clips only, and carried by split,
//! duplicate and the clipboard.

use crate::{ClipRef, Command, CommandEngine, copy_clips};
use prism_core::{ClipId, MediaAssetId, SequenceId, TrackId};
use prism_project::{AudioEffect, AudioEffectKind, Project, TrackKind};
use prism_timeline::RationalTime;

type TestResult<T = ()> = Result<T, Box<dyn std::error::Error>>;
type Fixture = (Project, SequenceId, [TrackId; 2], [ClipId; 2]);

/// A sequence with a 4 s clip on an audio track and one on a video track.
fn setup() -> TestResult<Fixture> {
    let mut project = Project::new("Audio effects");
    let (media_id, sequence_id, audio, video, clip_id, picture) = (
        MediaAssetId::new(),
        SequenceId::new(),
        TrackId::new(),
        TrackId::new(),
        ClipId::new(),
        ClipId::new(),
    );
    let mut setup = vec![
        Command::ImportMedia {
            id: media_id,
            source_path: "/media/voice.wav".to_owned(),
        },
        Command::CreateSequence {
            id: sequence_id,
            name: "Main".to_owned(),
        },
    ];
    for (track, kind, clip) in [
        (audio, TrackKind::Audio, clip_id),
        (video, TrackKind::Video, picture),
    ] {
        setup.push(Command::CreateTrack {
            sequence_id,
            id: track,
            kind,
        });
        setup.push(Command::InsertClip {
            sequence_id,
            track_id: track,
            id: clip,
            media_id,
            timeline_start: RationalTime::ZERO,
            source_start: RationalTime::ZERO,
            source_duration: RationalTime::from_integer(4),
        });
    }
    CommandEngine::execute_transaction(&mut project, "Setup", setup)?;
    Ok((project, sequence_id, [audio, video], [clip_id, picture]))
}

#[test]
fn audio_effects_apply_to_audio_clips_and_travel_with_them() -> TestResult {
    let (mut project, sequence_id, [audio, video], [clip_id, picture]) = setup()?;
    let set = |track_id, clip_id, effects| Command::SetClipAudioEffects {
        sequence_id,
        track_id,
        clip_id,
        effects,
    };
    let chain = vec![
        AudioEffect::new(AudioEffectKind::HighPass { cutoff_hz: 100.0 }),
        AudioEffect {
            enabled: false,
            kind: AudioEffectKind::Compressor {
                threshold_db: -20.0,
                ratio: 4.0,
                makeup_db: 3.0,
            },
        },
    ];
    CommandEngine::execute(&mut project, set(audio, clip_id, chain.clone()))?;
    assert_eq!(project.clip_audio_effects(clip_id), chain.as_slice());
    // Video clips, out-of-range settings and too many effects are refused.
    assert!(CommandEngine::execute(&mut project, set(video, picture, chain.clone())).is_err());
    let loud = vec![AudioEffect::new(AudioEffectKind::Equalizer {
        low_db: 30.0,
        mid_db: 0.0,
        high_db: 0.0,
    })];
    assert!(CommandEngine::execute(&mut project, set(audio, clip_id, loud)).is_err());
    let many = vec![AudioEffect::new(AudioEffectKind::HighPass { cutoff_hz: 80.0 }); 9];
    assert!(CommandEngine::execute(&mut project, set(audio, clip_id, many)).is_err());

    // A split's right half and a duplicate carry the stack.
    let right = ClipId::new();
    CommandEngine::execute(
        &mut project,
        Command::SplitClip {
            sequence_id,
            track_id: audio,
            clip_id,
            right_clip_id: right,
            timeline_position: RationalTime::from_integer(2),
            linked_ids: Vec::new(),
            new_link_id: None,
        },
    )?;
    assert_eq!(project.clip_audio_effects(right), chain.as_slice());
    let copy = ClipId::new();
    CommandEngine::execute(
        &mut project,
        Command::DuplicateClip {
            sequence_id,
            track_id: audio,
            clip_id,
            new_clip_id: copy,
            timeline_start: RationalTime::from_integer(10),
            linked_ids: Vec::new(),
            new_link_id: None,
        },
    )?;
    assert_eq!(project.clip_audio_effects(copy), chain.as_slice());
    // The clipboard carries them too.
    let payload = copy_clips(
        &project,
        sequence_id,
        &[ClipRef {
            track_id: audio,
            clip_id,
        }],
    )?;
    assert_eq!(payload.clips[0].audio_effects, chain);
    // Deleting the clip drops its stack.
    CommandEngine::execute(
        &mut project,
        Command::DeleteClip {
            sequence_id,
            track_id: audio,
            clip_id: copy,
        },
    )?;
    assert!(project.clip_audio_effects(copy).is_empty());
    Ok(())
}
