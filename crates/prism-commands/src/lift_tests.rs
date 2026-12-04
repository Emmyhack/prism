//! Lift and extract under the approved Task 7 contract.

use super::{Command, CommandEngine, CommandError, Event, LinkedClipId};
use prism_core::{ClipId, LinkId, MarkerId, MediaAssetId, SequenceId, TrackId};
use prism_project::{AnimatedProperty, KeyframeInterpolation, Project, TrackKind};
use prism_timeline::RationalTime;

/// Tracks, top to bottom:
/// - video `v`: A 0-4 s (keys at 1 s and 3 s), B 4-6 s
/// - audio `a`: X 0-4 s (linked to A), Y 4-5 s
/// - audio `w`: W 3-5 s
/// - audio `l`: L 1-3 s, track locked
///
/// Every clip's source starts at 1 s. Markers at 3 s and 5 s.
struct Fixture {
    project: Project,
    sequence_id: SequenceId,
    tracks: [TrackId; 4],
    clips: [ClipId; 6],
}

const V: usize = 0;
const AUDIO: usize = 1;
const LOCKED: usize = 3;

const A: usize = 0;
const B: usize = 1;
const X: usize = 2;
const Y: usize = 3;
const W: usize = 4;
const L: usize = 5;

fn s(seconds: i64) -> RationalTime {
    RationalTime::from_integer(seconds)
}

fn fixture() -> Result<Fixture, Box<dyn std::error::Error>> {
    let mut project = Project::new("Lift");
    let media_id = MediaAssetId::new();
    let sequence_id = SequenceId::new();
    let tracks = [(); 4].map(|()| TrackId::new());
    let clips = [(); 6].map(|()| ClipId::new());
    let mut commands = vec![
        Command::ImportMedia {
            id: media_id,
            source_path: "/media/a.mov".to_owned(),
        },
        Command::CreateSequence {
            id: sequence_id,
            name: "Main".to_owned(),
        },
    ];
    for (index, track_id) in tracks.iter().enumerate() {
        commands.push(Command::CreateTrack {
            sequence_id,
            id: *track_id,
            kind: if index == V {
                TrackKind::Video
            } else {
                TrackKind::Audio
            },
        });
    }
    for (clip, track, start, duration) in [
        (A, V, 0, 4),
        (B, V, 4, 2),
        (X, AUDIO, 0, 4),
        (Y, AUDIO, 4, 1),
        (W, 2, 3, 2),
        (L, LOCKED, 1, 2),
    ] {
        commands.push(Command::InsertClip {
            sequence_id,
            track_id: tracks[track],
            id: clips[clip],
            media_id,
            timeline_start: s(start),
            source_start: s(1),
            source_duration: s(duration),
        });
    }
    for time in [1, 3] {
        commands.push(Command::SetClipKeyframe {
            sequence_id,
            track_id: tracks[V],
            clip_id: clips[A],
            property: AnimatedProperty::Opacity,
            time: s(time),
            value: 1.0,
            interpolation: KeyframeInterpolation::Linear,
        });
    }
    for time in [3, 5] {
        commands.push(Command::AddMarker {
            sequence_id,
            id: MarkerId::new(),
            time: s(time),
            label: "Beat".to_owned(),
        });
    }
    commands.extend([
        Command::LinkClips {
            sequence_id,
            link_id: LinkId::new(),
            clip_ids: vec![clips[A], clips[X]],
        },
        Command::SetTrackLocked {
            sequence_id,
            track_id: tracks[LOCKED],
            locked: true,
        },
    ]);
    CommandEngine::execute_transaction(&mut project, "Fixture", commands)?;
    Ok(Fixture {
        project,
        sequence_id,
        tracks,
        clips,
    })
}

fn range(
    fixture: &Fixture,
    extract: bool,
    tracks: &[usize],
    (start, end): (i64, i64),
    split_ids: Vec<LinkedClipId>,
) -> Command {
    let sequence_id = fixture.sequence_id;
    let track_ids = tracks.iter().map(|index| fixture.tracks[*index]).collect();
    if extract {
        Command::ExtractRange {
            sequence_id,
            track_ids,
            start: s(start),
            end: s(end),
            split_ids,
        }
    } else {
        Command::LiftRange {
            sequence_id,
            track_ids,
            start: s(start),
            end: s(end),
            split_ids,
        }
    }
}

fn id_for(clip_id: ClipId, new_clip_id: ClipId) -> LinkedClipId {
    LinkedClipId {
        clip_id,
        new_clip_id,
    }
}

/// (timeline start, source start, duration) of a clip anywhere in the sequence.
fn at(fixture: &Fixture, id: ClipId) -> Option<(RationalTime, RationalTime, RationalTime)> {
    fixture.project.sequences[&fixture.sequence_id]
        .tracks
        .iter()
        .flat_map(|track| &track.clips)
        .find(|clip| clip.id == id)
        .map(|clip| (clip.timeline_start, clip.source_start, clip.source_duration))
}

fn marker_times(fixture: &Fixture) -> Vec<RationalTime> {
    fixture.project.sequences[&fixture.sequence_id]
        .markers
        .iter()
        .map(|marker| marker.time)
        .collect()
}

