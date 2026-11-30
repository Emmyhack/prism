//! Linked split and duplicate with explicit identifiers (Task 7).

use super::{Command, CommandEngine, CommandError, LinkedClipId};
use prism_core::{ClipId, LinkId, MediaAssetId, SequenceId, TrackId};
use prism_project::{AnimatedProperty, KeyframeInterpolation, Project, TrackKind};
use prism_timeline::RationalTime;
use std::collections::BTreeSet;

/// One video and three audio tracks, linked as one group:
/// - `V`  video 0-4 s
/// - `A`  audio 0-4 s (straddles a 2 s split)
/// - `E`  audio 0-1 s (wholly before 2 s)
/// - `L`  audio 3-4 s (wholly after 2 s)
struct Fixture {
    project: Project,
    sequence_id: SequenceId,
    tracks: [TrackId; 4],
    clips: [ClipId; 4],
    link_id: LinkId,
}

const V: usize = 0;
const A: usize = 1;
const E: usize = 2;
const L: usize = 3;

fn s(seconds: i64) -> RationalTime {
    RationalTime::from_integer(seconds)
}

fn fixture(linked: &[usize]) -> Result<Fixture, Box<dyn std::error::Error>> {
    let mut project = Project::new("Linked edits");
    let media_id = MediaAssetId::new();
    let sequence_id = SequenceId::new();
    let tracks = [(); 4].map(|()| TrackId::new());
    let clips = [(); 4].map(|()| ClipId::new());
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
    for (index, (start, duration)) in [(0, 4), (0, 4), (0, 1), (3, 1)].into_iter().enumerate() {
        commands.push(Command::CreateTrack {
            sequence_id,
            id: tracks[index],
            kind: if index == V {
                TrackKind::Video
            } else {
                TrackKind::Audio
            },
        });
        commands.push(Command::InsertClip {
            sequence_id,
            track_id: tracks[index],
            id: clips[index],
            media_id,
            timeline_start: s(start),
            source_start: RationalTime::ZERO,
            source_duration: s(duration),
        });
    }
    commands.push(Command::LinkClips {
        sequence_id,
        link_id,
        clip_ids: linked.iter().map(|index| clips[*index]).collect(),
    });
    CommandEngine::execute_transaction(&mut project, "Fixture", commands)?;
    Ok(Fixture {
        project,
        sequence_id,
        tracks,
        clips,
        link_id,
    })
}

fn split(
    fixture: &Fixture,
    right_clip_id: ClipId,
    linked_ids: Vec<LinkedClipId>,
    new_link_id: Option<LinkId>,
) -> Command {
    Command::SplitClip {
        sequence_id: fixture.sequence_id,
        track_id: fixture.tracks[V],
        clip_id: fixture.clips[V],
        right_clip_id,
        timeline_position: s(2),
        linked_ids,
        new_link_id,
    }
}

/// (timeline start, source start, duration) of a clip anywhere in the sequence.
fn placement(fixture: &Fixture, id: ClipId) -> Option<(RationalTime, RationalTime, RationalTime)> {
    fixture.project.sequences[&fixture.sequence_id]
        .tracks
        .iter()
        .flat_map(|track| &track.clips)
        .find(|clip| clip.id == id)
        .map(|clip| (clip.timeline_start, clip.source_start, clip.source_duration))
}

fn members(fixture: &Fixture, link_id: LinkId) -> Option<BTreeSet<ClipId>> {
    fixture
        .project
        .clip_link(link_id)
        .map(|link| link.clips.clone())
}

#[test]
fn split_divides_straddling_members_and_regroups_by_side() -> Result<(), Box<dyn std::error::Error>>
{
    let mut fixture = fixture(&[V, A, E, L])?;
    let (v_right, a_right, right_link) = (ClipId::new(), ClipId::new(), LinkId::new());
    let mapping = vec![LinkedClipId {
        clip_id: fixture.clips[A],
        new_clip_id: a_right,
    }];
    let command = split(&fixture, v_right, mapping, Some(right_link));
    let outcome = CommandEngine::execute_transaction(&mut fixture.project, "Split", vec![command])?;
    let [v, a, e, l] = fixture.clips;
    assert_eq!(placement(&fixture, v), Some((s(0), s(0), s(2))));
    assert_eq!(placement(&fixture, a), Some((s(0), s(0), s(2))));
    assert_eq!(placement(&fixture, v_right), Some((s(2), s(2), s(2))));
    assert_eq!(placement(&fixture, a_right), Some((s(2), s(2), s(2))));
    assert_eq!(
        members(&fixture, fixture.link_id),
        Some(BTreeSet::from([v, a, e]))
    );
    assert_eq!(
        members(&fixture, right_link),
        Some(BTreeSet::from([v_right, a_right, l]))
    );

    let redo = outcome.undo.apply(&mut fixture.project)?;
    assert_eq!(placement(&fixture, a), Some((s(0), s(0), s(4))));
    assert_eq!(placement(&fixture, a_right), None);
    assert_eq!(members(&fixture, fixture.link_id).map(|m| m.len()), Some(4));
    assert!(fixture.project.clip_link(right_link).is_none());
    redo.apply(&mut fixture.project)?;
    assert_eq!(members(&fixture, right_link).map(|m| m.len()), Some(3));
    Ok(())
}

