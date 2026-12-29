//! Storage for source transcripts (#718, schema v75): one row per caption
//! of a media file's transcript, timed in the file's own time, and one row
//! per recognised word.

use super::{PersistenceError, Project, Transaction, parse_uuid, read_time};
use prism_core::{CaptionId, MediaAssetId};
use prism_project::{Caption, CaptionWord};
use rusqlite::{Connection, params};
use std::collections::BTreeMap;

/// Table definitions shared by fresh databases and the migration.
pub(super) const TABLES: &str = "CREATE TABLE IF NOT EXISTS media_transcript (
     id TEXT PRIMARY KEY,
     media_id TEXT NOT NULL REFERENCES media(id) ON DELETE CASCADE,
     start_value INTEGER NOT NULL CHECK(start_value >= 0),
     start_scale INTEGER NOT NULL CHECK(start_scale > 0),
     duration_value INTEGER NOT NULL CHECK(duration_value > 0),
     duration_scale INTEGER NOT NULL CHECK(duration_scale > 0),
     text TEXT NOT NULL
 );
 CREATE TABLE IF NOT EXISTS media_transcript_word (
     caption_id TEXT NOT NULL REFERENCES media_transcript(id) ON DELETE CASCADE,
     ordinal INTEGER NOT NULL CHECK(ordinal >= 0),
     offset_value INTEGER NOT NULL CHECK(offset_value >= 0),
     offset_scale INTEGER NOT NULL CHECK(offset_scale > 0),
     duration_value INTEGER NOT NULL CHECK(duration_value > 0),
     duration_scale INTEGER NOT NULL CHECK(duration_scale > 0),
     text TEXT NOT NULL,
     PRIMARY KEY(caption_id, ordinal)
 );";

