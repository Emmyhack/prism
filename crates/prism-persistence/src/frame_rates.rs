//! Storage for Interpret Footage frame rates (#668, schema v72): one row
//! per source read at a rate set by hand, with the rate its file states.

use super::{PersistenceError, Project, Transaction, parse_uuid};
use prism_core::MediaAssetId;
use prism_project::MediaFrameRate;
use prism_timeline::RationalTime;
use rusqlite::{Connection, params};
use std::collections::BTreeMap;

/// Table definition shared by fresh databases and the migration.
pub(super) const TABLE: &str = "CREATE TABLE IF NOT EXISTS media_frame_rate (
     media_id TEXT PRIMARY KEY NOT NULL REFERENCES media(id) ON DELETE CASCADE,
     assumed_value INTEGER NOT NULL CHECK(assumed_value > 0),
     assumed_timescale INTEGER NOT NULL CHECK(assumed_timescale > 0),
     native_value INTEGER NOT NULL CHECK(native_value > 0),
     native_timescale INTEGER NOT NULL CHECK(native_timescale > 0)
 );";

pub(super) fn write(
    transaction: &Transaction<'_>,
    project: &Project,
) -> Result<(), PersistenceError> {
    for (media_id, rate) in project.media_frame_rates() {
        transaction.execute(
            "INSERT INTO media_frame_rate(media_id, assumed_value, assumed_timescale, native_value, native_timescale)
             VALUES(?1, ?2, ?3, ?4, ?5)",
            params![
                media_id.as_uuid().to_string(),
                rate.assumed().value(),
                rate.assumed().timescale(),
                rate.native().value(),
                rate.native().timescale(),
            ],
        )?;
    }
    Ok(())
}

pub(super) fn read(
    connection: &Connection,
) -> Result<BTreeMap<MediaAssetId, MediaFrameRate>, PersistenceError> {
    let mut statement = connection.prepare(
        "SELECT media_id, assumed_value, assumed_timescale, native_value, native_timescale
         FROM media_frame_rate",
    )?;
    let rows = statement.query_map([], |row| {
        Ok((
            row.get::<_, String>(0)?,
            row.get::<_, i64>(1)?,
            row.get::<_, u32>(2)?,
            row.get::<_, i64>(3)?,
            row.get::<_, u32>(4)?,
        ))
    })?;
    let mut rates = BTreeMap::new();
    for row in rows {
        let (media_id, assumed, assumed_scale, native, native_scale) = row?;
        let invalid = || PersistenceError::InvalidEnum {
            field: "media_frame_rate",
            value: format!("{assumed}/{assumed_scale} from {native}/{native_scale}"),
        };
        let rate = MediaFrameRate::new(
            RationalTime::new(assumed, assumed_scale).map_err(|_| invalid())?,
            RationalTime::new(native, native_scale).map_err(|_| invalid())?,
        )
        .ok_or_else(invalid)?;
        rates.insert(
            MediaAssetId::from_uuid(parse_uuid("media_frame_rate.media_id", &media_id)?),
            rate,
        );
    }
    Ok(rates)
}

#[cfg(test)]
mod tests {
    use super::*;
    use prism_commands::{Command, CommandEngine};

    #[test]
    fn frame_rates_round_trip_and_migrate_from_v71() -> Result<(), Box<dyn std::error::Error>> {
        let mut project = Project::new("Interpret");
        let (fast, other) = (MediaAssetId::new(), MediaAssetId::new());
        let rate = MediaFrameRate::new(
            RationalTime::new(24_000, 1001)?,
            RationalTime::from_integer(60),
        )
        .ok_or("rate")?;
        CommandEngine::execute_transaction(
            &mut project,
            "Setup",
            vec![
                Command::ImportMedia {
                    id: fast,
                    source_path: "/media/fast.mov".to_owned(),
                },
                Command::ImportMedia {
                    id: other,
                    source_path: "/media/film.mov".to_owned(),
                },
                Command::SetMediaFrameRate {
                    media_id: fast,
                    frame_rate: Some(rate),
                },
            ],
        )?;
        assert_eq!(project.media_frame_rate(fast), Some(rate));
        let folder = std::env::temp_dir().join(format!("prism-frame-rates-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder)?;
        let path = folder.join("interpret.prism");
        crate::save_atomic(&project, &path)?;
        let restored = crate::load(&path)?;
        assert_eq!(restored.media_frame_rates(), project.media_frame_rates());

        // A v71 file has no table; it opens with every source at its own rate.
        let connection = Connection::open(&path)?;
        connection.execute_batch("DROP TABLE media_frame_rate; PRAGMA user_version = 71;")?;
        drop(connection);
        let migrated = crate::load(&path)?;
        assert!(migrated.media_frame_rates().is_empty());
        crate::save_atomic(&migrated, &path)?;
        std::fs::remove_dir_all(&folder)?;
        Ok(())
    }

    /// A clip keeps its first file frame and its length on the timeline
    /// when its source is read at another rate, and back again.
    #[test]
    fn clips_keep_their_first_frame_when_reinterpreted() -> Result<(), Box<dyn std::error::Error>> {
        use prism_core::{ClipId, SequenceId, TrackId};
        use prism_project::TrackKind;
        let mut project = Project::new("Rebase");
        let (media_id, sequence_id, track_id, clip_id) = (
            MediaAssetId::new(),
            SequenceId::new(),
            TrackId::new(),
            ClipId::new(),
        );
        CommandEngine::execute_transaction(
            &mut project,
            "Setup",
            vec![
                Command::ImportMedia {
                    id: media_id,
                    source_path: "/media/fast.mov".to_owned(),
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
                    source_start: RationalTime::from_integer(2),
                    source_duration: RationalTime::from_integer(3),
                },
            ],
        )?;
        project.set_clip_hold(clip_id, Some(RationalTime::from_integer(3)));
        let clip = |project: &Project| project.sequences[&sequence_id].tracks[0].clips[0].clone();
        let slow = MediaFrameRate::new(
            RationalTime::from_integer(24),
            RationalTime::from_integer(60),
        )
        .ok_or("rate")?;
        CommandEngine::execute_transaction(
            &mut project,
            "Interpret",
            vec![Command::SetMediaFrameRate {
                media_id,
                frame_rate: Some(slow),
            }],
        )?;
        // File time 2 s is source time 5 s at 24 read from 60.
        assert_eq!(clip(&project).source_start, RationalTime::from_integer(5));
        assert_eq!(project.clip_hold(clip_id), Some(RationalTime::new(15, 2)?));
        assert_eq!(
            clip(&project).source_duration,
            RationalTime::from_integer(3)
        );
        assert_eq!(
            slow.file_time(clip(&project).source_start)?,
            RationalTime::from_integer(2)
        );
        CommandEngine::execute_transaction(
            &mut project,
            "Own rate",
            vec![Command::SetMediaFrameRate {
                media_id,
                frame_rate: None,
            }],
        )?;
        assert_eq!(clip(&project).source_start, RationalTime::from_integer(2));
        assert_eq!(
            project.clip_hold(clip_id),
            Some(RationalTime::from_integer(3))
        );
        Ok(())
    }
}
