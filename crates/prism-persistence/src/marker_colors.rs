//! Storage for marker colours (schema v21): one row per sequence or clip
//! marker whose colour is not the default. Markers keep their own tables;
//! a row naming a marker that no longer exists is never written.

use super::{PersistenceError, Project, Transaction, parse_uuid};
use prism_core::MarkerId;
use prism_project::MarkerColor;
use rusqlite::{Connection, params};
use std::collections::BTreeMap;

/// Table definition shared by fresh databases and the v20 to v21 migration.
pub(super) const MARKER_COLOR_TABLE: &str = "CREATE TABLE IF NOT EXISTS marker_color (
     marker_id TEXT PRIMARY KEY,
     color TEXT NOT NULL
 );";

pub(super) fn write_marker_colors(
    transaction: &Transaction<'_>,
    project: &Project,
) -> Result<(), PersistenceError> {
    for (id, color) in project.marker_colors() {
        transaction.execute(
            "INSERT INTO marker_color(marker_id, color) VALUES(?1, ?2)",
            params![id.as_uuid().to_string(), color.name()],
        )?;
    }
    Ok(())
}

/// Reads marker colours; an unknown colour name is an error.
pub(super) fn read_marker_colors(
    connection: &Connection,
) -> Result<BTreeMap<MarkerId, MarkerColor>, PersistenceError> {
    let mut statement = connection.prepare("SELECT marker_id, color FROM marker_color")?;
    let rows = statement.query_map([], |row| {
        Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
    })?;
    let mut colors = BTreeMap::new();
    for row in rows {
        let (raw_id, name) = row?;
        let id = MarkerId::from_uuid(parse_uuid("marker_color.marker_id", &raw_id)?);
        let color = MarkerColor::from_name(&name).ok_or(PersistenceError::InvalidEnum {
            field: "marker_color.color",
            value: name,
        })?;
        colors.insert(id, color);
    }
    Ok(colors)
}
