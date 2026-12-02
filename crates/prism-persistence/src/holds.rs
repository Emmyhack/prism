//! Storage for frame holds (schema v18): one row per held video clip.

use super::{PersistenceError, Project, Transaction, parse_uuid, read_time};
use prism_core::ClipId;
use prism_timeline::RationalTime;
use rusqlite::{Connection, params};
use std::collections::BTreeMap;

/// Table definition shared by fresh databases and the v17 to v18 migration.
pub(super) const CLIP_HOLD_TABLE: &str = "CREATE TABLE IF NOT EXISTS clip_hold (
     clip_id TEXT PRIMARY KEY REFERENCES clip(id) ON DELETE CASCADE,
     time_value INTEGER NOT NULL CHECK(time_value >= 0),
     time_scale INTEGER NOT NULL CHECK(time_scale > 0)
 );";

pub(super) fn write_clip_holds(
    transaction: &Transaction<'_>,
    project: &Project,
) -> Result<(), PersistenceError> {
    for (clip_id, time) in project.clip_holds() {
        transaction.execute(
            "INSERT INTO clip_hold(clip_id, time_value, time_scale) VALUES(?1, ?2, ?3)",
            params![
                clip_id.as_uuid().to_string(),
                time.value(),
                i64::from(time.timescale())
            ],
        )?;
    }
    Ok(())
}

/// Reads holds; domain validation in `Project::restore` rejects a hold on a
/// missing or non-video clip.
pub(super) fn read_clip_holds(
    connection: &Connection,
) -> Result<BTreeMap<ClipId, RationalTime>, PersistenceError> {
    let mut statement =
        connection.prepare("SELECT clip_id, time_value, time_scale FROM clip_hold")?;
    let rows = statement.query_map([], |row| {
        Ok((
            row.get::<_, String>(0)?,
            row.get::<_, i64>(1)?,
            row.get::<_, i64>(2)?,
        ))
    })?;
    let mut holds = BTreeMap::new();
    for row in rows {
        let (raw_clip, value, scale) = row?;
        holds.insert(
            ClipId::from_uuid(parse_uuid("clip_hold.clip_id", &raw_clip)?),
            read_time(value, scale, "clip_hold.time_scale")?,
        );
    }
    Ok(holds)
}
