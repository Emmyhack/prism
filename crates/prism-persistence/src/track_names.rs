//! Storage for track names (#629, schema v69): one row per named track.

use super::{PersistenceError, Project, Transaction, parse_uuid};
use prism_core::TrackId;
use rusqlite::{Connection, params};
use std::collections::BTreeMap;

/// Table definition shared by fresh databases and the migration.
pub(super) const TABLE: &str = "CREATE TABLE IF NOT EXISTS track_name (
     track_id TEXT PRIMARY KEY NOT NULL REFERENCES track(id) ON DELETE CASCADE,
     name TEXT NOT NULL CHECK(length(trim(name)) > 0)
 );";

pub(super) fn write(
    transaction: &Transaction<'_>,
    project: &Project,
) -> Result<(), PersistenceError> {
    for (track_id, name) in project.track_names() {
        transaction.execute(
            "INSERT INTO track_name(track_id, name) VALUES(?1, ?2)",
            params![track_id.as_uuid().to_string(), name],
        )?;
    }
    Ok(())
}

pub(super) fn read(connection: &Connection) -> Result<BTreeMap<TrackId, String>, PersistenceError> {
    let mut statement = connection.prepare("SELECT track_id, name FROM track_name")?;
    let rows = statement.query_map([], |row| {
        Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
    })?;
    let mut names = BTreeMap::new();
    for row in rows {
        let (track_id, name) = row?;
        names.insert(
            TrackId::from_uuid(parse_uuid("track_name.track_id", &track_id)?),
            name,
        );
    }
    Ok(names)
}

#[cfg(test)]
mod tests {
    use super::*;
    use prism_commands::{Command, CommandEngine};
    use prism_core::SequenceId;
    use prism_project::TrackKind;

    #[test]
    fn names_round_trip_follow_duplicates_and_migrate_from_v68()
    -> Result<(), Box<dyn std::error::Error>> {
        let mut project = Project::new("Names");
        let (sequence_id, video, audio) = (SequenceId::new(), TrackId::new(), TrackId::new());
        CommandEngine::execute_transaction(
            &mut project,
            "Setup",
            vec![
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
                Command::RenameTrack {
                    sequence_id,
                    track_id: video,
                    name: "  Interviews ".to_owned(),
                },
            ],
        )?;
        assert_eq!(project.track_name(video), Some("Interviews"));
        assert_eq!(project.track_name(audio), None);
        let copy = SequenceId::new();
        CommandEngine::execute_transaction(
            &mut project,
            "Duplicate",
            vec![Command::DuplicateSequence {
                sequence_id,
                id: copy,
                name: "Copy".to_owned(),
            }],
        )?;
        let copied = project.sequences[&copy].tracks[0].id;
        assert_eq!(project.track_name(copied), Some("Interviews"));

        let folder = std::env::temp_dir().join(format!("prism-track-names-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder)?;
        let path = folder.join("names.prism");
        crate::save_atomic(&project, &path)?;
        let restored = crate::load(&path)?;
        assert_eq!(restored.track_names(), project.track_names());

        // A v68 file has no table; it opens with no names.
        let connection = Connection::open(&path)?;
        connection.execute_batch("DROP TABLE track_name; PRAGMA user_version = 68;")?;
        drop(connection);
        let migrated = crate::load(&path)?;
        assert!(migrated.track_names().is_empty());
        crate::save_atomic(&migrated, &path)?;
        std::fs::remove_dir_all(&folder)?;
        Ok(())
    }
}
