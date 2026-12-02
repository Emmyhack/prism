//! Deleting tracks.

use super::{AudioCommand, Command, CommandEngine, CommandError, Event};
use prism_core::{ClipId, LinkId, MediaAssetId, SequenceId, TrackId, TransitionId};
use prism_project::{Project, TrackKind, TransitionAlignment, TransitionKind};
use prism_timeline::RationalTime;

type TestResult = Result<(), Box<dyn std::error::Error>>;

fn s(seconds: i64) -> RationalTime {
    RationalTime::from_integer(seconds)
}

struct Fixture {
    project: Project,
    sequence_id: SequenceId,
    video: TrackId,
    audio: TrackId,
    clips: [ClipId; 3],
}

/// Video track: A 0-2, B 2-4 with a dissolve between them. Audio track: X 0-2,
/// linked to A, with track gain and a keyframe on A.
fn fixture() -> Result<Fixture, Box<dyn std::error::Error>> {
    let mut project = Project::new("Tracks");
    let (media_id, sequence_id) = (MediaAssetId::new(), SequenceId::new());
    let (video, audio) = (TrackId::new(), TrackId::new());
    let clips = [ClipId::new(), ClipId::new(), ClipId::new()];
    let mut commands = vec![
        Command::ImportMedia {
            id: media_id,
            source_path: "/media/a.mov".to_owned(),
        },
        Command::CreateSequence {
            id: sequence_id,
            name: "Main".to_owned(),
        },
        Command::CreateTrack {
            sequence_id,
            id: video,
            kind: TrackKind::Video,
        },
        Command::CreateTrack {
            sequence_id,
            id: audio,
            kind: TrackKind::Audio,
        },
    ];
    for (clip, track, start) in [
        (clips[0], video, 0),
        (clips[1], video, 2),
        (clips[2], audio, 0),
    ] {
        commands.push(Command::InsertClip {
            sequence_id,
            track_id: track,
            id: clip,
            media_id,
            timeline_start: s(start),
            source_start: s(1),
            source_duration: s(2),
        });
    }
    commands.extend([
        Command::LinkClips {
            sequence_id,
            link_id: LinkId::new(),
            clip_ids: vec![clips[0], clips[2]],
        },
        Command::AddTransition {
            sequence_id,
            id: TransitionId::new(),
            outgoing_clip: clips[0],
            incoming_clip: clips[1],
            duration: RationalTime::new(1, 2)?,
            alignment: TransitionAlignment::Centered,
            kind: TransitionKind::Dissolve,
        },
        Command::Audio(AudioCommand::SetTrackGain {
            sequence_id,
            track_id: audio,
            gain: 0.5,
        }),
    ]);
    CommandEngine::execute_transaction(&mut project, "Build", commands)?;
    Ok(Fixture {
        project,
        sequence_id,
        video,
        audio,
        clips,
    })
}

#[test]
fn deleting_a_track_removes_its_clips_transitions_links_and_mix() -> TestResult {
    let mut fixture = fixture()?;
    let before = fixture.project.clone();
    let outcome = CommandEngine::execute_transaction(
        &mut fixture.project,
        "Delete track",
        vec![Command::DeleteTrack {
            sequence_id: fixture.sequence_id,
            track_id: fixture.video,
        }],
    )?;
    assert_eq!(
        outcome.events,
        [Event::TrackDeleted {
            sequence_id: fixture.sequence_id,
            id: fixture.video,
            clip_count: 2,
        }]
    );
    let sequence = fixture
        .project
        .sequences
        .get(&fixture.sequence_id)
        .ok_or("missing sequence")?;
    assert_eq!(sequence.tracks.len(), 1);
    assert!(sequence.transitions.is_empty(), "the dissolve went with B");
    assert!(
        fixture.project.link_of_clip(fixture.clips[2]).is_none(),
        "X is no longer linked to a deleted clip"
    );
    // Deleting the audio track drops its gain.
    CommandEngine::execute_transaction(
        &mut fixture.project,
        "Delete track",
        vec![Command::DeleteTrack {
            sequence_id: fixture.sequence_id,
            track_id: fixture.audio,
        }],
    )?;
    assert!((fixture.project.track_audio(fixture.audio).gain - 1.0).abs() < f32::EPSILON);
    assert!(
        before
            .sequences
            .get(&fixture.sequence_id)
            .is_some_and(|sequence| sequence.tracks.len() == 2),
        "the original project is untouched"
    );
    Ok(())
}

