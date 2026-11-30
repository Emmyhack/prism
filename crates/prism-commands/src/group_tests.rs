//! Multiselection group commands (Task 7).

use super::{ClipRef, Command, CommandEngine, CommandError, Event};
use prism_core::{ClipId, LinkId, MediaAssetId, SequenceId, TrackId};
use prism_project::{AnimatedProperty, KeyframeInterpolation, Project, TrackKind};
use prism_timeline::RationalTime;

struct Fixture {
    project: Project,
    sequence_id: SequenceId,
    video: TrackId,
    audio: TrackId,
    /// Video clips at 0-2 s, 2-4 s and 6-8 s.
    v: [ClipId; 3],
    /// Audio clip at 0-2 s, linked to `v[0]`.
    a: ClipId,
}

fn fixture() -> Result<Fixture, Box<dyn std::error::Error>> {
    let mut project = Project::new("Group");
    let media_id = MediaAssetId::new();
    let sequence_id = SequenceId::new();
    let (video, audio) = (TrackId::new(), TrackId::new());
    let v = [ClipId::new(), ClipId::new(), ClipId::new()];
    let a = ClipId::new();
    let clip = |track_id, id, start: i64| Command::InsertClip {
        sequence_id,
        track_id,
        id,
        media_id,
        timeline_start: RationalTime::from_integer(start),
        source_start: RationalTime::ZERO,
        source_duration: RationalTime::from_integer(2),
    };
    CommandEngine::execute_transaction(
        &mut project,
        "Fixture",
        vec![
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
            clip(video, v[0], 0),
            clip(video, v[1], 2),
            clip(video, v[2], 6),
            clip(audio, a, 0),
            Command::LinkClips {
                sequence_id,
                link_id: LinkId::new(),
                clip_ids: vec![v[0], a],
            },
        ],
    )?;
    Ok(Fixture {
        project,
        sequence_id,
        video,
        audio,
        v,
        a,
    })
}

fn starts(fixture: &Fixture, track: TrackId) -> Vec<(ClipId, RationalTime)> {
    fixture.project.sequences[&fixture.sequence_id]
        .tracks
        .iter()
        .find(|t| t.id == track)
        .map(|t| t.clips.iter().map(|c| (c.id, c.timeline_start)).collect())
        .unwrap_or_default()
}

const fn at(track_id: TrackId, clip_id: ClipId) -> ClipRef {
    ClipRef { track_id, clip_id }
}

#[test]
fn moves_adjacent_selection_validated_against_final_layout()
-> Result<(), Box<dyn std::error::Error>> {
    let mut fixture = fixture()?;
    let selection = vec![
        at(fixture.video, fixture.v[1]),
        at(fixture.video, fixture.v[0]),
    ];
    // As two single-clip moves, v0 -> 1 s would first collide with v1 (2-4 s).
    let events = CommandEngine::execute(
        &mut fixture.project,
        Command::MoveClips {
            sequence_id: fixture.sequence_id,
            clips: selection,
            delta: RationalTime::from_integer(1),
        },
    )?;
    // The linked audio clip joins the move.
    assert_eq!(
        events,
        vec![Event::ClipsMoved {
            count: 3,
            delta: RationalTime::from_integer(1)
        }]
    );
    let s = RationalTime::from_integer;
    assert_eq!(
        starts(&fixture, fixture.video),
        vec![
            (fixture.v[0], s(1)),
            (fixture.v[1], s(3)),
            (fixture.v[2], s(6))
        ]
    );
    assert_eq!(starts(&fixture, fixture.audio), vec![(fixture.a, s(1))]);
    Ok(())
}

