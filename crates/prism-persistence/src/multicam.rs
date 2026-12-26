//! Multicam (`docs/QUESTIONS.md`, "Multicam (#508)"; schema v61): sources,
//! their angles in order, and the source and angle of each multicam clip.

use crate::{PersistenceError, parse_uuid, read_time};
use prism_core::{ClipId, MediaAssetId, MulticamId};
use prism_project::{ClipAngle, MulticamAngle, MulticamSource, Project};
use rusqlite::{Connection, Transaction, params};
use std::collections::BTreeMap;

pub(super) const TABLES: &str = "CREATE TABLE IF NOT EXISTS multicam_source (
    id TEXT PRIMARY KEY NOT NULL,
    name TEXT NOT NULL,
    sound_angle INTEGER CHECK(sound_angle IS NULL OR sound_angle >= 0)
);
CREATE TABLE IF NOT EXISTS multicam_angle (
    source_id TEXT NOT NULL REFERENCES multicam_source(id) ON DELETE CASCADE,
    position INTEGER NOT NULL CHECK(position >= 0),
    media_id TEXT NOT NULL REFERENCES media(id),
    delay_value INTEGER NOT NULL CHECK(delay_value >= 0),
    delay_scale INTEGER NOT NULL CHECK(delay_scale > 0),
    PRIMARY KEY(source_id, position)
);
CREATE TABLE IF NOT EXISTS clip_angle (
    clip_id TEXT PRIMARY KEY NOT NULL REFERENCES clip(id) ON DELETE CASCADE,
    source_id TEXT NOT NULL REFERENCES multicam_source(id),
    angle INTEGER NOT NULL CHECK(angle >= 0)
);";

/// Clears every multicam row, clips' angles first.
pub(super) const CLEAR: &str = "DELETE FROM clip_angle;
         DELETE FROM multicam_angle;
         DELETE FROM multicam_source;";

fn index(value: usize, field: &'static str) -> Result<i64, PersistenceError> {
    i64::try_from(value).map_err(|_| PersistenceError::InvalidInteger {
        field,
        value: i64::MAX,
    })
}

fn position(value: i64, field: &'static str) -> Result<usize, PersistenceError> {
    usize::try_from(value).map_err(|_| PersistenceError::InvalidInteger { field, value })
}

pub(super) fn write(
    transaction: &Transaction<'_>,
    project: &Project,
) -> Result<(), PersistenceError> {
    for source in project.multicam_sources() {
        let id = source.id.as_uuid().to_string();
        transaction.execute(
            "INSERT INTO multicam_source(id, name, sound_angle) VALUES(?1, ?2, ?3)",
            params![
                id,
                source.name,
                source
                    .sound_angle
                    .map(|angle| index(angle, "multicam_source.sound_angle"))
                    .transpose()?
            ],
        )?;
        for (position, angle) in source.angles.iter().enumerate() {
            transaction.execute(
                "INSERT INTO multicam_angle(source_id, position, media_id, delay_value, delay_scale)
                 VALUES(?1, ?2, ?3, ?4, ?5)",
                params![
                    id,
                    index(position, "multicam_angle.position")?,
                    angle.media_id.as_uuid().to_string(),
                    angle.delay.value(),
                    i64::from(angle.delay.timescale())
                ],
            )?;
        }
    }
    for (clip_id, angle) in project.clip_angles() {
        transaction.execute(
            "INSERT INTO clip_angle(clip_id, source_id, angle) VALUES(?1, ?2, ?3)",
            params![
                clip_id.as_uuid().to_string(),
                angle.source.as_uuid().to_string(),
                index(angle.angle, "clip_angle.angle")?
            ],
        )?;
    }
    Ok(())
}

/// Reads sources; domain validation in `Project::restore` rejects a
/// malformed source or angles out of order.
pub(super) fn read_sources(
    connection: &Connection,
) -> Result<BTreeMap<MulticamId, MulticamSource>, PersistenceError> {
    let mut sources = BTreeMap::new();
    let mut statement = connection.prepare("SELECT id, name, sound_angle FROM multicam_source")?;
    let rows = statement.query_map([], |row| {
        Ok((
            row.get::<_, String>(0)?,
            row.get::<_, String>(1)?,
            row.get::<_, Option<i64>>(2)?,
        ))
    })?;
    for row in rows {
        let (raw_id, name, sound_angle) = row?;
        let id = MulticamId::from_uuid(parse_uuid("multicam_source.id", &raw_id)?);
        sources.insert(
            id,
            MulticamSource {
                id,
                name,
                angles: Vec::new(),
                sound_angle: sound_angle
                    .map(|angle| position(angle, "multicam_source.sound_angle"))
                    .transpose()?,
            },
        );
    }
    let mut statement = connection.prepare(
        "SELECT source_id, position, media_id, delay_value, delay_scale FROM multicam_angle
         ORDER BY source_id, position",
    )?;
    let rows = statement.query_map([], |row| {
        Ok((
            row.get::<_, String>(0)?,
            row.get::<_, i64>(1)?,
            row.get::<_, String>(2)?,
            row.get::<_, i64>(3)?,
            row.get::<_, i64>(4)?,
        ))
    })?;
    for row in rows {
        let (raw_source, raw_position, raw_media, value, scale) = row?;
        let source = MulticamId::from_uuid(parse_uuid("multicam_angle.source_id", &raw_source)?);
        let source = sources
            .get_mut(&source)
            .ok_or_else(|| PersistenceError::Orphan {
                child: "multicam angle",
                parent: "multicam source",
                id: raw_source.clone(),
            })?;
        // Angles are read in order; a missing position would renumber the
        // ones after it.
        if position(raw_position, "multicam_angle.position")? != source.angles.len() {
            return Err(PersistenceError::InvalidInteger {
                field: "multicam_angle.position",
                value: raw_position,
            });
        }
        source.angles.push(MulticamAngle {
            media_id: MediaAssetId::from_uuid(parse_uuid("multicam_angle.media_id", &raw_media)?),
            delay: read_time(value, scale, "multicam_angle.delay_scale")?,
        });
    }
    Ok(sources)
}

