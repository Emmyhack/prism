//! Storage for captions (schema v19), one row per caption.

use super::{PersistenceError, Project, Transaction, parse_uuid, read_time};
use prism_core::{CaptionId, SequenceId};
use prism_project::Caption;
use rusqlite::{Connection, params};
use std::collections::BTreeMap;

/// Table definition shared by fresh databases and the v18 to v19 migration.
pub(super) const CAPTION_TABLE: &str = "CREATE TABLE IF NOT EXISTS caption (
     id TEXT PRIMARY KEY,
     sequence_id TEXT NOT NULL REFERENCES sequence(id) ON DELETE CASCADE,
     start_value INTEGER NOT NULL CHECK(start_value >= 0),
     start_scale INTEGER NOT NULL CHECK(start_scale > 0),
     duration_value INTEGER NOT NULL CHECK(duration_value > 0),
     duration_scale INTEGER NOT NULL CHECK(duration_scale > 0),
     text TEXT NOT NULL
 );";

pub(super) fn write_captions(
    transaction: &Transaction<'_>,
    project: &Project,
) -> Result<(), PersistenceError> {
    for (sequence_id, captions) in project.all_captions() {
        for caption in captions {
            transaction.execute(
                "INSERT INTO caption(id, sequence_id, start_value, start_scale, duration_value, duration_scale, text)
                 VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?7)",
                params![
                    caption.id.as_uuid().to_string(),
                    sequence_id.as_uuid().to_string(),
                    caption.start.value(),
                    i64::from(caption.start.timescale()),
                    caption.duration.value(),
                    i64::from(caption.duration.timescale()),
                    caption.text,
                ],
            )?;
        }
    }
    Ok(())
}

/// Reads captions; domain validation in `Project::restore` rejects overlaps
/// and empty text.
pub(super) fn read_captions(
    connection: &Connection,
) -> Result<BTreeMap<SequenceId, Vec<Caption>>, PersistenceError> {
    let mut statement = connection.prepare(
        "SELECT id, sequence_id, start_value, start_scale, duration_value, duration_scale, text
         FROM caption ORDER BY sequence_id, start_value * 1.0 / start_scale, id",
    )?;
    let rows = statement.query_map([], |row| {
        Ok((
            row.get::<_, String>(0)?,
            row.get::<_, String>(1)?,
            row.get::<_, i64>(2)?,
            row.get::<_, i64>(3)?,
            row.get::<_, i64>(4)?,
            row.get::<_, i64>(5)?,
            row.get::<_, String>(6)?,
        ))
    })?;
    let mut captions: BTreeMap<SequenceId, Vec<Caption>> = BTreeMap::new();
    for row in rows {
        let (raw_id, raw_sequence, start, start_scale, duration, duration_scale, text) = row?;
        captions
            .entry(SequenceId::from_uuid(parse_uuid(
                "caption.sequence_id",
                &raw_sequence,
            )?))
            .or_default()
            .push(Caption {
                id: CaptionId::from_uuid(parse_uuid("caption.id", &raw_id)?),
                start: read_time(start, start_scale, "caption.start_scale")?,
                duration: read_time(duration, duration_scale, "caption.duration_scale")?,
                text,
            });
    }
    for list in captions.values_mut() {
        list.sort_by(|a, b| (a.start, a.id).cmp(&(b.start, b.id)));
    }
    Ok(captions)
}
