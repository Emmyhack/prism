//! Storage for captions (schema v19), one row per caption, and their
//! recognised word timing (v49), one row per word. A caption's own style
//! is stored in `caption_own_style` (v55).

use super::{PersistenceError, Project, Transaction, parse_uuid, read_time};
use prism_core::{CaptionId, SequenceId};
use prism_project::{Caption, CaptionWord};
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

/// Who says a caption (schema v76), for sequence captions and source
/// transcripts alike, keyed by caption ID (#720).
pub(super) const SPEAKER_TABLE: &str = "CREATE TABLE IF NOT EXISTS caption_speaker (
     caption_id TEXT PRIMARY KEY,
     name TEXT NOT NULL
 );";

/// Writes `caption`'s speaker, if it has one.
pub(super) fn write_speaker(
    transaction: &Transaction<'_>,
    caption: &Caption,
) -> Result<(), PersistenceError> {
    if let Some(name) = &caption.speaker {
        transaction.execute(
            "INSERT INTO caption_speaker(caption_id, name) VALUES(?1, ?2)",
            params![caption.id.as_uuid().to_string(), name],
        )?;
    }
    Ok(())
}

/// Every stored speaker by caption.
pub(super) fn read_speakers(
    connection: &Connection,
) -> Result<BTreeMap<CaptionId, String>, PersistenceError> {
    let mut statement = connection.prepare("SELECT caption_id, name FROM caption_speaker")?;
    let rows = statement.query_map([], |row| {
        Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
    })?;
    let mut speakers = BTreeMap::new();
    for row in rows {
        let (raw_id, name) = row?;
        speakers.insert(
            CaptionId::from_uuid(parse_uuid("caption_speaker.caption_id", &raw_id)?),
            name,
        );
    }
    Ok(speakers)
}

/// Word timing (schema v49), offsets from the caption's start.
pub(super) const CAPTION_WORD_TABLE: &str = "CREATE TABLE IF NOT EXISTS caption_word (
     caption_id TEXT NOT NULL REFERENCES caption(id) ON DELETE CASCADE,
     ordinal INTEGER NOT NULL CHECK(ordinal >= 0),
     offset_value INTEGER NOT NULL CHECK(offset_value >= 0),
     offset_scale INTEGER NOT NULL CHECK(offset_scale > 0),
     duration_value INTEGER NOT NULL CHECK(duration_value > 0),
     duration_scale INTEGER NOT NULL CHECK(duration_scale > 0),
     text TEXT NOT NULL,
     PRIMARY KEY(caption_id, ordinal)
 );";

pub(super) fn write_captions(
    transaction: &Transaction<'_>,
    project: &Project,
) -> Result<(), PersistenceError> {
    for (sequence_id, captions) in project.all_captions() {
        for caption in captions {
            write_caption(transaction, *sequence_id, caption)?;
        }
    }
    Ok(())
}

/// Writes one caption and its word timing.
pub(super) fn write_caption(
    transaction: &Transaction<'_>,
    sequence_id: SequenceId,
    caption: &Caption,
) -> Result<(), PersistenceError> {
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
    super::caption_styles::write_caption_style(transaction, caption.id, caption.style.as_ref())?;
    write_speaker(transaction, caption)?;
    for (ordinal, word) in caption.words.iter().enumerate() {
        transaction.execute(
            "INSERT INTO caption_word(caption_id, ordinal, offset_value, offset_scale, duration_value, duration_scale, text)
             VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![
                caption.id.as_uuid().to_string(),
                i64::try_from(ordinal).unwrap_or(i64::MAX),
                word.offset.value(),
                i64::from(word.offset.timescale()),
                word.duration.value(),
                i64::from(word.duration.timescale()),
                word.text,
            ],
        )?;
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
                words: Vec::new(),
                style: None,
                speaker: None,
            });
    }
    let mut words = read_words(connection)?;
    let mut styles = super::caption_styles::read_caption_styles(connection)?;
    let mut speakers = read_speakers(connection)?;
    for list in captions.values_mut() {
        list.sort_by(|a, b| (a.start, a.id).cmp(&(b.start, b.id)));
        for caption in list {
            caption.words = words.remove(&caption.id).unwrap_or_default();
            caption.style = styles.remove(&caption.id);
            caption.speaker = speakers.remove(&caption.id);
        }
    }
    Ok(captions)
}

/// Reads word timing by caption, in order.
fn read_words(
    connection: &Connection,
) -> Result<BTreeMap<CaptionId, Vec<CaptionWord>>, PersistenceError> {
    let mut statement = connection.prepare(
        "SELECT caption_id, offset_value, offset_scale, duration_value, duration_scale, text
         FROM caption_word ORDER BY caption_id, ordinal",
    )?;
    let rows = statement.query_map([], |row| {
        Ok((
            row.get::<_, String>(0)?,
            row.get::<_, i64>(1)?,
            row.get::<_, i64>(2)?,
            row.get::<_, i64>(3)?,
            row.get::<_, i64>(4)?,
            row.get::<_, String>(5)?,
        ))
    })?;
    let mut words: BTreeMap<CaptionId, Vec<CaptionWord>> = BTreeMap::new();
    for row in rows {
        let (raw_id, offset, offset_scale, duration, duration_scale, text) = row?;
        words
            .entry(CaptionId::from_uuid(parse_uuid(
                "caption_word.caption_id",
                &raw_id,
            )?))
            .or_default()
            .push(CaptionWord {
                offset: read_time(offset, offset_scale, "caption_word.offset_scale")?,
                duration: read_time(duration, duration_scale, "caption_word.duration_scale")?,
                text,
            });
    }
    Ok(words)
}
