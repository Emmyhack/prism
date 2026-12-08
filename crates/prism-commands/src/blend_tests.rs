//! Blend modes on video clips.

use super::hold_tests::{Fixture, TestResult, fixture, s};
use super::{Command, CommandEngine, CommandError, Event, PasteMode};
use prism_core::{ClipId, TrackId};
use prism_project::ClipBlendMode;

fn blend(fixture: &Fixture, track: TrackId, clip: ClipId, mode: ClipBlendMode) -> Command {
    Command::SetClipBlendMode {
        sequence_id: fixture.sequence_id,
        track_id: track,
        clip_id: clip,
        mode,
    }
}

#[test]
fn a_video_clip_takes_a_blend_mode_with_undo() -> TestResult {
    let mut fixture = fixture()?;
    let command = blend(&fixture, fixture.video, fixture.clip, ClipBlendMode::Screen);
    let outcome = CommandEngine::execute_transaction(&mut fixture.project, "Blend", vec![command])?;
    assert_eq!(
        outcome.events,
        vec![Event::ClipBlendModeChanged {
            id: fixture.clip,
            mode: ClipBlendMode::Screen,
        }]
    );
    assert_eq!(
        fixture.project.clip_blend_mode(fixture.clip),
        ClipBlendMode::Screen
    );
    outcome.undo.apply(&mut fixture.project)?;
    assert_eq!(
        fixture.project.clip_blend_mode(fixture.clip),
        ClipBlendMode::Normal
    );

    // Normal is the absence of an entry.
    let command = blend(&fixture, fixture.video, fixture.clip, ClipBlendMode::Add);
    CommandEngine::execute(&mut fixture.project, command)?;
    let command = blend(&fixture, fixture.video, fixture.clip, ClipBlendMode::Normal);
    CommandEngine::execute(&mut fixture.project, command)?;
    assert!(fixture.project.clip_blend_modes().is_empty());

    let command = blend(
        &fixture,
        fixture.audio,
        fixture.sound,
        ClipBlendMode::Multiply,
    );
    assert_eq!(
        CommandEngine::execute(&mut fixture.project, command),
        Err(CommandError::InvalidClipEffects(
            "blend modes apply to video clips"
        ))
    );
    CommandEngine::execute(
        &mut fixture.project,
        Command::SetTrackLocked {
            sequence_id: fixture.sequence_id,
            track_id: fixture.video,
            locked: true,
        },
    )?;
    let command = blend(
        &fixture,
        fixture.video,
        fixture.clip,
        ClipBlendMode::Overlay,
    );
    assert_eq!(
        CommandEngine::execute(&mut fixture.project, command),
        Err(CommandError::TrackLocked)
    );
    Ok(())
}

#[test]
fn edits_carry_the_blend_mode_by_clip() -> TestResult {
    let mut fixture = fixture()?;
    let mode = ClipBlendMode::Multiply;
    let command = blend(&fixture, fixture.video, fixture.clip, mode);
    CommandEngine::execute(&mut fixture.project, command)?;

    let right = ClipId::new();
    CommandEngine::execute(
        &mut fixture.project,
        Command::SplitClip {
            sequence_id: fixture.sequence_id,
            track_id: fixture.video,
            clip_id: fixture.clip,
            right_clip_id: right,
            timeline_position: s(1),
            linked_ids: Vec::new(),
            new_link_id: None,
        },
    )?;
    assert_eq!(fixture.project.clip_blend_mode(right), mode);

    let copy = ClipId::new();
    CommandEngine::execute(
        &mut fixture.project,
        Command::DuplicateClip {
            sequence_id: fixture.sequence_id,
            track_id: fixture.video,
            clip_id: right,
            new_clip_id: copy,
            timeline_start: s(10),
            linked_ids: Vec::new(),
            new_link_id: None,
        },
    )?;
    assert_eq!(fixture.project.clip_blend_mode(copy), mode);
    let payload = super::copy_clips(
        &fixture.project,
        fixture.sequence_id,
        &[super::ClipRef {
            track_id: fixture.video,
            clip_id: copy,
        }],
    )?;
    assert_eq!(payload.clips[0].blend_mode, mode);
    let pasted = ClipId::new();
    CommandEngine::execute(
        &mut fixture.project,
        Command::PasteClips {
            sequence_id: fixture.sequence_id,
            payload,
            time: s(20),
            base_track_id: fixture.video,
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
    assert_eq!(fixture.project.clip_blend_mode(pasted), mode);

    CommandEngine::execute(
        &mut fixture.project,
        Command::DeleteClip {
            sequence_id: fixture.sequence_id,
            track_id: fixture.video,
            clip_id: pasted,
        },
    )?;
    assert_eq!(
        fixture.project.clip_blend_mode(pasted),
        ClipBlendMode::Normal
    );
    assert_eq!(fixture.project.clip_blend_modes().len(), 3);
    Ok(())
}
