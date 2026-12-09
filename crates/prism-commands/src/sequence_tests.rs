//! Renaming and deleting sequences.

use super::hold_tests::{TestResult, fixture};
use super::{Command, CommandEngine, CommandError, Event};
use prism_core::SequenceId;
use prism_project::{AudioClipType, ClipBlendMode, TrackAudio};

#[test]
fn a_sequence_is_renamed_with_undo() -> TestResult {
    let mut fixture = fixture()?;
    let rename = |name: &str| Command::RenameSequence {
        sequence_id: fixture.sequence_id,
        name: name.to_owned(),
    };
    let outcome =
        CommandEngine::execute_transaction(&mut fixture.project, "Rename", vec![rename("Cut 2")])?;
    assert_eq!(
        outcome.events,
        vec![Event::SequenceRenamed {
            id: fixture.sequence_id
        }]
    );
    assert_eq!(
        fixture.project.sequences[&fixture.sequence_id].name,
        "Cut 2"
    );
    outcome.undo.apply(&mut fixture.project)?;
    assert_ne!(
        fixture.project.sequences[&fixture.sequence_id].name,
        "Cut 2"
    );
    assert_eq!(
        CommandEngine::execute(&mut fixture.project, rename("  ")),
        Err(CommandError::EmptyField { field: "name" })
    );
    assert_eq!(
        CommandEngine::execute(
            &mut fixture.project,
            Command::RenameSequence {
                sequence_id: SequenceId::new(),
                name: "Lost".to_owned(),
            }
        ),
        Err(CommandError::SequenceNotFound)
    );
    Ok(())
}

#[test]
fn deleting_a_sequence_takes_what_belonged_to_it() -> TestResult {
    let mut fixture = fixture()?;
    let project = &mut fixture.project;
    project.set_clip_audio_type(fixture.sound, Some(AudioClipType::Music));
    project.set_clip_blend_mode(fixture.clip, ClipBlendMode::Screen);
    project.set_master_gain(fixture.sequence_id, 0.5);
    project.set_track_audio(
        fixture.audio,
        TrackAudio {
            gain: 0.5,
            ..TrackAudio::default()
        },
    );
    project.set_sync_locked(fixture.video, false);
    // Locked tracks go too: the whole sequence is being removed.
    CommandEngine::execute(
        project,
        Command::SetTrackLocked {
            sequence_id: fixture.sequence_id,
            track_id: fixture.audio,
            locked: true,
        },
    )?;
    let media = project.media.len();

    let outcome = CommandEngine::execute_transaction(
        project,
        "Delete sequence",
        vec![Command::DeleteSequence {
            sequence_id: fixture.sequence_id,
        }],
    )?;
    assert_eq!(
        outcome.events,
        vec![Event::SequenceDeleted {
            id: fixture.sequence_id,
            clip_count: 2,
        }]
    );
    assert!(project.sequences.is_empty());
    assert!(project.clip_audio_types().is_empty());
    assert_eq!(project.clip_blend_mode(fixture.clip), ClipBlendMode::Normal);
    assert!((project.master_gain(fixture.sequence_id) - 1.0).abs() < f32::EPSILON);
    assert_eq!(project.track_audio(fixture.audio), TrackAudio::default());
    assert!(project.is_sync_locked(fixture.video));
    assert_eq!(project.sequence_canvases().count(), 0);
    assert_eq!(project.media.len(), media, "media stays");

    outcome.undo.apply(project)?;
    assert_eq!(project.sequences.len(), 1);
    assert_eq!(
        project.clip_audio_type(fixture.sound),
        Some(AudioClipType::Music)
    );
    assert_eq!(project.clip_blend_mode(fixture.clip), ClipBlendMode::Screen);
    assert!((project.master_gain(fixture.sequence_id) - 0.5).abs() < f32::EPSILON);
    assert!(!project.is_sync_locked(fixture.video));
    assert_eq!(
        CommandEngine::execute(
            project,
            Command::DeleteSequence {
                sequence_id: SequenceId::new(),
            }
        ),
        Err(CommandError::SequenceNotFound)
    );
    Ok(())
}
