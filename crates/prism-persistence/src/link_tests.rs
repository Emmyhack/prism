//! Schema v13 linked-clip group storage.

use super::{PersistenceError, load, load_from_connection, save_atomic, save_to_connection};
use prism_commands::{Command, CommandEngine};
use prism_core::{ClipId, LinkId, MediaAssetId, SequenceId, TrackId};
use prism_project::{Project, TrackKind};
use prism_timeline::RationalTime;
use rusqlite::Connection;

/// A video clip and an audio clip linked together, plus an unlinked clip.
fn linked_project() -> Result<(Project, LinkId, [ClipId; 3]), Box<dyn std::error::Error>> {
    let mut project = Project::new("Linked");
    let media_id = MediaAssetId::new();
    let sequence_id = SequenceId::new();
    let (video, audio) = (TrackId::new(), TrackId::new());
    let clips = [ClipId::new(), ClipId::new(), ClipId::new()];
    let link_id = LinkId::new();
    let clip = |track_id, id, start| Command::InsertClip {
        sequence_id,
        track_id,
        id,
        media_id,
        timeline_start: RationalTime::from_integer(start),
        source_start: RationalTime::ZERO,
        source_duration: RationalTime::from_integer(1),
    };
    CommandEngine::execute_transaction(
        &mut project,
        "Fixture",
        vec![
            Command::ImportMedia {
                id: media_id,
                source_path: "/media/interview.mov".to_owned(),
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
            clip(video, clips[0], 0),
            clip(audio, clips[1], 0),
            clip(video, clips[2], 1),
            Command::LinkClips {
                sequence_id,
                link_id,
                clip_ids: vec![clips[0], clips[1]],
            },
        ],
    )?;
    Ok((project, link_id, clips))
}

#[test]
fn links_round_trip_through_atomic_save() -> Result<(), Box<dyn std::error::Error>> {
    let (project, link_id, clips) = linked_project()?;
    let directory = std::env::temp_dir().join(format!("prism-links-{}", LinkId::new().as_uuid()));
    std::fs::create_dir(&directory)?;
    let path = directory.join("linked.prism");
    save_atomic(&project, &path)?;
    let loaded = load(&path)?;
    std::fs::remove_file(&path)?;
    std::fs::remove_dir(&directory)?;
    let link = loaded.clip_link(link_id).ok_or("link was not persisted")?;
    assert_eq!(
        link,
        project.clip_link(link_id).ok_or("missing source link")?
    );
    assert!(loaded.link_of_clip(clips[2]).is_none());
    assert_eq!(loaded.clip_links().count(), 1);
    Ok(())
}

#[test]
fn migrates_v12_project_to_empty_link_table() -> Result<(), Box<dyn std::error::Error>> {
    let (project, _, _) = linked_project()?;
    let mut connection = Connection::open_in_memory()?;
    save_to_connection(&mut connection, &project)?;
    // Recreate the v12 layout: no link table, earlier storage version.
    connection.execute_batch("DROP TABLE clip_link; PRAGMA user_version = 12;")?;
    let migrated = load_from_connection(&connection)?;
    let version: u32 = connection.query_row("PRAGMA user_version", [], |row| row.get(0))?;
    assert_eq!(version, crate::STORAGE_SCHEMA_VERSION);
    assert_eq!(migrated.clip_links().count(), 0);
    assert_eq!(
        migrated
            .sequences
            .values()
            .flat_map(|sequence| &sequence.tracks)
            .map(|track| track.clips.len())
            .sum::<usize>(),
        3
    );
    Ok(())
}

#[test]
fn rejects_stored_link_with_one_member() -> Result<(), Box<dyn std::error::Error>> {
    let (project, link_id, clips) = linked_project()?;
    let mut connection = Connection::open_in_memory()?;
    save_to_connection(&mut connection, &project)?;
    connection.execute(
        "DELETE FROM clip_link WHERE link_id = ?1 AND clip_id = ?2",
        [
            link_id.as_uuid().to_string(),
            clips[1].as_uuid().to_string(),
        ],
    )?;
    let error = load_from_connection(&connection)
        .err()
        .ok_or("a one-member link must not load")?;
    assert!(
        matches!(error, PersistenceError::Project(_)),
        "unexpected error: {error}"
    );
    Ok(())
}

#[test]
fn a_duplicated_sequence_saves_and_reopens() -> Result<(), Box<dyn std::error::Error>> {
    let (mut project, _, [clip, ..]) = linked_project()?;
    let original = project.link_of_clip(clip).ok_or("not linked")?.sequence_id;
    let copy = SequenceId::new();
    CommandEngine::execute(
        &mut project,
        Command::DuplicateSequence {
            sequence_id: original,
            id: copy,
            name: "Main Copy".to_owned(),
        },
    )?;
    let mut connection = Connection::open_in_memory()?;
    save_to_connection(&mut connection, &project)?;
    let reopened = load_from_connection(&connection)?;
    assert_eq!(reopened.sequences.len(), 2);
    assert_eq!(reopened.sequences[&copy].name, "Main Copy");
    assert_eq!(
        format!("{:?}", reopened.sequences[&copy]),
        format!("{:?}", project.sequences[&copy])
    );
    assert_eq!(reopened.clip_links().count(), 2, "the link is copied");
    Ok(())
}
