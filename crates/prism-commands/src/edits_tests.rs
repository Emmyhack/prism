//! Insert and overwrite edits under the approved Task 7 contract.

use super::{
    Command, CommandEngine, CommandError, EditPlacement, Event, LinkedClipId, SplitLinkId,
};
use prism_core::{ClipId, LinkId, MarkerId, MediaAssetId, SequenceId, TrackId, TransitionId};
use prism_project::{
    AnimatedProperty, KeyframeInterpolation, Project, TrackKind, TransitionAlignment,
    TransitionKind,
};
use prism_timeline::RationalTime;
use std::collections::BTreeSet;

/// Tracks, top to bottom:
/// - video `v`: A 0-4 s (keys at 1 s and 3 s), B 4-6 s
/// - audio `a`: X 0-4 s, linked to A
/// - audio `w`: W 3-5 s
/// - audio `l`: L 1-3 s, track locked
///
/// Every clip's source starts at 1 s. Marker at 3 s.
struct Fixture {
    project: Project,
    sequence_id: SequenceId,
    media_id: MediaAssetId,
    tracks: [TrackId; 4],
    clips: [ClipId; 6],
    link_id: LinkId,
}

const V: usize = 0;
const AUDIO: usize = 1;
const W_TRACK: usize = 2;
const LOCKED: usize = 3;

const A: usize = 0;
const B: usize = 1;
const X: usize = 2;
const W: usize = 3;
const L: usize = 4;

fn s(seconds: i64) -> RationalTime {
    RationalTime::from_integer(seconds)
}

fn half(value: i64) -> Result<RationalTime, prism_timeline::TimeError> {
    RationalTime::new(value, 2)
}