pub(super) fn write(
    transaction: &Transaction<'_>,
    project: &Project,
) -> Result<(), PersistenceError> {
    for (media_id, captions) in project.media_transcripts() {
        for caption in captions {
            super::captions::write_speaker(transaction, caption)?;
            transaction.execute(
                "INSERT INTO media_transcript(id, media_id, start_value, start_scale, \
                 duration_value, duration_scale, text) VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?7)",
                params![
                    caption.id.as_uuid().to_string(),
                    media_id.as_uuid().to_string(),
                    caption.start.value(),
                    i64::from(caption.start.timescale()),
                    caption.duration.value(),
                    i64::from(caption.duration.timescale()),
                    caption.text,
                ],
            )?;
            for (ordinal, word) in caption.words.iter().enumerate() {
                transaction.execute(
                    "INSERT INTO media_transcript_word(caption_id, ordinal, offset_value, \
                     offset_scale, duration_value, duration_scale, text) \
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
        }
    }
    Ok(())
}

/// Reads every source transcript; `Project::restore` checks them.
pub(super) fn read(
    connection: &Connection,
) -> Result<BTreeMap<MediaAssetId, Vec<Caption>>, PersistenceError> {
    let mut statement = connection.prepare(
        "SELECT id, media_id, start_value, start_scale, duration_value, duration_scale, text \
         FROM media_transcript ORDER BY media_id, start_value * 1.0 / start_scale, id",
    )?;
    let rows = statement.query_map([], |row| {
        Ok((
            row.get::<_, String>(0)?,
            row.get::<_, String>(1)?,
            [row.get::<_, i64>(2)?, row.get::<_, i64>(3)?],
            [row.get::<_, i64>(4)?, row.get::<_, i64>(5)?],
            row.get::<_, String>(6)?,
        ))
    })?;
    let mut words = read_words(connection)?;
    let mut speakers = super::captions::read_speakers(connection)?;
    let mut transcripts: BTreeMap<MediaAssetId, Vec<Caption>> = BTreeMap::new();
    for row in rows {
        let (raw_id, raw_media, [start, start_scale], [duration, duration_scale], text) = row?;
        let id = CaptionId::from_uuid(parse_uuid("media_transcript.id", &raw_id)?);
        transcripts
            .entry(MediaAssetId::from_uuid(parse_uuid(
                "media_transcript.media_id",
                &raw_media,
            )?))
            .or_default()
            .push(Caption {
                id,
                start: read_time(start, start_scale, "media_transcript.start_scale")?,
                duration: read_time(duration, duration_scale, "media_transcript.duration_scale")?,
                text,
                words: words.remove(&id).unwrap_or_default(),
                style: None,
                speaker: speakers.remove(&id),
            });
    }
    for captions in transcripts.values_mut() {
        captions.sort_by(|a, b| (a.start, a.id).cmp(&(b.start, b.id)));
    }
    Ok(transcripts)
}

fn read_words(
    connection: &Connection,
) -> Result<BTreeMap<CaptionId, Vec<CaptionWord>>, PersistenceError> {
    let mut statement = connection.prepare(
        "SELECT caption_id, offset_value, offset_scale, duration_value, duration_scale, text \
         FROM media_transcript_word ORDER BY caption_id, ordinal",
    )?;
    let rows = statement.query_map([], |row| {
        Ok((
            row.get::<_, String>(0)?,
            [row.get::<_, i64>(1)?, row.get::<_, i64>(2)?],
            [row.get::<_, i64>(3)?, row.get::<_, i64>(4)?],
            row.get::<_, String>(5)?,
        ))
    })?;
    let mut words: BTreeMap<CaptionId, Vec<CaptionWord>> = BTreeMap::new();
    for row in rows {
        let (raw_id, [offset, offset_scale], [duration, duration_scale], text) = row?;
        words
            .entry(CaptionId::from_uuid(parse_uuid(
                "media_transcript_word.caption_id",
                &raw_id,
            )?))
            .or_default()
            .push(CaptionWord {
                offset: read_time(offset, offset_scale, "media_transcript_word.offset_scale")?,
                duration: read_time(
                    duration,
                    duration_scale,
                    "media_transcript_word.duration_scale",
                )?,
                text,
            });
    }
    Ok(words)
}

#[cfg(test)]
mod tests {
    use prism_commands::{Command, CommandEngine};
    use prism_core::{CaptionId, MediaAssetId};
    use prism_project::{Caption, CaptionWord, Project};
    use prism_timeline::RationalTime;
    use rusqlite::Connection;

    #[test]
    fn source_transcripts_round_trip_and_migrate_from_v74() -> Result<(), Box<dyn std::error::Error>>
    {
        let mut project = Project::new("Transcripts");
        let media = MediaAssetId::new();
        let captions = vec![
            Caption {
                id: CaptionId::new(),
                start: RationalTime::from_integer(1),
                duration: RationalTime::from_integer(2),
                text: "Hello there".to_owned(),
                words: vec![
                    CaptionWord {
                        offset: RationalTime::ZERO,
                        duration: RationalTime::new(1, 2)?,
                        text: "Hello".to_owned(),
                    },
                    CaptionWord {
                        offset: RationalTime::from_integer(1),
                        duration: RationalTime::new(1, 2)?,
                        text: "there".to_owned(),
                    },
                ],
                style: None,
                speaker: Some("Ada".to_owned()),
            },
            Caption {
                id: CaptionId::new(),
                start: RationalTime::from_integer(4),
                duration: RationalTime::from_integer(1),
                text: "Bye".to_owned(),
                words: Vec::new(),
                style: None,
                speaker: None,
            },
        ];
        CommandEngine::execute_transaction(
            &mut project,
            "Setup",
            vec![
                Command::ImportMedia {
                    id: media,
                    source_path: "/media/talk.wav".to_owned(),
                },
                Command::SetMediaTranscript {
                    media_id: media,
                    captions: captions.clone(),
                },
            ],
        )?;
        // Out of order is refused.
        let mut swapped = captions.clone();
        swapped.reverse();
        assert!(
            CommandEngine::execute_transaction(
                &mut project,
                "Bad",
                vec![Command::SetMediaTranscript {
                    media_id: media,
                    captions: swapped,
                }],
            )
            .is_err()
        );
        let folder =
            std::env::temp_dir().join(format!("prism-media-transcripts-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder)?;
        let path = folder.join("talk.prism");
        crate::save_atomic(&project, &path)?;
        let restored = crate::load(&path)?;
        assert_eq!(restored.media_transcript(media), captions.as_slice());
        // Saving again into the same file replaces, not duplicates.
        let mut connection = Connection::open(&path)?;
        crate::save_to_connection(&mut connection, &restored)?;
        assert_eq!(
            crate::load_from_connection(&connection)?.media_transcript(media),
            captions.as_slice()
        );

        // A v75 file has no speakers; the captions open without them.
        connection.execute_batch("DROP TABLE caption_speaker; PRAGMA user_version = 75;")?;
        let unnamed = crate::load_from_connection(&connection)?;
        assert!(
            unnamed
                .media_transcript(media)
                .iter()
                .all(|caption| caption.speaker.is_none())
        );
        assert_eq!(unnamed.media_transcript(media).len(), 2);

        // A v74 file has no tables; media open with no transcript.
        connection.execute_batch(
            "DROP TABLE media_transcript_word; DROP TABLE media_transcript; \
             PRAGMA user_version = 74;",
        )?;
        drop(connection);
        let migrated = crate::load(&path)?;
        assert!(migrated.media_transcript(media).is_empty());
        crate::save_atomic(&migrated, &path)?;
        std::fs::remove_dir_all(&folder)?;
        Ok(())
    }
}
