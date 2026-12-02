//! Storage for clip markers on source media (schema v17).

use super::{PersistenceError, Project, Transaction, parse_uuid, read_time};
use prism_core::{MarkerId, MediaAssetId};
use prism_project::SourceMarker;
use rusqlite::{Connection, params};
use std::collections::BTreeMap;

/// Table definition shared by fresh databases and the v16 to v17 migration.
pub(super) const SOURCE_MARKER_TABLE: &str = "CREATE TABLE IF NOT EXISTS source_marker (
     id TEXT PRIMARY KEY,
     media_id TEXT NOT NULL REFERENCES media(id) ON DELETE CASCADE,
     time_value INTEGER NOT NULL CHECK(time_value >= 0),
     time_scale INTEGER NOT NULL CHECK(time_scale > 0),
     label TEXT NOT NULL
 );";

pub(super) fn write_source_markers(
    transaction: &Transaction<'_>,
    project: &Project,
) -> Result<(), PersistenceError> {
    for marker in project.source_markers() {
        transaction.execute(
            "INSERT INTO source_marker(id, media_id, time_value, time_scale, label)
             VALUES(?1, ?2, ?3, ?4, ?5)",
            params![
                marker.id.as_uuid().to_string(),
                marker.media_id.as_uuid().to_string(),
                marker.time.value(),
                i64::from(marker.time.timescale()),
                marker.label,
            ],
        )?;
    }
    Ok(())
}

/// Reads clip markers; domain validation in `Project::restore` rejects any
/// that reference missing media or reuse a sequence marker's ID.
pub(super) fn read_source_markers(
    connection: &Connection,
) -> Result<BTreeMap<MarkerId, SourceMarker>, PersistenceError> {
    let mut statement = connection
        .prepare("SELECT id, media_id, time_value, time_scale, label FROM source_marker")?;
    let rows = statement.query_map([], |row| {
        Ok((
            row.get::<_, String>(0)?,
            row.get::<_, String>(1)?,
            row.get::<_, i64>(2)?,
            row.get::<_, i64>(3)?,
            row.get::<_, String>(4)?,
        ))
    })?;
    let mut markers = BTreeMap::new();
    for row in rows {
        let (raw_id, raw_media, value, scale, label) = row?;
        let id = MarkerId::from_uuid(parse_uuid("source_marker.id", &raw_id)?);
        markers.insert(
            id,
            SourceMarker {
                id,
                media_id: MediaAssetId::from_uuid(parse_uuid(
                    "source_marker.media_id",
                    &raw_media,
                )?),
                time: read_time(value, scale, "source_marker.time_scale")?,
                label,
            },
        );
    }
    Ok(markers)
}
