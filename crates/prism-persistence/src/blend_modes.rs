//! Storage for clip blend modes (schema v34): one row per video clip whose
//! mode is not Normal.

use super::{PersistenceError, Project, Transaction, parse_uuid};
use prism_core::ClipId;
use prism_project::ClipBlendMode;
use rusqlite::{Connection, params};
use std::collections::BTreeMap;

/// Table definition shared by fresh databases and the migration.
pub(super) const TABLE: &str = "CREATE TABLE IF NOT EXISTS clip_blend_mode (
     clip_id TEXT PRIMARY KEY NOT NULL REFERENCES clip(id) ON DELETE CASCADE,
     mode TEXT NOT NULL CHECK(mode IN ('multiply', 'screen', 'add', 'overlay'))
 );";

pub(super) fn write(
    transaction: &Transaction<'_>,
    project: &Project,
) -> Result<(), PersistenceError> {
    for (clip_id, mode) in project.clip_blend_modes() {
        transaction.execute(
            "INSERT INTO clip_blend_mode(clip_id, mode) VALUES(?1, ?2)",
            params![clip_id.as_uuid().to_string(), mode.name()],
        )?;
    }
    Ok(())
}

pub(super) fn read(
    connection: &Connection,
) -> Result<BTreeMap<ClipId, ClipBlendMode>, PersistenceError> {
    let mut statement = connection.prepare("SELECT clip_id, mode FROM clip_blend_mode")?;
    let rows = statement.query_map([], |row| {
        Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
    })?;
    let mut modes = BTreeMap::new();
    for row in rows {
        let (clip_id, mode) = row?;
        let mode =
            ClipBlendMode::from_name(&mode).ok_or_else(|| PersistenceError::InvalidEnum {
                field: "clip_blend_mode.mode",
                value: mode.clone(),
            })?;
        modes.insert(
            ClipId::from_uuid(parse_uuid("clip_blend_mode.clip_id", &clip_id)?),
            mode,
        );
    }
    Ok(modes)
}

#[cfg(test)]
mod tests {
    use super::*;
    use prism_commands::{Command, CommandEngine};
    use prism_core::{MediaAssetId, SequenceId, TrackId};
    use prism_project::TrackKind;
    use prism_timeline::RationalTime;

    #[test]
    fn blend_modes_round_trip_and_migrate_from_v33() -> Result<(), Box<dyn std::error::Error>> {
        let mut project = Project::new("Blend");
        let (media_id, sequence_id, track_id) =
            (MediaAssetId::new(), SequenceId::new(), TrackId::new());
        let (top, plain) = (ClipId::new(), ClipId::new());
        let mut commands = vec![
            Command::ImportMedia {
                id: media_id,
                source_path: "clip.mov".to_owned(),
            },
            Command::CreateSequence {
                id: sequence_id,
                name: "Main".to_owned(),
            },
            Command::CreateTrack {
                sequence_id,
                id: track_id,
                kind: TrackKind::Video,
            },
        ];
        for (id, start) in [(top, 0), (plain, 5)] {
            commands.push(Command::InsertClip {
                sequence_id,
                track_id,
                id,
                media_id,
                timeline_start: RationalTime::from_integer(start),
                source_start: RationalTime::ZERO,
                source_duration: RationalTime::from_integer(2),
            });
        }
        commands.push(Command::SetClipBlendMode {
            sequence_id,
            track_id,
            clip_id: top,
            mode: ClipBlendMode::Overlay,
        });
        CommandEngine::execute_transaction(&mut project, "Blend", commands)?;
        let mut connection = Connection::open_in_memory()?;
        crate::save_to_connection(&mut connection, &project)?;
        let restored = crate::load_from_connection(&connection)?;
        assert_eq!(restored.clip_blend_mode(top), ClipBlendMode::Overlay);
        assert_eq!(restored.clip_blend_mode(plain), ClipBlendMode::Normal);
        assert_eq!(restored.clip_blend_modes().len(), 1);

        connection.execute_batch("DROP TABLE clip_blend_mode; PRAGMA user_version = 33;")?;
        let migrated = crate::load_from_connection(&connection)?;
        assert!(migrated.clip_blend_modes().is_empty());
        let version: u32 = connection.query_row("PRAGMA user_version", [], |row| row.get(0))?;
        assert_eq!(version, crate::STORAGE_SCHEMA_VERSION);
        Ok(())
    }
}