fn fixture() -> Result<Fixture, Box<dyn std::error::Error>> {
    let mut project = Project::new("Edits");
    let media_id = MediaAssetId::new();
    let sequence_id = SequenceId::new();
    let tracks = [(); 4].map(|()| TrackId::new());
    let clips = [(); 6].map(|()| ClipId::new());
    let link_id = LinkId::new();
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
        (W, W_TRACK, 3, 2),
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
    commands.extend([
        Command::LinkClips {
            sequence_id,
            link_id,
            clip_ids: vec![clips[A], clips[X]],
        },
        Command::AddMarker {
            sequence_id,
            id: MarkerId::new(),
            time: s(3),
            label: "Beat".to_owned(),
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
        media_id,
        tracks,
        clips,
        link_id,
    })
}

fn placement(
    fixture: &Fixture,
    track: usize,
    clip_id: ClipId,
    duration: RationalTime,
) -> EditPlacement {
    EditPlacement {
        track_id: fixture.tracks[track],
        clip_id,
        media_id: fixture.media_id,
        source_start: RationalTime::ZERO,
        source_duration: duration,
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

fn key_times(fixture: &Fixture, id: ClipId) -> Vec<RationalTime> {
    fixture
        .project
        .clip_keyframes(id)
        .iter()
        .map(|key| key.time)
        .collect()
}

fn members(fixture: &Fixture, link_id: LinkId) -> Option<BTreeSet<ClipId>> {
    fixture
        .project
        .clip_link(link_id)
        .map(|link| link.clips.clone())
}

#[test]
#[allow(clippy::many_single_char_names)] // Clip names match the fixture diagram.
fn insert_splits_ripples_and_places_linked_clips() -> Result<(), Box<dyn std::error::Error>> {
    let mut fixture = fixture()?;
    let [a, b, x, w, l, _] = fixture.clips;
    let (a_right, x_right, p_video, p_audio) =
        (ClipId::new(), ClipId::new(), ClipId::new(), ClipId::new());
    let (right_link, new_link) = (LinkId::new(), LinkId::new());
    let command = Command::InsertEdit {
        sequence_id: fixture.sequence_id,
        time: s(2),
        placements: vec![
            placement(&fixture, V, p_video, s(1)),
            placement(&fixture, AUDIO, p_audio, s(1)),
        ],
        split_ids: vec![id_for(a, a_right), id_for(x, x_right)],
        split_link_ids: vec![SplitLinkId {
            link_id: fixture.link_id,
            new_link_id: right_link,
        }],
        link_id: Some(new_link),
    };
    let outcome =
        CommandEngine::execute_transaction(&mut fixture.project, "Insert", vec![command])?;
    assert_eq!(
        outcome.events,
        vec![Event::ClipsInserted {
            count: 2,
            shift: s(1)
        }]
    );
    assert_eq!(at(&fixture, a), Some((s(0), s(1), s(2))));
    assert_eq!(at(&fixture, a_right), Some((s(3), s(3), s(2))));
    assert_eq!(at(&fixture, x_right), Some((s(3), s(3), s(2))));
    assert_eq!(at(&fixture, p_video), Some((s(2), s(0), s(1))));
    assert_eq!(at(&fixture, b).map(|c| c.0), Some(s(5)));
    assert_eq!(at(&fixture, w).map(|c| c.0), Some(s(4)));
    assert_eq!(
        at(&fixture, l).map(|c| c.0),
        Some(s(1)),
        "locked never moves"
    );
    // Each half keeps the value at its start: A from the held first value,
    // the right half from the value at the cut (the keys hold between them,
    // so no keyframe is needed on A's last frame).
    assert_eq!(key_times(&fixture, a), vec![s(0), s(1)]);
    assert_eq!(key_times(&fixture, a_right), vec![s(0), s(1)]);
    let sequence = &fixture.project.sequences[&fixture.sequence_id];
    assert_eq!(sequence.markers[0].time, s(4));
    assert_eq!(
        members(&fixture, fixture.link_id),
        Some(BTreeSet::from([a, x]))
    );
    assert_eq!(
        members(&fixture, right_link),
        Some(BTreeSet::from([a_right, x_right]))
    );
    assert_eq!(
        members(&fixture, new_link),
        Some(BTreeSet::from([p_video, p_audio]))
    );

    outcome.undo.apply(&mut fixture.project)?;
    assert_eq!(at(&fixture, a), Some((s(0), s(1), s(4))));
    assert_eq!(at(&fixture, p_video), None);
    assert_eq!(key_times(&fixture, a), vec![s(1), s(3)]);
    Ok(())
}

#[test]
fn rejects_invalid_inserts_without_mutation() -> Result<(), Box<dyn std::error::Error>> {
    let mut fixture = fixture()?;
    let revision = fixture.project.revision();
    let [a, b, x, ..] = fixture.clips;
    let complete = vec![id_for(a, ClipId::new()), id_for(x, ClipId::new())];
    let right_link = vec![SplitLinkId {
        link_id: fixture.link_id,
        new_link_id: LinkId::new(),
    }];
    let video = |duration| vec![placement(&fixture, V, ClipId::new(), duration)];
    let insert = |placements, split_ids, split_link_ids| Command::InsertEdit {
        sequence_id: fixture.sequence_id,
        time: s(2),
        placements,
        split_ids,
        split_link_ids,
        link_id: None,
    };
    let cases = [
        (
            insert(
                video(s(1)),
                vec![id_for(a, ClipId::new())],
                right_link.clone(),
            ),
            CommandError::LinkedIdsMismatch,
        ),
        (
            insert(
                video(s(1)),
                [complete.clone(), vec![id_for(b, ClipId::new())]].concat(),
                right_link.clone(),
            ),
            CommandError::LinkedIdsMismatch,
        ),
        (
            insert(video(s(1)), complete.clone(), vec![]),
            CommandError::LinkedIdsMismatch,
        ),
        (
            insert(
                vec![
                    placement(&fixture, V, ClipId::new(), s(1)),
                    placement(&fixture, AUDIO, ClipId::new(), s(2)),
                ],
                complete.clone(),
                right_link.clone(),
            ),
            CommandError::InvalidTime {
                field: "source_duration",
                constraint: "positive and equal across placements",
            },
        ),
        (
            insert(
                vec![placement(&fixture, LOCKED, ClipId::new(), s(1))],
                complete.clone(),
                right_link.clone(),
            ),
            CommandError::TrackLocked,
        ),
        (
            insert(
                vec![
                    placement(&fixture, V, ClipId::new(), s(1)),
                    placement(&fixture, V, ClipId::new(), s(1)),
                ],
                complete.clone(),
                right_link.clone(),
            ),
            CommandError::DuplicateId,
        ),
        (
            insert(vec![], complete, right_link),
            CommandError::EmptyField {
                field: "placements",
            },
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
fn overwrite_trims_splits_and_removes_on_targets_only() -> Result<(), Box<dyn std::error::Error>> {
    let mut fixture = fixture()?;
    let [a, b, x, w, ..] = fixture.clips;
    let (p_video, p_audio, w_tail) = (ClipId::new(), ClipId::new(), ClipId::new());
    // Video [1, 5): A keeps 0-1 s, B keeps 5-6 s. Audio X 0-4 s is untouched.
    let command = Command::OverwriteEdit {
        sequence_id: fixture.sequence_id,
        time: s(1),
        placements: vec![placement(&fixture, V, p_video, s(4))],
        split_ids: vec![],
        link_id: None,
    };
    let events = CommandEngine::execute(&mut fixture.project, command)?;
    assert_eq!(events, vec![Event::ClipsOverwritten { count: 1 }]);
    assert_eq!(at(&fixture, a), Some((s(0), s(1), s(1))));
    assert_eq!(at(&fixture, b), Some((s(5), s(2), s(1))));
    assert_eq!(at(&fixture, p_video), Some((s(1), s(0), s(4))));
    assert_eq!(at(&fixture, x), Some((s(0), s(1), s(4))));
    // The keys at 1 s and 3 s were overwritten; A keeps the value it showed.
    assert_eq!(key_times(&fixture, a), vec![s(0)]);
    assert_eq!(
        members(&fixture, fixture.link_id),
        Some(BTreeSet::from([a, x]))
    );

    // Audio [4, 4.5) inside W (3-5 s) splits it; audio [0, 4) removes X.
    let overwrite = |time, track, clip_id, duration, split_ids| Command::OverwriteEdit {
        sequence_id: fixture.sequence_id,
        time,
        placements: vec![placement(&fixture, track, clip_id, duration)],
        split_ids,
        link_id: None,
    };
    let commands = vec![
        overwrite(
            s(4),
            W_TRACK,
            ClipId::new(),
            half(1)?,
            vec![id_for(w, w_tail)],
        ),
        overwrite(s(0), AUDIO, p_audio, s(4), vec![]),
    ];
    CommandEngine::execute_transaction(&mut fixture.project, "Overwrite", commands)?;
    assert_eq!(at(&fixture, w), Some((s(3), s(1), s(1))));
    assert_eq!(at(&fixture, w_tail), Some((half(9)?, half(5)?, half(1)?)));
    assert_eq!(at(&fixture, x), None);
    assert!(fixture.project.clip_link(fixture.link_id).is_none());
    assert!(fixture.project.link_of_clip(w_tail).is_none());
    Ok(())
}

#[test]
fn edits_that_break_a_transition_are_rejected() -> Result<(), Box<dyn std::error::Error>> {
    let mut fixture = fixture()?;
    let [a, b, _, w, ..] = fixture.clips;
    CommandEngine::execute(
        &mut fixture.project,
        Command::AddTransition {
            sequence_id: fixture.sequence_id,
            id: TransitionId::new(),
            outgoing_clip: a,
            incoming_clip: b,
            duration: half(1)?,
            alignment: TransitionAlignment::Centered,
            kind: TransitionKind::Dissolve,
        },
    )?;
    let revision = fixture.project.revision();
    let command = Command::InsertEdit {
        sequence_id: fixture.sequence_id,
        time: s(4),
        placements: vec![placement(&fixture, V, ClipId::new(), s(1))],
        // W (3-5 s) straddles 4 s; the transition at A|B is what fails.
        split_ids: vec![id_for(w, ClipId::new())],
        split_link_ids: vec![],
        link_id: None,
    };
    assert_eq!(
        CommandEngine::execute(&mut fixture.project, command),
        Err(CommandError::InvalidTransition)
    );
    assert_eq!(fixture.project.revision(), revision);
    Ok(())
}

#[test]
fn insert_leaves_a_track_with_sync_lock_off_whole_and_in_place()
-> Result<(), Box<dyn std::error::Error>> {
    let mut fixture = fixture()?;
    let [_, b, _, w, _, _] = fixture.clips;
    CommandEngine::execute(
        &mut fixture.project,
        Command::SetTrackSyncLock {
            sequence_id: fixture.sequence_id,
            track_id: fixture.tracks[W_TRACK],
            sync_locked: false,
        },
    )?;
    let insert = |split_ids: Vec<LinkedClipId>, fixture: &Fixture| Command::InsertEdit {
        sequence_id: fixture.sequence_id,
        time: s(4),
        placements: vec![placement(fixture, V, ClipId::new(), s(1))],
        split_ids,
        split_link_ids: Vec::new(),
        link_id: None,
    };
    // W (3-5 s) straddles 4 s but is not synced, so it takes no split ID.
    let with_w = insert(vec![id_for(w, ClipId::new())], &fixture);
    assert!(CommandEngine::execute(&mut fixture.project, with_w).is_err());
    let command = insert(Vec::new(), &fixture);
    CommandEngine::execute(&mut fixture.project, command)?;
    assert_eq!(at(&fixture, b).map(|c| c.0), Some(s(5)), "edited track");
    assert_eq!(at(&fixture, w), Some((s(3), s(1), s(2))), "whole, unmoved");
    Ok(())
}