#[test]
fn lift_splits_spanning_clips_and_leaves_a_gap() -> Result<(), Box<dyn std::error::Error>> {
    let mut fixture = fixture()?;
    let [a, b, x, ..] = fixture.clips;
    let a_tail = ClipId::new();
    let command = range(&fixture, false, &[V], (1, 3), vec![id_for(a, a_tail)]);
    let events = CommandEngine::execute(&mut fixture.project, command)?;
    assert_eq!(events, vec![Event::RangeLifted { track_count: 1 }]);
    assert_eq!(at(&fixture, a), Some((s(0), s(1), s(1))));
    assert_eq!(at(&fixture, a_tail), Some((s(3), s(4), s(1))));
    assert_eq!(
        at(&fixture, b).map(|c| c.0),
        Some(s(4)),
        "lift never ripples"
    );
    assert_eq!(at(&fixture, x), Some((s(0), s(1), s(4))), "untargeted");
    // The key at 1 s sat at the range start; the key at 3 s moves to the
    // tail. A keeps the value it showed before the lifted range.
    assert_eq!(fixture.project.clip_keyframes(a).len(), 1);
    assert_eq!(fixture.project.clip_keyframes(a)[0].time, s(0));
    assert_eq!(fixture.project.clip_keyframes(a_tail)[0].time, s(0));
    assert!(fixture.project.link_of_clip(a).is_some());
    assert!(fixture.project.link_of_clip(a_tail).is_none());
    assert_eq!(marker_times(&fixture), vec![s(3), s(5)]);
    Ok(())
}

#[test]
#[allow(clippy::many_single_char_names)] // Clip names match the fixture diagram.
fn extract_closes_the_gap_on_every_unlocked_track() -> Result<(), Box<dyn std::error::Error>> {
    let mut fixture = fixture()?;
    let [a, b, x, y, w, l] = fixture.clips;
    let (a_tail, x_tail) = (ClipId::new(), ClipId::new());
    let command = range(
        &fixture,
        true,
        &[V, AUDIO],
        (1, 2),
        vec![id_for(a, a_tail), id_for(x, x_tail)],
    );
    let outcome =
        CommandEngine::execute_transaction(&mut fixture.project, "Extract", vec![command])?;
    assert_eq!(
        outcome.events,
        vec![Event::RangeExtracted {
            track_count: 2,
            shift: s(-1)
        }]
    );
    assert_eq!(at(&fixture, a), Some((s(0), s(1), s(1))));
    assert_eq!(at(&fixture, a_tail), Some((s(1), s(3), s(2))));
    assert_eq!(at(&fixture, x_tail), Some((s(1), s(3), s(2))));
    assert_eq!(at(&fixture, b).map(|c| c.0), Some(s(3)));
    assert_eq!(at(&fixture, y).map(|c| c.0), Some(s(3)));
    assert_eq!(
        at(&fixture, w).map(|c| c.0),
        Some(s(2)),
        "untargeted, unlocked"
    );
    assert_eq!(
        at(&fixture, l).map(|c| c.0),
        Some(s(1)),
        "locked never moves"
    );
    assert_eq!(marker_times(&fixture), vec![s(2), s(4)]);

    outcome.undo.apply(&mut fixture.project)?;
    assert_eq!(at(&fixture, a), Some((s(0), s(1), s(4))));
    assert_eq!(at(&fixture, a_tail), None);
    assert_eq!(marker_times(&fixture), vec![s(3), s(5)]);
    Ok(())
}

#[test]
fn rejects_invalid_ranges_without_mutation() -> Result<(), Box<dyn std::error::Error>> {
    let mut fixture = fixture()?;
    let revision = fixture.project.revision();
    let a = fixture.clips[A];
    let cases = [
        // Untargeted audio: X (0-4 s) stays while Y (4-5 s) moves into it.
        (
            range(&fixture, true, &[V], (1, 2), vec![id_for(a, ClipId::new())]),
            CommandError::ClipOverlap,
        ),
        (
            range(&fixture, false, &[V], (1, 3), vec![]),
            CommandError::LinkedIdsMismatch,
        ),
        (
            range(&fixture, false, &[LOCKED], (1, 2), vec![]),
            CommandError::TrackLocked,
        ),
        (
            range(&fixture, false, &[V, V], (4, 5), vec![]),
            CommandError::DuplicateId,
        ),
        (
            range(&fixture, false, &[V], (3, 3), vec![]),
            CommandError::InvalidTime {
                field: "range",
                constraint: "non-negative start before end",
            },
        ),
        (
            range(&fixture, true, &[], (1, 2), vec![]),
            CommandError::EmptyField { field: "track_ids" },
        ),
    ];
    for (command, expected) in cases {
        assert_eq!(
            CommandEngine::execute(&mut fixture.project, command),
            Err(expected)
        );
    }
    assert_eq!(fixture.project.revision(), revision);
    Ok(())
}

#[test]
fn extract_leaves_an_untargeted_track_with_sync_lock_off_in_place()
-> Result<(), Box<dyn std::error::Error>> {
    let mut fixture = fixture()?;
    let [a, b, x, _, w, _] = fixture.clips;
    CommandEngine::execute(
        &mut fixture.project,
        Command::SetTrackSyncLock {
            sequence_id: fixture.sequence_id,
            track_id: fixture.tracks[2],
            sync_locked: false,
        },
    )?;
    let command = range(
        &fixture,
        true,
        &[V, AUDIO],
        (1, 2),
        vec![id_for(a, ClipId::new()), id_for(x, ClipId::new())],
    );
    CommandEngine::execute(&mut fixture.project, command)?;
    assert_eq!(at(&fixture, b).map(|c| c.0), Some(s(3)), "targeted");
    assert_eq!(at(&fixture, w).map(|c| c.0), Some(s(3)), "not synced");
    Ok(())
}