#[test]
fn undo_restores_a_deleted_track() -> TestResult {
    let mut fixture = fixture()?;
    let before = fixture.project.clone();
    let outcome = CommandEngine::execute_transaction(
        &mut fixture.project,
        "Delete track",
        vec![Command::DeleteTrack {
            sequence_id: fixture.sequence_id,
            track_id: fixture.video,
        }],
    )?;
    outcome.undo.apply(&mut fixture.project)?;
    let shape = |project: &Project| -> Vec<(TrackId, Vec<ClipId>)> {
        project
            .sequences
            .values()
            .flat_map(|sequence| &sequence.tracks)
            .map(|track| (track.id, track.clips.iter().map(|clip| clip.id).collect()))
            .collect()
    };
    assert_eq!(shape(&fixture.project), shape(&before));
    assert_eq!(
        fixture
            .project
            .sequences
            .get(&fixture.sequence_id)
            .map(|sequence| sequence.transitions.len()),
        Some(1)
    );
    assert!(fixture.project.link_of_clip(fixture.clips[0]).is_some());
    Ok(())
}

#[test]
fn locked_and_missing_tracks_are_refused() -> TestResult {
    let mut fixture = fixture()?;
    CommandEngine::execute_transaction(
        &mut fixture.project,
        "Lock",
        vec![Command::SetTrackLocked {
            sequence_id: fixture.sequence_id,
            track_id: fixture.video,
            locked: true,
        }],
    )?;
    let revision = fixture.project.revision();
    let locked = CommandEngine::execute_transaction(
        &mut fixture.project,
        "Delete track",
        vec![Command::DeleteTrack {
            sequence_id: fixture.sequence_id,
            track_id: fixture.video,
        }],
    );
    assert!(matches!(locked, Err(CommandError::TrackLocked)));
    let missing = CommandEngine::execute_transaction(
        &mut fixture.project,
        "Delete track",
        vec![Command::DeleteTrack {
            sequence_id: fixture.sequence_id,
            track_id: TrackId::new(),
        }],
    );
    assert!(matches!(missing, Err(CommandError::TrackNotFound)));
    assert_eq!(
        fixture.project.revision(),
        revision,
        "refusals change nothing"
    );
    Ok(())
}

#[test]
fn a_clip_moves_to_another_track_keeping_its_identity() -> TestResult {
    let mut fixture = fixture()?;
    let upper = TrackId::new();
    CommandEngine::execute_transaction(
        &mut fixture.project,
        "Add track",
        vec![Command::CreateTrack {
            sequence_id: fixture.sequence_id,
            id: upper,
            kind: TrackKind::Video,
        }],
    )?;
    let move_a = |to: TrackId, start: i64| Command::MoveClipToTrack {
        sequence_id: fixture.sequence_id,
        clip_id: fixture.clips[0],
        from_track_id: fixture.video,
        to_track_id: to,
        timeline_start: s(start),
    };
    // Video cannot go to an audio track.
    let wrong_kind = CommandEngine::execute_transaction(
        &mut fixture.project,
        "Move",
        vec![move_a(fixture.audio, 0)],
    );
    assert!(matches!(wrong_kind, Err(CommandError::TrackKindMismatch)));
    let outcome =
        CommandEngine::execute_transaction(&mut fixture.project, "Move", vec![move_a(upper, 1)])?;
    assert_eq!(
        outcome.events,
        [Event::ClipMovedToTrack {
            id: fixture.clips[0],
            track_id: upper,
            timeline_start: s(1),
        }]
    );
    let sequence = fixture
        .project
        .sequences
        .get(&fixture.sequence_id)
        .ok_or("missing sequence")?;
    let on = |track: TrackId| -> Vec<ClipId> {
        sequence
            .tracks
            .iter()
            .find(|candidate| candidate.id == track)
            .map(|candidate| candidate.clips.iter().map(|clip| clip.id).collect())
            .unwrap_or_default()
    };
    assert_eq!(on(upper), [fixture.clips[0]]);
    assert_eq!(on(fixture.video), [fixture.clips[1]]);
    assert!(
        sequence.transitions.is_empty(),
        "the dissolve joined A and B"
    );
    assert!(
        fixture.project.link_of_clip(fixture.clips[0]).is_some(),
        "A keeps its link to X"
    );
    // Overlap on the destination is refused: B occupies 2-4 on the video track.
    let overlap = CommandEngine::execute_transaction(
        &mut fixture.project,
        "Move",
        vec![Command::MoveClipToTrack {
            sequence_id: fixture.sequence_id,
            clip_id: fixture.clips[0],
            from_track_id: upper,
            to_track_id: fixture.video,
            timeline_start: s(3),
        }],
    );
    assert!(matches!(overlap, Err(CommandError::ClipOverlap)));
    outcome.undo.apply(&mut fixture.project)?;
    assert!(fixture.project.link_of_clip(fixture.clips[0]).is_some());
    Ok(())
}

