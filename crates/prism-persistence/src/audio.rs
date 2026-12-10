//! Storage for persisted audio mix controls (schema v14; ducking v38).
//!
//! Only non-neutral controls are stored. Range rules are enforced by domain
//! validation in `Project::restore`, so a corrupt row is rejected.

use super::{PersistenceError, Project, Transaction, parse_uuid, read_time};
use prism_core::{ClipId, SequenceId, TrackId};
use prism_project::{ClipFades, Ducking, ProjectAudio, TrackAudio};
use rusqlite::{Connection, params};

/// Tables shared by fresh databases and the v13 to v14 migration.
pub(super) const AUDIO_TABLES: &str = "CREATE TABLE IF NOT EXISTS track_audio (
     track_id TEXT PRIMARY KEY REFERENCES track(id) ON DELETE CASCADE,
     gain REAL NOT NULL,
     pan REAL NOT NULL,
     solo INTEGER NOT NULL CHECK(solo IN (0, 1))
 );
 CREATE TABLE IF NOT EXISTS clip_fade (
     clip_id TEXT PRIMARY KEY REFERENCES clip(id) ON DELETE CASCADE,
     fade_in_value INTEGER NOT NULL CHECK(fade_in_value >= 0),
     fade_in_scale INTEGER NOT NULL CHECK(fade_in_scale > 0),
     fade_out_value INTEGER NOT NULL CHECK(fade_out_value >= 0),
     fade_out_scale INTEGER NOT NULL CHECK(fade_out_scale > 0)
 );
 CREATE TABLE IF NOT EXISTS sequence_audio (
     sequence_id TEXT PRIMARY KEY REFERENCES sequence(id) ON DELETE CASCADE,
     master_gain REAL NOT NULL
 );";

pub(super) fn write_audio(
    transaction: &Transaction<'_>,
    project: &Project,
) -> Result<(), PersistenceError> {
    let audio = project.audio();
    for (track_id, controls) in &audio.tracks {
        transaction.execute(
            "INSERT INTO track_audio(track_id, gain, pan, solo, stereo_width, invert_polarity, limiter_db, voice, duck_depth_db, duck_threshold_db, duck_fade_ms)
             VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
            params![
                track_id.as_uuid().to_string(),
                f64::from(controls.gain),
                f64::from(controls.pan),
                controls.solo,
                f64::from(controls.stereo_width),
                controls.invert_polarity,
                controls.limiter_db.map(f64::from),
                controls.voice,
                controls.ducking.map(|ducking| f64::from(ducking.depth_db)),
                controls.ducking.map(|ducking| f64::from(ducking.threshold_db)),
                controls.ducking.map(|ducking| f64::from(ducking.fade_ms))
            ],
        )?;
    }
    for (clip_id, fades) in &audio.clip_fades {
        transaction.execute(
            "INSERT INTO clip_fade(clip_id, fade_in_value, fade_in_scale, fade_out_value, fade_out_scale)
             VALUES(?1, ?2, ?3, ?4, ?5)",
            params![
                clip_id.as_uuid().to_string(),
                fades.fade_in.value(),
                i64::from(fades.fade_in.timescale()),
                fades.fade_out.value(),
                i64::from(fades.fade_out.timescale())
            ],
        )?;
    }
    for (sequence_id, gain) in &audio.master_gains {
        transaction.execute(
            "INSERT INTO sequence_audio(sequence_id, master_gain) VALUES(?1, ?2)",
            params![sequence_id.as_uuid().to_string(), f64::from(*gain)],
        )?;
    }
    Ok(())
}

#[allow(clippy::cast_possible_truncation)]
pub(super) fn read_audio(connection: &Connection) -> Result<ProjectAudio, PersistenceError> {
    let mut audio = ProjectAudio::default();
    let mut statement = connection.prepare(
        "SELECT track_id, gain, pan, solo, stereo_width, invert_polarity, limiter_db, voice,
         duck_depth_db, duck_threshold_db, duck_fade_ms FROM track_audio",
    )?;
    let rows = statement.query_map([], |row| {
        Ok((
            row.get::<_, String>(0)?,
            row.get::<_, f64>(1)?,
            row.get::<_, f64>(2)?,
            row.get::<_, bool>(3)?,
            row.get::<_, f64>(4)?,
            row.get::<_, bool>(5)?,
            row.get::<_, Option<f64>>(6)?,
            row.get::<_, bool>(7)?,
            [
                row.get::<_, Option<f64>>(8)?,
                row.get::<_, Option<f64>>(9)?,
                row.get::<_, Option<f64>>(10)?,
            ],
        ))
    })?;
    for row in rows {
        let (raw_id, gain, pan, solo, width, invert_polarity, limiter_db, voice, duck) = row?;
        let ducking = match duck {
            [Some(depth), Some(threshold), Some(fade)] => Some(Ducking {
                depth_db: depth as f32,
                threshold_db: threshold as f32,
                fade_ms: fade as f32,
            }),
            [None, None, None] => None,
            _ => {
                return Err(PersistenceError::InvalidEnum {
                    field: "track_audio.duck_depth_db",
                    value: "incomplete ducking settings".to_owned(),
                });
            }
        };
        audio.tracks.insert(
            TrackId::from_uuid(parse_uuid("track_audio.track_id", &raw_id)?),
            TrackAudio {
                gain: gain as f32,
                pan: pan as f32,
                solo,
                stereo_width: width as f32,
                invert_polarity,
                limiter_db: limiter_db.map(|db| db as f32),
                voice,
                ducking,
            },
        );
    }
    let mut statement = connection.prepare(
        "SELECT clip_id, fade_in_value, fade_in_scale, fade_out_value, fade_out_scale FROM clip_fade",
    )?;
    let rows = statement.query_map([], |row| {
        Ok((
            row.get::<_, String>(0)?,
            row.get::<_, i64>(1)?,
            row.get::<_, i64>(2)?,
            row.get::<_, i64>(3)?,
            row.get::<_, i64>(4)?,
        ))
    })?;
    for row in rows {
        let (raw_id, in_value, in_scale, out_value, out_scale) = row?;
        audio.clip_fades.insert(
            ClipId::from_uuid(parse_uuid("clip_fade.clip_id", &raw_id)?),
            ClipFades {
                fade_in: read_time(in_value, in_scale, "clip_fade.fade_in_scale")?,
                fade_out: read_time(out_value, out_scale, "clip_fade.fade_out_scale")?,
            },
        );
    }
    let mut statement =
        connection.prepare("SELECT sequence_id, master_gain FROM sequence_audio")?;
    let rows = statement.query_map([], |row| {
        Ok((row.get::<_, String>(0)?, row.get::<_, f64>(1)?))
    })?;
    for row in rows {
        let (raw_id, gain) = row?;
        audio.master_gains.insert(
            SequenceId::from_uuid(parse_uuid("sequence_audio.sequence_id", &raw_id)?),
            gain as f32,
        );
    }
    Ok(audio)
}