#[test]
fn rejects_invalid_group_moves_without_mutation() -> Result<(), Box<dyn std::error::Error>> {
    let mut fixture = fixture()?;
    let revision = fixture.project.revision();
    let v1 = at(fixture.video, fixture.v[1]);
    let cases = [
        // 2-4 s moved +3 s lands on 6-8 s.
        (
            vec![v1],
            RationalTime::from_integer(3),
            CommandError::ClipOverlap,
        ),
        (
            vec![v1],
            RationalTime::from_integer(-3),
            CommandError::InvalidTime {
                field: "delta",
                constraint: "must keep every clip at or after sequence start",
            },
        ),
        (
            vec![v1, v1],
            RationalTime::from_integer(1),
            CommandError::DuplicateId,
        ),
        (
            vec![],
            RationalTime::from_integer(1),
            CommandError::EmptyField { field: "clips" },
        ),
        (
            vec![at(fixture.audio, fixture.v[1])],
            RationalTime::from_integer(1),
            CommandError::ClipNotFound,
        ),
    ];
    for (clips, delta, expected) in cases {
        let command = Command::MoveClips {
            sequence_id: fixture.sequence_id,
            clips,
            delta,
        };
        assert_eq!(
            CommandEngine::execute(&mut fixture.project, command),
            Err(expected)
        );
    }
    // A locked track holding a linked partner blocks the move.
    CommandEngine::execute(
        &mut fixture.project,
        Command::SetTrackLocked {
            sequence_id: fixture.sequence_id,
            track_id: fixture.audio,
            locked: true,
        },
    )?;
    let locked_revision = fixture.project.revision();
    let command = Command::MoveClips {
        sequence_id: fixture.sequence_id,
        clips: vec![at(fixture.video, fixture.v[0])],
        delta: RationalTime::from_integer(10),
    };
    assert_eq!(
        CommandEngine::execute(&mut fixture.project, command),
        Err(CommandError::TrackLocked)
    );
    assert_eq!(fixture.project.revision(), locked_revision);
    assert_eq!(locked_revision, revision + 1);
    Ok(())
}

#[test]
fn deletes_selection_with_partners_keyframes_and_links() -> Result<(), Box<dyn std::error::Error>> {
    let mut fixture = fixture()?;
    CommandEngine::execute(
        &mut fixture.project,
        Command::SetClipKeyframe {
            sequence_id: fixture.sequence_id,
            track_id: fixture.audio,
            clip_id: fixture.a,
            property: AnimatedProperty::AudioGain,
            time: RationalTime::ZERO,
            value: 0.5,
            interpolation: KeyframeInterpolation::Linear,
        },
    )?;
    let outcome = CommandEngine::execute_transaction(
        &mut fixture.project,
        "Delete selection",
        vec![Command::DeleteClips {
            sequence_id: fixture.sequence_id,
            clips: vec![
                at(fixture.video, fixture.v[0]),
                at(fixture.video, fixture.v[2]),
            ],
        }],
    )?;
    assert_eq!(outcome.events, vec![Event::ClipsDeleted { count: 3 }]);
    assert_eq!(
        starts(&fixture, fixture.video),
        vec![(fixture.v[1], RationalTime::from_integer(2))]
    );
    assert!(starts(&fixture, fixture.audio).is_empty());
    assert!(fixture.project.clip_keyframes(fixture.a).is_empty());
    assert_eq!(fixture.project.clip_links().count(), 0);

    outcome.undo.apply(&mut fixture.project)?;
    assert_eq!(starts(&fixture, fixture.video).len(), 3);
    assert_eq!(fixture.project.clip_keyframes(fixture.a).len(), 1);
    assert_eq!(fixture.project.clip_links().count(), 1);
    Ok(())
}

#[test]
fn dragged_selection_snaps_to_other_edges_not_its_own() -> Result<(), Box<dyn std::error::Error>> {
    let fixture = fixture()?;
    let sequence = &fixture.project.sequences[&fixture.sequence_id];
    let dragged = std::collections::BTreeSet::from([fixture.v[1]]);
    let s = RationalTime::from_integer;
    // v1 (2-4 s) is excluded; v0 and the audio clip still end at 2 s.
    assert_eq!(
        sequence.snap_targets(&dragged)?,
        vec![s(0), s(2), s(6), s(8)]
    );
    let tolerance = RationalTime::new(1, 4)?;
    let targets = sequence.snap_targets(&dragged)?;
    // Dropping v1's start near 5.9 s snaps to v2's start at 6 s.
    assert_eq!(
        prism_timeline::snap_to_nearest(RationalTime::new(59, 10)?, &targets, tolerance)?,
        Some(s(6))
    );
    // Its own old start at 4 s is not a target, so 4.1 s stays unsnapped.
    assert_eq!(
        prism_timeline::snap_to_nearest(RationalTime::new(41, 10)?, &targets, tolerance)?,
        None
    );
    Ok(())
}
