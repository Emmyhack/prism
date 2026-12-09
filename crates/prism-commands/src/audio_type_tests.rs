//! Types on audio clips (Dialogue, Music, SFX, Ambience).

use super::hold_tests::{Fixture, TestResult, fixture, s};
use super::{Command, CommandEngine, CommandError, Event, PasteMode};
use prism_core::{ClipId, TrackId};
use prism_project::AudioClipType;

fn tag(fixture: &Fixture, track: TrackId, clip: ClipId, kind: Option<AudioClipType>) -> Command {
    Command::SetClipAudioType {
        sequence_id: fixture.sequence_id,
        track_id: track,
        clip_id: clip,
        kind,
    }
}

#[test]
fn an_audio_clip_takes_a_type_with_undo() -> TestResult {
    let mut fixture = fixture()?;
    let command = tag(
        &fixture,
        fixture.audio,
        fixture.sound,
        Some(AudioClipType::Dialogue),
    );
    let outcome = CommandEngine::execute_transaction(&mut fixture.project, "Type", vec![command])?;
    assert_eq!(
        outcome.events,
        vec![Event::ClipAudioTypeChanged {
            id: fixture.sound,
            kind: Some(AudioClipType::Dialogue),
        }]
    );
    assert_eq!(
        fixture.project.clip_audio_type(fixture.sound),
        Some(AudioClipType::Dialogue)
    );
    outcome.undo.apply(&mut fixture.project)?;
    assert_eq!(fixture.project.clip_audio_type(fixture.sound), None);

    // Clearing removes the entry.
    let command = tag(
        &fixture,
        fixture.audio,
        fixture.sound,
        Some(AudioClipType::Music),
    );
    CommandEngine::execute(&mut fixture.project, command)?;
    let command = tag(&fixture, fixture.audio, fixture.sound, None);
    CommandEngine::execute(&mut fixture.project, command)?;
    assert!(fixture.project.clip_audio_types().is_empty());

    let command = tag(
        &fixture,
        fixture.video,
        fixture.clip,
        Some(AudioClipType::Sfx),
    );
    assert_eq!(
        CommandEngine::execute(&mut fixture.project, command),
        Err(CommandError::InvalidClipEffects(
            "audio types apply to audio clips"
        ))
    );
    CommandEngine::execute(
        &mut fixture.project,
        Command::SetTrackLocked {
            sequence_id: fixture.sequence_id,
            track_id: fixture.audio,
            locked: true,
        },
    )?;
    let command = tag(
        &fixture,
        fixture.audio,
        fixture.sound,
        Some(AudioClipType::Ambience),
    );
    assert_eq!(
        CommandEngine::execute(&mut fixture.project, command),
        Err(CommandError::TrackLocked)
    );
    Ok(())
}

#[test]
fn edits_carry_the_audio_type_by_clip() -> TestResult {
    let mut fixture = fixture()?;
    let kind = Some(AudioClipType::Sfx);
    let command = tag(&fixture, fixture.audio, fixture.sound, kind);
    CommandEngine::execute(&mut fixture.project, command)?;

    let right = ClipId::new();
    CommandEngine::execute(
        &mut fixture.project,
        Command::SplitClip {
            sequence_id: fixture.sequence_id,
            track_id: fixture.audio,
            clip_id: fixture.sound,
            right_clip_id: right,
            timeline_position: s(1),
            linked_ids: Vec::new(),
            new_link_id: None,
        },
    )?;
    assert_eq!(fixture.project.clip_audio_type(right), kind);

    let copy = ClipId::new();
    CommandEngine::execute(
        &mut fixture.project,
        Command::DuplicateClip {
            sequence_id: fixture.sequence_id,
            track_id: fixture.audio,
            clip_id: right,
            new_clip_id: copy,
            timeline_start: s(10),
            linked_ids: Vec::new(),
            new_link_id: None,
        },
    )?;
    assert_eq!(fixture.project.clip_audio_type(copy), kind);
    let payload = super::copy_clips(
        &fixture.project,
        fixture.sequence_id,
        &[super::ClipRef {
            track_id: fixture.audio,
            clip_id: copy,
        }],
    )?;
    assert_eq!(payload.clips[0].audio_type, kind);
    let pasted = ClipId::new();
    CommandEngine::execute(
        &mut fixture.project,
        Command::PasteClips {
            sequence_id: fixture.sequence_id,
            payload,
            time: s(20),
            base_track_id: fixture.audio,
            mode: PasteMode::Overwrite,
            clip_ids: vec![super::LinkedClipId {
                clip_id: copy,
                new_clip_id: pasted,
            }],
            link_ids: Vec::new(),
            split_ids: Vec::new(),
            split_link_ids: Vec::new(),
        },
    )?;
    assert_eq!(fixture.project.clip_audio_type(pasted), kind);

    CommandEngine::execute(
        &mut fixture.project,
        Command::DeleteClip {
            sequence_id: fixture.sequence_id,
            track_id: fixture.audio,
            clip_id: pasted,
        },
    )?;
    assert_eq!(fixture.project.clip_audio_type(pasted), None);
    assert_eq!(fixture.project.clip_audio_types().len(), 3);
    Ok(())
}
