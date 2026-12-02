//! Storage for track sync-lock (schema v16). Only tracks with sync-lock
//! turned off are stored, so older projects open with every track locked.

use super::{PersistenceError, Project, Transaction, parse_uuid};
use prism_core::TrackId;
use rusqlite::{Connection, params};
use std::collections::BTreeSet;

/// Table definition shared by fresh databases and the v15 to v16 migration.
pub(super) const SYNC_OFF_TABLE: &str = "CREATE TABLE IF NOT EXISTS track_sync_off (
     track_id TEXT PRIMARY KEY REFERENCES track(id) ON DELETE CASCADE
 );";

pub(super) fn write_sync_off(
    transaction: &Transaction<'_>,
    project: &Project,
) -> Result<(), PersistenceError> {
    for track_id in project.sync_off_tracks() {
        transaction.execute(
            "INSERT INTO track_sync_off(track_id) VALUES(?1)",
            params![track_id.as_uuid().to_string()],
        )?;
    }
    Ok(())
}

pub(super) fn read_sync_off(
    connection: &Connection,
) -> Result<BTreeSet<TrackId>, PersistenceError> {
    let mut statement =
        connection.prepare("SELECT track_id FROM track_sync_off ORDER BY track_id")?;
    let rows = statement.query_map([], |row| row.get::<_, String>(0))?;
    let mut tracks = BTreeSet::new();
    for row in rows {
        tracks.insert(TrackId::from_uuid(parse_uuid(
            "track_sync_off.track_id",
            &row?,
        )?));
    }
    Ok(tracks)
}
