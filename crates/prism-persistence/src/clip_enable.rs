//! Storage for Clip Enable (#682, schema v73): one row per disabled clip.

use super::{PersistenceError, Project, Transaction, parse_uuid};
use prism_core::ClipId;
use rusqlite::{Connection, params};
use std::collections::BTreeSet;

/// Table definition shared by fresh databases and the migration.
pub(super) const TABLE: &str = "CREATE TABLE IF NOT EXISTS clip_disabled (
     clip_id TEXT PRIMARY KEY NOT NULL REFERENCES clip(id) ON DELETE CASCADE
 );";

pub(super) fn write(
    transaction: &Transaction<'_>,
    project: &Project,
) -> Result<(), PersistenceError> {
    for clip_id in project.disabled_clips() {
        transaction.execute(
            "INSERT INTO clip_disabled(clip_id) VALUES(?1)",
            params![clip_id.as_uuid().to_string()],
        )?;
    }
    Ok(())
}

pub(super) fn read(connection: &Connection) -> Result<BTreeSet<ClipId>, PersistenceError> {
    let mut statement = connection.prepare("SELECT clip_id FROM clip_disabled")?;
    let rows = statement.query_map([], |row| row.get::<_, String>(0))?;
    let mut clips = BTreeSet::new();
    for row in rows {
        clips.insert(ClipId::from_uuid(parse_uuid(
            "clip_disabled.clip_id",
            &row?,
        )?));
    }
    Ok(clips)
}

#[cfg(test)]
mod tests {
    use prism_commands::{Command, CommandEngine};
    use prism_core::{ClipId, MediaAssetId, SequenceId, TrackId};
    use prism_project::{Project, TrackKind};
    use prism_timeline::RationalTime;
    use rusqlite::Connection;

    #[test]
    fn disabled_clips_round_trip_and_migrate_from_v72() -> Result<(), Box<dyn std::error::Error>> {
        let mut project = Project::new("Enable");
        let (media, sequence, track) = (MediaAssetId::new(), SequenceId::new(), TrackId::new());
        let (shown, hidden) = (ClipId::new(), ClipId::new());
        let mut commands = vec![
            Command::ImportMedia {
                id: media,
                source_path: "/media/take.mov".to_owned(),
            },
            Command::CreateSequence {
                id: sequence,
                name: "Main".to_owned(),
            },
            Command::CreateTrack {
                sequence_id: sequence,
                id: track,
                kind: TrackKind::Video,
            },
        ];
        for (index, id) in [shown, hidden].into_iter().enumerate() {
            commands.push(Command::InsertClip {
                sequence_id: sequence,
                track_id: track,
                id,
                media_id: media,
                timeline_start: RationalTime::from_integer(i64::try_from(index)? * 2),
                source_start: RationalTime::ZERO,
                source_duration: RationalTime::from_integer(2),
            });
        }
        commands.push(Command::SetClipsEnabled {
            sequence_id: sequence,
            clip_ids: vec![hidden],
            enabled: false,
        });
        CommandEngine::execute_transaction(&mut project, "Setup", commands)?;
        let folder = std::env::temp_dir().join(format!("prism-clip-enable-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder)?;
        let path = folder.join("enable.prism");
        crate::save_atomic(&project, &path)?;
        let restored = crate::load(&path)?;
        assert!(restored.clip_enabled(shown));
        assert!(!restored.clip_enabled(hidden));

        // A v72 file has no table; every clip opens enabled.
        let connection = Connection::open(&path)?;
        connection.execute_batch("DROP TABLE clip_disabled; PRAGMA user_version = 72;")?;
        drop(connection);
        let migrated = crate::load(&path)?;
        assert!(migrated.disabled_clips().is_empty());
        crate::save_atomic(&migrated, &path)?;
        std::fs::remove_dir_all(&folder)?;
        Ok(())
    }
}
