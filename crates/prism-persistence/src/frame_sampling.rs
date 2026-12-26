//! Storage for clip frame sampling (#565, schema v62): one row per video
//! clip whose setting is not Nearest.

use super::{PersistenceError, Project, Transaction, parse_uuid};
use prism_core::ClipId;
use prism_project::FrameSampling;
use rusqlite::{Connection, params};
use std::collections::BTreeMap;

/// Table definition shared by fresh databases and the migration.
pub(super) const TABLE: &str = "CREATE TABLE IF NOT EXISTS clip_frame_sampling (
     clip_id TEXT PRIMARY KEY NOT NULL REFERENCES clip(id) ON DELETE CASCADE,
     sampling TEXT NOT NULL CHECK(sampling IN ('blend', 'opticalFlow'))
 );";

pub(super) fn write(
    transaction: &Transaction<'_>,
    project: &Project,
) -> Result<(), PersistenceError> {
    for (clip_id, sampling) in project.clip_frame_samplings() {
        transaction.execute(
            "INSERT INTO clip_frame_sampling(clip_id, sampling) VALUES(?1, ?2)",
            params![clip_id.as_uuid().to_string(), sampling.name()],
        )?;
    }
    Ok(())
}

pub(super) fn read(
    connection: &Connection,
) -> Result<BTreeMap<ClipId, FrameSampling>, PersistenceError> {
    let mut statement = connection.prepare("SELECT clip_id, sampling FROM clip_frame_sampling")?;
    let rows = statement.query_map([], |row| {
        Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
    })?;
    let mut settings = BTreeMap::new();
    for row in rows {
        let (clip_id, sampling) = row?;
        let sampling =
            FrameSampling::from_name(&sampling).ok_or_else(|| PersistenceError::InvalidEnum {
                field: "clip_frame_sampling.sampling",
                value: sampling.clone(),
            })?;
        settings.insert(
            ClipId::from_uuid(parse_uuid("clip_frame_sampling.clip_id", &clip_id)?),
            sampling,
        );
    }
    Ok(settings)
}

#[cfg(test)]
mod tests {
    use super::*;
    use prism_commands::{Command, CommandEngine};
    use prism_core::{MediaAssetId, SequenceId, TrackId};
    use prism_project::TrackKind;
    use prism_timeline::RationalTime;

    #[test]
    fn frame_sampling_round_trips_and_migrates_from_v61() -> Result<(), Box<dyn std::error::Error>>
    {
        let mut project = Project::new("Sampling");
        let (media_id, sequence_id, track_id) =
            (MediaAssetId::new(), SequenceId::new(), TrackId::new());
        let (blended, flowed, plain) = (ClipId::new(), ClipId::new(), ClipId::new());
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
        for (id, start) in [(blended, 0), (flowed, 5), (plain, 10)] {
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
        for (clip_id, sampling) in [
            (blended, FrameSampling::Blend),
            (flowed, FrameSampling::OpticalFlow),
        ] {
            commands.push(Command::SetClipFrameSampling {
                sequence_id,
                track_id,
                clip_id,
                sampling,
            });
        }
        CommandEngine::execute_transaction(&mut project, "Sampling", commands)?;
        let mut connection = Connection::open_in_memory()?;
        crate::save_to_connection(&mut connection, &project)?;
        let restored = crate::load_from_connection(&connection)?;
        assert_eq!(restored.clip_frame_sampling(blended), FrameSampling::Blend);
        assert_eq!(
            restored.clip_frame_sampling(flowed),
            FrameSampling::OpticalFlow
        );
        assert_eq!(restored.clip_frame_sampling(plain), FrameSampling::Nearest);
        assert_eq!(restored.clip_frame_samplings().len(), 2);

        connection.execute_batch("DROP TABLE clip_frame_sampling; PRAGMA user_version = 61;")?;
        let migrated = crate::load_from_connection(&connection)?;
        assert!(migrated.clip_frame_samplings().is_empty());
        let version: u32 = connection.query_row("PRAGMA user_version", [], |row| row.get(0))?;
        assert_eq!(version, crate::STORAGE_SCHEMA_VERSION);
        crate::save_to_connection(&mut connection, &migrated)?;
        Ok(())
    }
}
