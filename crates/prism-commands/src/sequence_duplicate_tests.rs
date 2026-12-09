//! Duplicating sequences.

use super::hold_tests::{Fixture, TestResult, fixture, s};
use super::{Command, CommandEngine, CommandError, Event};
use prism_core::{LinkId, MarkerId, SequenceId};
use prism_project::{AudioClipType, ClipBlendMode, TrackAudio};
use std::collections::BTreeSet;

/// Gives the fixture's sequence something of every kind to copy.
fn dress(fixture: &mut Fixture, marker: MarkerId, link: LinkId) -> TestResult {
    let sequence_id = fixture.sequence_id;
    let project = &mut fixture.project;
    project.set_clip_audio_type(fixture.sound, Some(AudioClipType::Music));
    project.set_clip_blend_mode(fixture.clip, ClipBlendMode::Screen);
    project.set_master_gain(sequence_id, 0.5);
    project.set_track_audio(
        fixture.audio,
        TrackAudio {
            gain: 0.5,
            ..TrackAudio::default()
        },
    );
    project.set_sync_locked(fixture.video, false);
    CommandEngine::execute_transaction(
        project,
        "Setup",
        vec![
            Command::AddMarker {
                sequence_id,
                id: marker,
                time: s(1),
                label: "Look".to_owned(),
            },
            Command::SetMarkerComment {
                marker_id: marker,
                comment: "Tighten".to_owned(),
            },
            Command::LinkClips {
                sequence_id,
                link_id: link,
                clip_ids: vec![fixture.clip, fixture.sound],
            },
            Command::SetClipHold {
                sequence_id,
                track_id: fixture.video,
                clip_id: fixture.clip,
                hold: Some(s(2)),
            },
        ],
    )?;
    Ok(())
}

#[test]
fn a_duplicate_copies_everything_under_new_ids_with_undo() -> TestResult {
    let mut fixture = fixture()?;
    let (sequence_id, marker, link) = (fixture.sequence_id, MarkerId::new(), LinkId::new());
    dress(&mut fixture, marker, link)?;
    let project = &mut fixture.project;

    let copy_id = SequenceId::new();
    let outcome = CommandEngine::execute_transaction(
        project,
        "Duplicate sequence",
        vec![Command::DuplicateSequence {
            sequence_id,
            id: copy_id,
            name: "Main copy".to_owned(),
        }],
    )?;
    assert_eq!(
        outcome.events,
        vec![Event::SequenceDuplicated {
            source_id: sequence_id,
            id: copy_id,
            clip_count: 2,
        }]
    );
    let (original, copy) = (
        &project.sequences[&sequence_id],
        &project.sequences[&copy_id],
    );
    assert_eq!(copy.name, "Main copy");
    assert_eq!(copy.tracks.len(), 2);
    let ids = |sequence: &prism_project::Sequence| {
        sequence
            .tracks
            .iter()
            .flat_map(|track| {
                std::iter::once(track.id.as_uuid())
                    .chain(track.clips.iter().map(|clip| clip.id.as_uuid()))
            })
            .chain(sequence.markers.iter().map(|marker| marker.id.as_uuid()))
            .collect::<BTreeSet<_>>()
    };
    assert!(ids(original).is_disjoint(&ids(copy)), "no shared IDs");
    let (video, sound) = (&copy.tracks[0], copy.tracks[1].clips[0].id);
    let clip = video.clips[0].id;
    assert_eq!(video.clips[0].source_start, s(1), "same footage");
    assert_eq!(project.clip_blend_mode(clip), ClipBlendMode::Screen);
    assert_eq!(project.clip_audio_type(sound), Some(AudioClipType::Music));
    assert_eq!(project.clip_hold(clip), Some(s(2)));
    assert!((project.master_gain(copy_id) - 0.5).abs() < f32::EPSILON);
    assert!((project.track_audio(copy.tracks[1].id).gain - 0.5).abs() < f32::EPSILON);
    assert!(!project.is_sync_locked(video.id));
    assert_eq!(project.marker_comment(copy.markers[0].id), "Tighten");
    let copied_link = project.link_of_clip(clip).ok_or("copy not linked")?;
    assert_eq!(copied_link.sequence_id, copy_id);
    assert_eq!(copied_link.clips, BTreeSet::from([clip, sound]));
    assert_eq!(project.link_of_clip(fixture.clip).map(|l| l.id), Some(link));

    // Duplicating again with a taken ID is refused.
    assert_eq!(
        CommandEngine::execute(
            project,
            Command::DuplicateSequence {
                sequence_id,
                id: copy_id,
                name: "Again".to_owned(),
            }
        ),
        Err(CommandError::DuplicateId)
    );
    outcome.undo.apply(project)?;
    assert_eq!(project.sequences.len(), 1);
    assert_eq!(project.clip_hold(clip), None);
    assert_eq!(project.link_of_clip(clip), None);
    Ok(())
}

#[test]
fn a_duplicate_needs_a_name_and_a_sequence() -> TestResult {
    let mut fixture = fixture()?;
    let duplicate = |sequence_id, name: &str| Command::DuplicateSequence {
        sequence_id,
        id: SequenceId::new(),
        name: name.to_owned(),
    };
    assert_eq!(
        CommandEngine::execute(&mut fixture.project, duplicate(fixture.sequence_id, " ")),
        Err(CommandError::EmptyField { field: "name" })
    );
    assert_eq!(
        CommandEngine::execute(&mut fixture.project, duplicate(SequenceId::new(), "Lost")),
        Err(CommandError::SequenceNotFound)
    );
    Ok(())
}
