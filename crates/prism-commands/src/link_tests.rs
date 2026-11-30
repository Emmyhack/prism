//! Persisted linked-clip group commands (Task 7).

use super::{Command, CommandEngine, CommandError, Event};
use prism_core::{ClipId, LinkId, MediaAssetId, SequenceId, TrackId};
use prism_project::{ClipLinkViolation, Project, TrackKind};
use prism_timeline::RationalTime;

struct Fixture {
    project: Project,
    sequence_id: SequenceId,
    tracks: [TrackId; 3],
    /// Clip at 0 s on each track, in track order.
    clips: [ClipId; 3],
    /// Second clip on the video track, at 2 s.
    later_video_clip: ClipId,
}

/// One video and two audio tracks, each with a clip at 0 s.
fn fixture() -> Result<Fixture, Box<dyn std::error::Error>> {
    let mut project = Project::new("Links");
    let media_id = MediaAssetId::new();
    let sequence_id = SequenceId::new();
    let tracks = [TrackId::new(), TrackId::new(), TrackId::new()];
    let clips = [ClipId::new(), ClipId::new(), ClipId::new()];
    let later_video_clip = ClipId::new();
    let mut commands = vec![
        Command::ImportMedia {
            id: media_id,
            source_path: "/media/interview.mov".to_owned(),
        },
        Command::CreateSequence {
            id: sequence_id,
            name: "Main".to_owned(),
        },
    ];
    for (index, (track_id, clip_id)) in tracks.iter().zip(clips).enumerate() {
        commands.push(Command::CreateTrack {
            sequence_id,
            id: *track_id,
            kind: if index == 0 {
                TrackKind::Video
            } else {
                TrackKind::Audio
            },
        });
        commands.push(Command::InsertClip {
            sequence_id,
            track_id: *track_id,
            id: clip_id,
            media_id,
            timeline_start: RationalTime::ZERO,
            source_start: RationalTime::ZERO,
            source_duration: RationalTime::from_integer(2),
        });
    }
    commands.push(Command::InsertClip {
        sequence_id,
        track_id: tracks[0],
        id: later_video_clip,
        media_id,
        timeline_start: RationalTime::from_integer(2),
        source_start: RationalTime::ZERO,
        source_duration: RationalTime::from_integer(2),
    });
    CommandEngine::execute_transaction(&mut project, "Fixture", commands)?;
    Ok(Fixture {
        project,
        sequence_id,
        tracks,
        clips,
        later_video_clip,
    })
}

fn link(sequence_id: SequenceId, link_id: LinkId, clip_ids: Vec<ClipId>) -> Command {
    Command::LinkClips {
        sequence_id,
        link_id,
        clip_ids,
    }
}

#[test]
fn links_clips_on_distinct_tracks() -> Result<(), Box<dyn std::error::Error>> {
    let mut fixture = fixture()?;
    let link_id = LinkId::new();
    let command = link(fixture.sequence_id, link_id, fixture.clips.to_vec());
    let events = CommandEngine::execute(&mut fixture.project, command)?;
    assert_eq!(
        events,
        vec![Event::ClipsLinked {
            id: link_id,
            clip_count: 3
        }]
    );
    for clip_id in fixture.clips {
        assert_eq!(
            fixture.project.link_of_clip(clip_id).map(|link| link.id),
            Some(link_id)
        );
    }
    assert!(
        fixture
            .project
            .link_of_clip(fixture.later_video_clip)
            .is_none()
    );
    Ok(())
}

#[test]
fn rejects_invalid_link_requests_without_mutation() -> Result<(), Box<dyn std::error::Error>> {
    let mut fixture = fixture()?;
    let [video, audio, _] = fixture.clips;
    let existing = LinkId::new();
    CommandEngine::execute(
        &mut fixture.project,
        link(fixture.sequence_id, existing, vec![video, audio]),
    )?;
    let revision = fixture.project.revision();
    let cases = [
        (
            vec![video],
            CommandError::InvalidLink(ClipLinkViolation::TooFewClips),
        ),
        (vec![audio, audio], CommandError::DuplicateId),
        (
            vec![video, fixture.later_video_clip],
            CommandError::InvalidLink(ClipLinkViolation::SharedTrack),
        ),
        (
            vec![fixture.clips[2], ClipId::new()],
            CommandError::ClipNotFound,
        ),
        (
            vec![audio, fixture.clips[2]],
            CommandError::InvalidLink(ClipLinkViolation::ClipInMultipleLinks),
        ),
    ];
    for (clip_ids, expected) in cases {
        let command = link(fixture.sequence_id, LinkId::new(), clip_ids);
        assert_eq!(
            CommandEngine::execute(&mut fixture.project, command),
            Err(expected)
        );
    }
    let reused_id = link(
        fixture.sequence_id,
        existing,
        vec![fixture.later_video_clip, fixture.clips[2]],
    );
    assert_eq!(
        CommandEngine::execute(&mut fixture.project, reused_id),
        Err(CommandError::DuplicateId)
    );
    assert_eq!(fixture.project.revision(), revision);
    assert_eq!(fixture.project.clip_links().count(), 1);
    Ok(())
}

