//! Storage for Maintain Audio Pitch (#572, schema v63): one row per audio
//! clip whose pitch follows its speed.

use super::{PersistenceError, Project, Transaction, parse_uuid};
use prism_core::ClipId;
use rusqlite::{Connection, params};
use std::collections::BTreeSet;

/// Table definition shared by fresh databases and the migration.
pub(super) const TABLE: &str = "CREATE TABLE IF NOT EXISTS clip_pitch_follows_speed (
     clip_id TEXT PRIMARY KEY NOT NULL REFERENCES clip(id) ON DELETE CASCADE
 );";

pub(super) fn write(
    transaction: &Transaction<'_>,
    project: &Project,
) -> Result<(), PersistenceError> {
    for clip_id in project.clips_with_pitch_following_speed() {
        transaction.execute(
            "INSERT INTO clip_pitch_follows_speed(clip_id) VALUES(?1)",
            params![clip_id.as_uuid().to_string()],
        )?;
    }
    Ok(())
}

pub(super) fn read(connection: &Connection) -> Result<BTreeSet<ClipId>, PersistenceError> {
    let mut statement = connection.prepare("SELECT clip_id FROM clip_pitch_follows_speed")?;
    let rows = statement.query_map([], |row| row.get::<_, String>(0))?;
    let mut clips = BTreeSet::new();
    for row in rows {
        clips.insert(ClipId::from_uuid(parse_uuid(
            "clip_pitch_follows_speed.clip_id",
            &row?,
        )?));
    }
    Ok(clips)
}

#[cfg(test)]
mod tests {
    use super::*;
    use prism_commands::{Command, CommandEngine};
    use prism_core::{MediaAssetId, SequenceId, TrackId};
    use prism_project::TrackKind;
    use prism_timeline::RationalTime;

    #[test]
    fn pitch_setting_round_trips_and_migrates_from_v62() -> Result<(), Box<dyn std::error::Error>> {
        let mut project = Project::new("Pitch");
        let (media_id, sequence_id, track_id) =
            (MediaAssetId::new(), SequenceId::new(), TrackId::new());
        let (tape, kept) = (ClipId::new(), ClipId::new());
        let mut commands = vec![
            Command::ImportMedia {
                id: media_id,
                source_path: "voice.wav".to_owned(),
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
        for (id, start) in [(tape, 0), (kept, 5)] {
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
        commands.push(Command::SetClipMaintainPitch {
            sequence_id,
            track_id,
            clip_id: tape,
            maintain: false,
        });
        CommandEngine::execute_transaction(&mut project, "Pitch", commands)?;
        let mut connection = Connection::open_in_memory()?;
        crate::save_to_connection(&mut connection, &project)?;
        let restored = crate::load_from_connection(&connection)?;
        assert!(!restored.clip_maintains_pitch(tape));
        assert!(restored.clip_maintains_pitch(kept));
        assert_eq!(restored.clips_with_pitch_following_speed().len(), 1);

        connection
            .execute_batch("DROP TABLE clip_pitch_follows_speed; PRAGMA user_version = 62;")?;
        let migrated = crate::load_from_connection(&connection)?;
        assert!(migrated.clips_with_pitch_following_speed().is_empty());
        let version: u32 = connection.query_row("PRAGMA user_version", [], |row| row.get(0))?;
        assert_eq!(version, crate::STORAGE_SCHEMA_VERSION);
        crate::save_to_connection(&mut connection, &migrated)?;
        Ok(())
    }
}
