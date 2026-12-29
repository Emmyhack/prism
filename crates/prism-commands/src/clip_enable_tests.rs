//! Clip Enable (`docs/QUESTIONS.md`, "Clip Enable (#682)").

use super::hold_tests::{TestResult, fixture, s};
use super::{Command, CommandEngine, CommandError, Event, PasteMode};
use prism_core::ClipId;

#[test]
fn clips_are_disabled_together_with_undo_and_locked_tracks_refuse() -> TestResult {
    let mut fixture = fixture()?;
    let both = vec![fixture.clip, fixture.sound];
    let outcome = CommandEngine::execute_transaction(
        &mut fixture.project,
        "Disable",
        vec![Command::SetClipsEnabled {
            sequence_id: fixture.sequence_id,
            clip_ids: both.clone(),
            enabled: false,
        }],
    )?;
    assert_eq!(
        outcome.events,
        vec![Event::ClipsEnabledChanged {
            ids: both.clone(),
            enabled: false,
        }]
    );
    assert!(!fixture.project.clip_enabled(fixture.clip));
    assert!(!fixture.project.clip_enabled(fixture.sound));
    outcome.undo.apply(&mut fixture.project)?;
    assert!(fixture.project.disabled_clips().is_empty());

    assert_eq!(
        CommandEngine::execute(
            &mut fixture.project,
            Command::SetClipsEnabled {
                sequence_id: fixture.sequence_id,
                clip_ids: vec![ClipId::new()],
                enabled: false,
            },
        ),
        Err(CommandError::ClipNotFound)
    );
    CommandEngine::execute(
        &mut fixture.project,
        Command::SetTrackLocked {
            sequence_id: fixture.sequence_id,
            track_id: fixture.audio,
            locked: true,
        },
    )?;
    assert_eq!(
        CommandEngine::execute(
            &mut fixture.project,
            Command::SetClipsEnabled {
                sequence_id: fixture.sequence_id,
                clip_ids: both,
                enabled: false,
            },
        ),
        Err(CommandError::TrackLocked)
    );
    assert!(
        fixture.project.clip_enabled(fixture.clip),
        "nothing changes when any clip is refused"
    );
    Ok(())
}

#[test]
fn split_duplicate_and_paste_keep_a_clip_disabled() -> TestResult {
    let mut fixture = fixture()?;
    CommandEngine::execute(
        &mut fixture.project,
        Command::SetClipsEnabled {
            sequence_id: fixture.sequence_id,
            clip_ids: vec![fixture.clip],
            enabled: false,
        },
    )?;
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
    assert!(!fixture.project.clip_enabled(right), "split");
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
    assert!(!fixture.project.clip_enabled(copy), "duplicate");
    let payload = super::copy_clips(
        &fixture.project,
        fixture.sequence_id,
        &[super::ClipRef {
            track_id: fixture.video,
            clip_id: copy,
        }],
    )?;
    assert!(!payload.clips[0].enabled);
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
    assert!(!fixture.project.clip_enabled(pasted), "paste");
    CommandEngine::execute(
        &mut fixture.project,
        Command::DeleteClip {
            sequence_id: fixture.sequence_id,
            track_id: fixture.video,
            clip_id: pasted,
        },
    )?;
    assert!(
        !fixture.project.disabled_clips().contains(&pasted),
        "a deleted clip's setting goes with it"
    );
    Ok(())
}

/// Found while adding Clip Enable: a split's right half lost its frame
/// sampling and Maintain Audio Pitch, which every other clip setting keeps.
#[test]
fn a_split_keeps_frame_sampling_and_pitch() -> TestResult {
    let mut fixture = fixture()?;
    CommandEngine::execute_transaction(
        &mut fixture.project,
        "Look",
        vec![
            Command::SetClipFrameSampling {
                sequence_id: fixture.sequence_id,
                track_id: fixture.video,
                clip_id: fixture.clip,
                sampling: prism_project::FrameSampling::Blend,
            },
            Command::SetClipMaintainPitch {
                sequence_id: fixture.sequence_id,
                track_id: fixture.audio,
                clip_id: fixture.sound,
                maintain: false,
            },
        ],
    )?;
    let (right, tail) = (ClipId::new(), ClipId::new());
    for (track_id, clip_id, right_clip_id) in [
        (fixture.video, fixture.clip, right),
        (fixture.audio, fixture.sound, tail),
    ] {
        CommandEngine::execute(
            &mut fixture.project,
            Command::SplitClip {
                sequence_id: fixture.sequence_id,
                track_id,
                clip_id,
                right_clip_id,
                timeline_position: s(1),
                linked_ids: Vec::new(),
                new_link_id: None,
            },
        )?;
    }
    assert_eq!(
        fixture.project.clip_frame_sampling(right),
        prism_project::FrameSampling::Blend
    );
    assert!(!fixture.project.clip_maintains_pitch(tail));
    Ok(())
}
