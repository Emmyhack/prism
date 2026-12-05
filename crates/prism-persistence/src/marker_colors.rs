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

pub(super) const MARKER_DURATION_TABLE: &str = "CREATE TABLE IF NOT EXISTS marker_duration (
    marker_id TEXT PRIMARY KEY,
    duration_value INTEGER NOT NULL CHECK(duration_value > 0),
    duration_scale INTEGER NOT NULL CHECK(duration_scale > 0)
);";

pub(super) fn write_marker_durations(
    transaction: &Transaction<'_>,
    project: &Project,
) -> Result<(), PersistenceError> {
    for (id, duration) in project.marker_durations() {
        transaction.execute(
            "INSERT INTO marker_duration(marker_id, duration_value, duration_scale) VALUES(?1, ?2, ?3)",
            params![id.as_uuid().to_string(), duration.value(), i64::from(duration.timescale())],
        )?;
    }
    Ok(())
}

pub(super) fn read_marker_durations(
    connection: &Connection,
) -> Result<BTreeMap<MarkerId, prism_timeline::RationalTime>, PersistenceError> {
    let mut statement = connection
        .prepare("SELECT marker_id, duration_value, duration_scale FROM marker_duration")?;
    let rows = statement.query_map([], |row| {
        Ok((
            row.get::<_, String>(0)?,
            row.get::<_, i64>(1)?,
            row.get::<_, i64>(2)?,
        ))
    })?;
    rows.map(|row| {
        let (raw_id, value, scale) = row?;
        let id = MarkerId::from_uuid(parse_uuid("marker_duration.marker_id", &raw_id)?);
        Ok((
            id,
            super::read_time(value, scale, "marker_duration.duration_scale")?,
        ))
    })
    .collect()
}

pub(super) const MARKER_COMMENT_TABLE: &str = "CREATE TABLE IF NOT EXISTS marker_comment (
     marker_id TEXT PRIMARY KEY,
     comment TEXT NOT NULL
 );";

pub(super) fn write_marker_comments(
    transaction: &Transaction<'_>,
    project: &Project,
) -> Result<(), PersistenceError> {
    let mut insert =
        transaction.prepare("INSERT INTO marker_comment(marker_id, comment) VALUES(?1, ?2)")?;
    for (id, comment) in project.marker_comments() {
        insert.execute(params![id.as_uuid().to_string(), comment])?;
    }
    Ok(())
}

pub(super) fn read_marker_comments(
    connection: &Connection,
) -> Result<BTreeMap<MarkerId, String>, PersistenceError> {
    let mut statement = connection.prepare("SELECT marker_id, comment FROM marker_comment")?;
    let rows = statement.query_map([], |row| {
        Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
    })?;
    let mut comments = BTreeMap::new();
    for row in rows {
        let (id, comment) = row?;
        comments.insert(
            MarkerId::from_uuid(parse_uuid("marker_comment.marker_id", &id)?),
            comment,
        );
    }
    Ok(comments)
}
