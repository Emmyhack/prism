//! Nested sequences: one sequence shown as a clip inside another.

use super::hold_tests::{Fixture, TestResult, fixture, s};
use super::{Command, CommandEngine, CommandError, Event};
use prism_core::{ClipId, MediaAssetId, SequenceId, TrackId};
use prism_project::{TrackKind, nested_sequence_path};

/// A second sequence "B" with one video track, nested as media.
fn nested(fixture: &mut Fixture) -> Result<(SequenceId, TrackId, MediaAssetId), CommandError> {
    let (inner, track, nest) = (SequenceId::new(), TrackId::new(), MediaAssetId::new());
    let outcome = CommandEngine::execute_transaction(
        &mut fixture.project,
        "Nest",
        vec![
            Command::CreateSequence {
                id: inner,
                name: "B".to_owned(),
            },
            Command::CreateTrack {
                sequence_id: inner,
                id: track,
                kind: TrackKind::Video,
            },
            Command::NestSequence {
                id: nest,
                sequence_id: inner,
            },
        ],
    )?;
    assert_eq!(
        outcome.events.last(),
        Some(&Event::SequenceNested {
            id: nest,
            sequence_id: inner
        })
    );
    Ok((inner, track, nest))
}

fn insert(sequence_id: SequenceId, track_id: TrackId, media_id: MediaAssetId) -> Command {
    Command::InsertClip {
        sequence_id,
        track_id,
        id: ClipId::new(),
        media_id,
        timeline_start: s(10),
        source_start: s(0),
        source_duration: s(2),
    }
}

#[test]
fn a_sequence_nests_in_another_but_never_in_itself() -> TestResult {
    let mut fixture = fixture()?;
    let (inner, inner_track, nest) = nested(&mut fixture)?;
    let main = fixture.sequence_id;
    let asset = &fixture.project.media[&nest];
    assert_eq!(asset.source_path, nested_sequence_path(inner));
    assert_eq!(asset.nested_sequence(), Some(inner));

    CommandEngine::execute(&mut fixture.project, insert(main, fixture.video, nest))?;
    assert!(fixture.project.sequence_contains(main, inner));

    // B inside itself, or Main inside B (which is inside Main), is a loop.
    let refused = CommandEngine::execute(&mut fixture.project, insert(inner, inner_track, nest));
    assert!(matches!(refused, Err(CommandError::Invariant(ref m)) if m.contains("itself")));
    let outer = MediaAssetId::new();
    CommandEngine::execute(
        &mut fixture.project,
        Command::NestSequence {
            id: outer,
            sequence_id: main,
        },
    )?;
    let refused = CommandEngine::execute(&mut fixture.project, insert(inner, inner_track, outer));
    assert!(matches!(refused, Err(CommandError::Invariant(ref m)) if m.contains("itself")));

    // One nest per sequence, and only for sequences that exist.
    let again = |sequence_id| Command::NestSequence {
        id: MediaAssetId::new(),
        sequence_id,
    };
    assert_eq!(
        CommandEngine::execute(&mut fixture.project, again(inner)),
        Err(CommandError::DuplicateMediaPath)
    );
    assert_eq!(
        CommandEngine::execute(&mut fixture.project, again(SequenceId::new())),
        Err(CommandError::SequenceNotFound)
    );
    Ok(())
}

#[test]
fn a_nested_sequence_stays_until_its_clips_go() -> TestResult {
    let mut fixture = fixture()?;
    let (inner, _, nest) = nested(&mut fixture)?;
    let main = fixture.sequence_id;
    let command = insert(main, fixture.video, nest);
    let Command::InsertClip { id: clip, .. } = command else {
        return Err("not an insert".into());
    };
    CommandEngine::execute(&mut fixture.project, command)?;
    let delete = || Command::DeleteSequence { sequence_id: inner };
    assert!(matches!(
        CommandEngine::execute(&mut fixture.project, delete()),
        Err(CommandError::InvalidNest(_))
    ));
    CommandEngine::execute(
        &mut fixture.project,
        Command::DeleteClip {
            sequence_id: main,
            track_id: fixture.video,
            clip_id: clip,
        },
    )?;
    CommandEngine::execute(&mut fixture.project, delete())?;
    assert!(
        !fixture.project.media.contains_key(&nest),
        "the nest goes too"
    );
    Ok(())
}

#[test]
fn nests_are_not_imported_relinked_or_proxied() -> TestResult {
    let mut fixture = fixture()?;
    let (inner, _, nest) = nested(&mut fixture)?;
    let refusals = [
        Command::ImportMedia {
            id: MediaAssetId::new(),
            source_path: nested_sequence_path(inner),
        },
        Command::RelinkMedia {
            media_id: nest,
            source_path: "/media/b.mov".to_owned(),
        },
        Command::SetMediaProxy {
            media_id: nest,
            proxy_path: Some("/media/b-proxy.mov".to_owned()),
            source_fingerprint: None,
        },
    ];
    for command in refusals {
        assert!(matches!(
            CommandEngine::execute(&mut fixture.project, command),
            Err(CommandError::InvalidNest(_))
        ));
    }
    Ok(())
}