#[test]
fn moves_off_or_onto_locked_tracks_are_refused() -> TestResult {
    let mut fixture = fixture()?;
    let upper = TrackId::new();
    CommandEngine::execute_transaction(
        &mut fixture.project,
        "Add locked track",
        vec![
            Command::CreateTrack {
                sequence_id: fixture.sequence_id,
                id: upper,
                kind: TrackKind::Video,
            },
            Command::SetTrackLocked {
                sequence_id: fixture.sequence_id,
                track_id: upper,
                locked: true,
            },
        ],
    )?;
    let result = CommandEngine::execute_transaction(
        &mut fixture.project,
        "Move",
        vec![Command::MoveClipToTrack {
            sequence_id: fixture.sequence_id,
            clip_id: fixture.clips[1],
            from_track_id: fixture.video,
            to_track_id: upper,
            timeline_start: s(6),
        }],
    );
    assert!(matches!(result, Err(CommandError::TrackLocked)));
    Ok(())
}

#[test]
fn sync_lock_toggles_undoes_and_is_dropped_with_its_track() -> TestResult {
    let mut fixture = fixture()?;
    assert!(
        fixture.project.is_sync_locked(fixture.audio),
        "on by default"
    );
    let outcome = CommandEngine::execute_transaction(
        &mut fixture.project,
        "Sync off",
        vec![Command::SetTrackSyncLock {
            sequence_id: fixture.sequence_id,
            track_id: fixture.audio,
            sync_locked: false,
        }],
    )?;
    assert_eq!(
        outcome.events,
        vec![Event::TrackSyncLockChanged {
            track_id: fixture.audio,
            sync_locked: false,
        }]
    );
    assert!(!fixture.project.is_sync_locked(fixture.audio));
    outcome.undo.apply(&mut fixture.project)?;
    assert!(fixture.project.is_sync_locked(fixture.audio));

    // An unknown track is refused; deleting a track forgets its setting.
    let unknown = CommandEngine::execute_transaction(
        &mut fixture.project,
        "Unknown",
        vec![Command::SetTrackSyncLock {
            sequence_id: fixture.sequence_id,
            track_id: TrackId::new(),
            sync_locked: false,
        }],
    );
    assert!(matches!(unknown, Err(CommandError::TrackNotFound)));
    CommandEngine::execute_transaction(
        &mut fixture.project,
        "Sync off, then delete",
        vec![
            Command::SetTrackSyncLock {
                sequence_id: fixture.sequence_id,
                track_id: fixture.audio,
                sync_locked: false,
            },
            Command::DeleteTrack {
                sequence_id: fixture.sequence_id,
                track_id: fixture.audio,
            },
        ],
    )?;
    assert!(fixture.project.sync_off_tracks().is_empty());
    Ok(())
}
