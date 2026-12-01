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