#[test]
fn split_drops_a_side_with_one_clip() -> Result<(), Box<dyn std::error::Error>> {
    // V with E: the right side holds only V's right half, so no new group.
    let mut earlier = fixture(&[V, E])?;
    let v_right = ClipId::new();
    let command = split(&earlier, v_right, Vec::new(), None);
    CommandEngine::execute(&mut earlier.project, command)?;
    let [v, _, e, _] = earlier.clips;
    assert_eq!(
        members(&earlier, earlier.link_id),
        Some(BTreeSet::from([v, e]))
    );
    assert!(earlier.project.link_of_clip(v_right).is_none());

    // V with L: the left side holds only V, so the original group dissolves.
    let mut later = fixture(&[V, L])?;
    let (v_right, right_link) = (ClipId::new(), LinkId::new());
    let command = split(&later, v_right, Vec::new(), Some(right_link));
    CommandEngine::execute(&mut later.project, command)?;
    assert!(later.project.clip_link(later.link_id).is_none());
    assert_eq!(
        members(&later, right_link),
        Some(BTreeSet::from([v_right, later.clips[L]]))
    );
    Ok(())
}

#[test]
fn duplicate_copies_the_group_at_one_offset_into_a_new_link()
-> Result<(), Box<dyn std::error::Error>> {
    let mut fixture = fixture(&[V, A, L])?;
    CommandEngine::execute(
        &mut fixture.project,
        Command::SetClipKeyframe {
            sequence_id: fixture.sequence_id,
            track_id: fixture.tracks[A],
            clip_id: fixture.clips[A],
            property: AnimatedProperty::AudioGain,
            time: RationalTime::ZERO,
            value: 0.5,
            interpolation: KeyframeInterpolation::Linear,
        },
    )?;
    let (v_copy, a_copy, l_copy, copy_link) =
        (ClipId::new(), ClipId::new(), ClipId::new(), LinkId::new());
    let [v, a, _, l] = fixture.clips;
    CommandEngine::execute(
        &mut fixture.project,
        Command::DuplicateClip {
            sequence_id: fixture.sequence_id,
            track_id: fixture.tracks[V],
            clip_id: v,
            new_clip_id: v_copy,
            timeline_start: s(10),
            linked_ids: vec![
                LinkedClipId {
                    clip_id: l,
                    new_clip_id: l_copy,
                },
                LinkedClipId {
                    clip_id: a,
                    new_clip_id: a_copy,
                },
            ],
            new_link_id: Some(copy_link),
        },
    )?;
    assert_eq!(placement(&fixture, v_copy), Some((s(10), s(0), s(4))));
    assert_eq!(placement(&fixture, a_copy), Some((s(10), s(0), s(4))));
    assert_eq!(placement(&fixture, l_copy), Some((s(13), s(0), s(1))));
    assert_eq!(
        members(&fixture, copy_link),
        Some(BTreeSet::from([v_copy, a_copy, l_copy]))
    );
    assert_eq!(members(&fixture, fixture.link_id).map(|m| m.len()), Some(3));
    assert_eq!(fixture.project.clip_keyframes(a_copy).len(), 1);
    Ok(())
}

#[test]
fn rejects_incomplete_extra_or_reused_ids_without_mutation()
-> Result<(), Box<dyn std::error::Error>> {
    let mut fixture = fixture(&[V, A, E, L])?;
    let revision = fixture.project.revision();
    let [v, a, e, _] = fixture.clips;
    let id_for = |clip_id, new_clip_id| LinkedClipId {
        clip_id,
        new_clip_id,
    };
    let fresh = ClipId::new();
    let cases = [
        // A straddles 2 s but has no ID.
        (
            split(&fixture, ClipId::new(), vec![], Some(LinkId::new())),
            CommandError::LinkedIdsMismatch,
        ),
        // E does not straddle 2 s, so it must not be named.
        (
            split(
                &fixture,
                ClipId::new(),
                vec![id_for(a, ClipId::new()), id_for(e, ClipId::new())],
                Some(LinkId::new()),
            ),
            CommandError::LinkedIdsMismatch,
        ),
        // Three clips end up on the right, so a new link ID is required.
        (
            split(
                &fixture,
                ClipId::new(),
                vec![id_for(a, ClipId::new())],
                None,
            ),
            CommandError::LinkedIdsMismatch,
        ),
        // A new ID may not reuse an existing clip or another new ID.
        (
            split(
                &fixture,
                ClipId::new(),
                vec![id_for(a, e)],
                Some(LinkId::new()),
            ),
            CommandError::DuplicateId,
        ),
        (
            split(&fixture, fresh, vec![id_for(a, fresh)], Some(LinkId::new())),
            CommandError::DuplicateId,
        ),
        // The right group needs a link ID of its own.
        (
            split(
                &fixture,
                ClipId::new(),
                vec![id_for(a, ClipId::new())],
                Some(fixture.link_id),
            ),
            CommandError::DuplicateId,
        ),
        (
            Command::DuplicateClip {
                sequence_id: fixture.sequence_id,
                track_id: fixture.tracks[V],
                clip_id: v,
                new_clip_id: ClipId::new(),
                timeline_start: s(10),
                linked_ids: vec![],
                new_link_id: Some(LinkId::new()),
            },
            CommandError::LinkedIdsMismatch,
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
fn unlinked_edits_reject_linked_ids() -> Result<(), Box<dyn std::error::Error>> {
    let mut fixture = fixture(&[A, E])?;
    let command = split(&fixture, ClipId::new(), vec![], Some(LinkId::new()));
    assert_eq!(
        CommandEngine::execute(&mut fixture.project, command),
        Err(CommandError::LinkedIdsMismatch)
    );
    let command = split(&fixture, ClipId::new(), vec![], None);
    CommandEngine::execute(&mut fixture.project, command)?;
    Ok(())
}
