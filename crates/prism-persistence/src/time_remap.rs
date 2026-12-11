//! Storage for time remaps (schema v36): one row per control point.

use super::{PersistenceError, Project, Transaction, parse_uuid, read_time};
use prism_core::ClipId;
use prism_timeline::RetimePoint;
use rusqlite::{Connection, params};
use std::collections::BTreeMap;

/// Table definition shared by fresh databases and the migration.
pub(super) const TABLE: &str = "CREATE TABLE IF NOT EXISTS clip_time_remap (
     clip_id TEXT NOT NULL REFERENCES clip(id) ON DELETE CASCADE,
     position INTEGER NOT NULL CHECK(position >= 0),
     time_value INTEGER NOT NULL CHECK(time_value >= 0),
     time_scale INTEGER NOT NULL CHECK(time_scale > 0),
     source_value INTEGER NOT NULL CHECK(source_value >= 0),
     source_scale INTEGER NOT NULL CHECK(source_scale > 0),
     PRIMARY KEY(clip_id, position)
 );";

pub(super) fn write(
    transaction: &Transaction<'_>,
    project: &Project,
) -> Result<(), PersistenceError> {
    for (clip_id, points) in project.clip_time_remaps() {
        for (position, point) in points.iter().enumerate() {
            transaction.execute(
                "INSERT INTO clip_time_remap(clip_id, position, time_value, time_scale, \
                 source_value, source_scale) VALUES(?1, ?2, ?3, ?4, ?5, ?6)",
                params![
                    clip_id.as_uuid().to_string(),
                    i64::try_from(position).unwrap_or(i64::MAX),
                    point.timeline_time.value(),
                    i64::from(point.timeline_time.timescale()),
                    point.source_time.value(),
                    i64::from(point.source_time.timescale()),
                ],
            )?;
        }
    }
    Ok(())
}

/// Reads remaps in point order; `Project::restore` checks that each fits its
/// clip.
pub(super) fn read(
    connection: &Connection,
) -> Result<BTreeMap<ClipId, Vec<RetimePoint>>, PersistenceError> {
    let mut statement = connection.prepare(
        "SELECT clip_id, time_value, time_scale, source_value, source_scale \
         FROM clip_time_remap ORDER BY clip_id, position",
    )?;
    let rows = statement.query_map([], |row| {
        Ok((
            row.get::<_, String>(0)?,
            row.get::<_, i64>(1)?,
            row.get::<_, i64>(2)?,
            row.get::<_, i64>(3)?,
            row.get::<_, i64>(4)?,
        ))
    })?;
    let mut remaps: BTreeMap<ClipId, Vec<RetimePoint>> = BTreeMap::new();
    for row in rows {
        let (clip_id, time_value, time_scale, source_value, source_scale) = row?;
        remaps
            .entry(ClipId::from_uuid(parse_uuid(
                "clip_time_remap.clip_id",
                &clip_id,
            )?))
            .or_default()
            .push(RetimePoint {
                timeline_time: read_time(time_value, time_scale, "clip_time_remap.time_scale")?,
                source_time: read_time(source_value, source_scale, "clip_time_remap.source_scale")?,
            });
    }
    Ok(remaps)
}

#[cfg(test)]
mod tests {
    use super::*;
    use prism_commands::{Command, CommandEngine};
    use prism_core::{MediaAssetId, SequenceId, TrackId};
    use prism_project::TrackKind;
    use prism_timeline::RationalTime;

    #[test]
    fn time_remaps_round_trip_and_migrate_from_v35() -> Result<(), Box<dyn std::error::Error>> {
        let mut project = Project::new("Remap");
        let (media_id, sequence_id, track_id, clip_id) = (
            MediaAssetId::new(),
            SequenceId::new(),
            TrackId::new(),
            ClipId::new(),
        );
        let s = RationalTime::from_integer;
        let points = vec![
            RetimePoint {
                timeline_time: s(0),
                source_time: s(0),
            },
            RetimePoint {
                timeline_time: s(2),
                source_time: RationalTime::new(1, 2)?,
            },
            RetimePoint {
                timeline_time: s(3),
                source_time: RationalTime::new(1, 2)?,
            },
            RetimePoint {
                timeline_time: s(4),
                source_time: s(4),
            },
        ];
        let commands = vec![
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
            Command::InsertClip {
                sequence_id,
                track_id,
                id: clip_id,
                media_id,
                timeline_start: RationalTime::ZERO,
                source_start: s(1),
                source_duration: s(4),
            },
            Command::SetClipTimeRemap {
                sequence_id,
                track_id,
                clip_id,
                points: Some(points.clone()),
            },
        ];
        CommandEngine::execute_transaction(&mut project, "Remap", commands)?;
        let mut connection = Connection::open_in_memory()?;
        crate::save_to_connection(&mut connection, &project)?;
        let restored = crate::load_from_connection(&connection)?;
        assert_eq!(restored.clip_time_remap(clip_id), Some(points.as_slice()));

        connection.execute_batch("DROP TABLE clip_time_remap; PRAGMA user_version = 35;")?;
        let migrated = crate::load_from_connection(&connection)?;
        assert!(migrated.clip_time_remaps().is_empty());
        let version: u32 = connection.query_row("PRAGMA user_version", [], |row| row.get(0))?;
        assert_eq!(version, crate::STORAGE_SCHEMA_VERSION);
        Ok(())
    }
}