/// Reads clips' angles; domain validation rejects one whose clip does not
/// play its angle's file.
pub(super) fn read_clip_angles(
    connection: &Connection,
) -> Result<BTreeMap<ClipId, ClipAngle>, PersistenceError> {
    let mut statement = connection.prepare("SELECT clip_id, source_id, angle FROM clip_angle")?;
    let rows = statement.query_map([], |row| {
        Ok((
            row.get::<_, String>(0)?,
            row.get::<_, String>(1)?,
            row.get::<_, i64>(2)?,
        ))
    })?;
    let mut angles = BTreeMap::new();
    for row in rows {
        let (raw_clip, raw_source, angle) = row?;
        angles.insert(
            ClipId::from_uuid(parse_uuid("clip_angle.clip_id", &raw_clip)?),
            ClipAngle {
                source: MulticamId::from_uuid(parse_uuid("clip_angle.source_id", &raw_source)?),
                angle: position(angle, "clip_angle.angle")?,
            },
        );
    }
    Ok(angles)
}

#[cfg(test)]
mod tests {
    use prism_commands::{Command, CommandEngine};
    use prism_core::{ClipId, MediaAssetId, MulticamId, SequenceId, TrackId};
    use prism_project::{ClipAngle, MulticamAngle, MulticamSource, Project, TrackKind};
    use prism_timeline::RationalTime;
    use rusqlite::Connection;

    #[test]
    fn sources_and_angles_save_reopen_and_migrate() -> Result<(), Box<dyn std::error::Error>> {
        let mut project = Project::new("Multicam");
        let (wide, close, sequence_id) =
            (MediaAssetId::new(), MediaAssetId::new(), SequenceId::new());
        let (track, clip, multicam) = (TrackId::new(), ClipId::new(), MulticamId::new());
        let source = MulticamSource {
            id: multicam,
            name: "Interview".to_owned(),
            angles: vec![
                MulticamAngle {
                    media_id: wide,
                    delay: RationalTime::ZERO,
                },
                MulticamAngle {
                    media_id: close,
                    delay: RationalTime::new(1001, 30_000)?,
                },
            ],
            sound_angle: Some(1),
        };
        CommandEngine::execute_transaction(
            &mut project,
            "Fixture",
            vec![
                Command::ImportMedia {
                    id: wide,
                    source_path: "/footage/wide.mov".into(),
                },
                Command::ImportMedia {
                    id: close,
                    source_path: "/footage/close.mov".into(),
                },
                Command::CreateSequence {
                    id: sequence_id,
                    name: "Main".to_owned(),
                },
                Command::CreateTrack {
                    sequence_id,
                    id: track,
                    kind: TrackKind::Video,
                },
                Command::InsertClip {
                    sequence_id,
                    track_id: track,
                    id: clip,
                    media_id: wide,
                    timeline_start: RationalTime::ZERO,
                    source_start: RationalTime::from_integer(2),
                    source_duration: RationalTime::from_integer(3),
                },
                Command::CreateMulticamSource {
                    source: source.clone(),
                },
                Command::SetClipAngle {
                    sequence_id,
                    track_id: track,
                    clip_id: clip,
                    multicam_id: multicam,
                    angle: 1,
                },
            ],
        )?;
        let mut connection = Connection::open_in_memory()?;
        crate::save_to_connection(&mut connection, &project)?;
        let reopened = crate::load_from_connection(&connection)?;
        assert_eq!(reopened.multicam_source(multicam), Some(&source));
        assert_eq!(
            reopened.clip_angle(clip),
            Some(ClipAngle {
                source: multicam,
                angle: 1
            })
        );
        // Saving again replaces the rows rather than adding to them.
        crate::save_to_connection(&mut connection, &reopened)?;
        assert_eq!(
            crate::load_from_connection(&connection)?
                .multicam_sources()
                .count(),
            1
        );

        Ok(())
    }

    #[test]
    fn a_v60_file_gains_the_tables() -> Result<(), Box<dyn std::error::Error>> {
        let mut plain = Project::new("Plain");
        CommandEngine::execute(
            &mut plain,
            Command::ImportMedia {
                id: MediaAssetId::new(),
                source_path: "/footage/wide.mov".into(),
            },
        )?;
        let mut old = Connection::open_in_memory()?;
        crate::save_to_connection(&mut old, &plain)?;
        old.execute_batch(
            "DROP TABLE clip_angle; DROP TABLE multicam_angle; DROP TABLE multicam_source;
             PRAGMA user_version = 60;",
        )?;
        let migrated = crate::load_from_connection(&old)?;
        assert_eq!(migrated.multicam_sources().count(), 0);
        let user_version: u32 = old.query_row("PRAGMA user_version", [], |row| row.get(0))?;
        assert_eq!(user_version, crate::STORAGE_SCHEMA_VERSION);
        crate::save_to_connection(&mut old, &migrated)?;
        Ok(())
    }
}
