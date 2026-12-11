//! Storage for audio clip types (schema v35): one row per typed audio clip.

use super::{PersistenceError, Project, Transaction, parse_uuid};
use prism_core::ClipId;
use prism_project::AudioClipType;
use rusqlite::{Connection, params};
use std::collections::BTreeMap;

/// Table definition shared by fresh databases and the migration.
pub(super) const TABLE: &str = "CREATE TABLE IF NOT EXISTS clip_audio_type (
     clip_id TEXT PRIMARY KEY NOT NULL REFERENCES clip(id) ON DELETE CASCADE,
     kind TEXT NOT NULL CHECK(kind IN ('dialogue', 'music', 'sfx', 'ambience'))
 );";

pub(super) fn write(
    transaction: &Transaction<'_>,
    project: &Project,
) -> Result<(), PersistenceError> {
    for (clip_id, kind) in project.clip_audio_types() {
        transaction.execute(
            "INSERT INTO clip_audio_type(clip_id, kind) VALUES(?1, ?2)",
            params![clip_id.as_uuid().to_string(), kind.name()],
        )?;
    }
    Ok(())
}

pub(super) fn read(
    connection: &Connection,
) -> Result<BTreeMap<ClipId, AudioClipType>, PersistenceError> {
    let mut statement = connection.prepare("SELECT clip_id, kind FROM clip_audio_type")?;
    let rows = statement.query_map([], |row| {
        Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
    })?;
    let mut kinds = BTreeMap::new();
    for row in rows {
        let (clip_id, kind) = row?;
        let kind =
            AudioClipType::from_name(&kind).ok_or_else(|| PersistenceError::InvalidEnum {
                field: "clip_audio_type.kind",
                value: kind.clone(),
            })?;
        kinds.insert(
            ClipId::from_uuid(parse_uuid("clip_audio_type.clip_id", &clip_id)?),
            kind,
        );
    }
    Ok(kinds)
}

#[cfg(test)]
mod tests {
    use super::*;
    use prism_commands::{Command, CommandEngine};
    use prism_core::{MediaAssetId, SequenceId, TrackId};
    use prism_project::TrackKind;
    use prism_timeline::RationalTime;

    #[test]
    fn audio_types_round_trip_and_migrate_from_v34() -> Result<(), Box<dyn std::error::Error>> {
        let mut project = Project::new("Sound");
        let (media_id, sequence_id, track_id) =
            (MediaAssetId::new(), SequenceId::new(), TrackId::new());
        let (voice, plain) = (ClipId::new(), ClipId::new());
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
                kind: TrackKind::Audio,
            },
        ];
        for (id, start) in [(voice, 0), (plain, 5)] {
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
        commands.push(Command::SetClipAudioType {
            sequence_id,
            track_id,
            clip_id: voice,
            kind: Some(AudioClipType::Dialogue),
        });
        CommandEngine::execute_transaction(&mut project, "Sound", commands)?;
        let mut connection = Connection::open_in_memory()?;
        crate::save_to_connection(&mut connection, &project)?;
        let restored = crate::load_from_connection(&connection)?;
        assert_eq!(
            restored.clip_audio_type(voice),
            Some(AudioClipType::Dialogue)
        );
        assert_eq!(restored.clip_audio_type(plain), None);
        assert_eq!(restored.clip_audio_types().len(), 1);

        connection.execute_batch("DROP TABLE clip_audio_type; PRAGMA user_version = 34;")?;
        let migrated = crate::load_from_connection(&connection)?;
        assert!(migrated.clip_audio_types().is_empty());
        let version: u32 = connection.query_row("PRAGMA user_version", [], |row| row.get(0))?;
        assert_eq!(version, crate::STORAGE_SCHEMA_VERSION);
        Ok(())
    }
}