#[test]
fn locked_tracks_block_link_and_unlink() -> Result<(), Box<dyn std::error::Error>> {
    let mut fixture = fixture()?;
    let link_id = LinkId::new();
    let members = vec![fixture.clips[0], fixture.clips[1]];
    CommandEngine::execute(
        &mut fixture.project,
        link(fixture.sequence_id, link_id, members.clone()),
    )?;
    CommandEngine::execute(
        &mut fixture.project,
        Command::SetTrackLocked {
            sequence_id: fixture.sequence_id,
            track_id: fixture.tracks[1],
            locked: true,
        },
    )?;
    let unlink = Command::UnlinkClips {
        sequence_id: fixture.sequence_id,
        link_id,
    };
    assert_eq!(
        CommandEngine::execute(&mut fixture.project, unlink),
        Err(CommandError::TrackLocked)
    );
    let relink = link(
        fixture.sequence_id,
        LinkId::new(),
        vec![fixture.clips[1], fixture.clips[2]],
    );
    assert_eq!(
        CommandEngine::execute(&mut fixture.project, relink),
        Err(CommandError::TrackLocked)
    );
    Ok(())
}

#[test]
fn unlink_dissolves_group_and_keeps_clips() -> Result<(), Box<dyn std::error::Error>> {
    let mut fixture = fixture()?;
    let link_id = LinkId::new();
    CommandEngine::execute(
        &mut fixture.project,
        link(fixture.sequence_id, link_id, fixture.clips.to_vec()),
    )?;
    assert_eq!(
        CommandEngine::execute(
            &mut fixture.project,
            Command::UnlinkClips {
                sequence_id: SequenceId::new(),
                link_id,
            }
        ),
        Err(CommandError::LinkNotFound)
    );
    let events = CommandEngine::execute(
        &mut fixture.project,
        Command::UnlinkClips {
            sequence_id: fixture.sequence_id,
            link_id,
        },
    )?;
    assert_eq!(events, vec![Event::ClipsUnlinked { id: link_id }]);
    assert_eq!(fixture.project.clip_links().count(), 0);
    let sequence = &fixture.project.sequences[&fixture.sequence_id];
    assert_eq!(
        sequence.tracks.iter().map(|t| t.clips.len()).sum::<usize>(),
        4
    );
    assert_eq!(
        CommandEngine::execute(
            &mut fixture.project,
            Command::UnlinkClips {
                sequence_id: fixture.sequence_id,
                link_id,
            }
        ),
        Err(CommandError::LinkNotFound)
    );
    Ok(())
}

#[test]
fn deleting_members_shrinks_then_dissolves_group() -> Result<(), Box<dyn std::error::Error>> {
    let mut fixture = fixture()?;
    let link_id = LinkId::new();
    CommandEngine::execute(
        &mut fixture.project,
        link(fixture.sequence_id, link_id, fixture.clips.to_vec()),
    )?;
    CommandEngine::execute(
        &mut fixture.project,
        Command::DeleteClip {
            sequence_id: fixture.sequence_id,
            track_id: fixture.tracks[2],
            clip_id: fixture.clips[2],
        },
    )?;
    let remaining = fixture
        .project
        .clip_link(link_id)
        .ok_or("group dissolved too early")?;
    assert_eq!(remaining.clips.len(), 2);
    CommandEngine::execute(
        &mut fixture.project,
        Command::RippleDelete {
            sequence_id: fixture.sequence_id,
            track_id: fixture.tracks[1],
            clip_id: fixture.clips[1],
        },
    )?;
    assert!(fixture.project.clip_link(link_id).is_none());
    assert!(fixture.project.link_of_clip(fixture.clips[0]).is_none());
    Ok(())
}

#[test]
fn undo_and_redo_restore_link_state() -> Result<(), Box<dyn std::error::Error>> {
    let mut fixture = fixture()?;
    let link_id = LinkId::new();
    let command = link(fixture.sequence_id, link_id, fixture.clips.to_vec());
    let outcome = CommandEngine::execute_transaction(&mut fixture.project, "Link", vec![command])?;
    let redo = outcome.undo.apply(&mut fixture.project)?;
    assert!(fixture.project.clip_link(link_id).is_none());
    redo.apply(&mut fixture.project)?;
    assert_eq!(
        fixture
            .project
            .clip_link(link_id)
            .map(|link| link.clips.len()),
        Some(3)
    );
    Ok(())
}
