//! Keyframes on video effect settings (`docs/QUESTIONS.md`, "Keyframed
//! effect settings"). They live beside the other clip keyframes in the
//! domain model, but in their own table, because `clip_keyframe` limits its
//! property names with a CHECK constraint.

use super::{
    ClipId, Connection, PersistenceError, Project, PropertyKeyframe, Transaction,
    interpolation_name, params, parse_interpolation, parse_uuid, read_time,
};
use prism_project::AnimatedProperty;
use std::collections::BTreeMap;

/// Table definition shared by fresh databases and the migration.
pub(super) const EFFECT_KEYFRAME_TABLE: &str = "CREATE TABLE IF NOT EXISTS clip_effect_keyframe (
     clip_id TEXT NOT NULL REFERENCES clip(id) ON DELETE CASCADE,
     effect INTEGER NOT NULL CHECK(effect >= 0 AND effect < 256),
     setting INTEGER NOT NULL CHECK(setting >= 0 AND setting < 256),
     time_value INTEGER NOT NULL CHECK(time_value >= 0),
     time_scale INTEGER NOT NULL CHECK(time_scale > 0),
     value REAL NOT NULL,
     interpolation TEXT NOT NULL CHECK(interpolation IN ('hold', 'linear', 'ease_in', 'ease_out', 'ease_in_out')),
     PRIMARY KEY(clip_id, effect, setting, time_value, time_scale)
 );";

pub(super) fn write(
    transaction: &Transaction<'_>,
    project: &Project,
) -> Result<(), PersistenceError> {
    for (clip_id, keyframes) in project.keyed_clips() {
        for keyframe in keyframes {
            let AnimatedProperty::Effect { effect, setting } = keyframe.property else {
                continue;
            };
            transaction.execute(
                "INSERT INTO clip_effect_keyframe(clip_id, effect, setting, time_value, time_scale, value, interpolation)
                 VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?7)",
                params![
                    clip_id.as_uuid().to_string(),
                    effect,
                    setting,
                    keyframe.time.value(),
                    i64::from(keyframe.time.timescale()),
                    f64::from(keyframe.value),
                    interpolation_name(keyframe.interpolation),
                ],
            )?;
        }
    }
    Ok(())
}

/// Adds the stored effect keyframes to `keyframes`, keeping each clip's
/// list sorted by property and time.
pub(super) fn read_into(
    connection: &Connection,
    keyframes: &mut BTreeMap<ClipId, Vec<PropertyKeyframe>>,
) -> Result<(), PersistenceError> {
    let mut statement = connection.prepare(
        "SELECT clip_id, effect, setting, time_value, time_scale, value, interpolation
         FROM clip_effect_keyframe",
    )?;
    let rows = statement.query_map([], |row| {
        Ok((
            row.get::<_, String>(0)?,
            row.get::<_, u8>(1)?,
            row.get::<_, u8>(2)?,
            row.get::<_, i64>(3)?,
            row.get::<_, i64>(4)?,
            row.get::<_, f32>(5)?,
            row.get::<_, String>(6)?,
        ))
    })?;
    let mut touched = Vec::new();
    for row in rows {
        let (raw_clip_id, effect, setting, time_value, time_scale, value, interpolation) = row?;
        let clip_id = ClipId::from_uuid(parse_uuid("clip_effect_keyframe.clip_id", &raw_clip_id)?);
        keyframes
            .entry(clip_id)
            .or_default()
            .push(PropertyKeyframe {
                property: AnimatedProperty::Effect { effect, setting },
                time: read_time(time_value, time_scale, "clip_effect_keyframe.time_scale")?,
                value,
                interpolation: parse_interpolation(&interpolation)?,
            });
        touched.push(clip_id);
    }
    for clip_id in touched {
        if let Some(list) = keyframes.get_mut(&clip_id) {
            list.sort_by_key(|keyframe| (keyframe.property, keyframe.time));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use crate::{load_from_connection, save_to_connection};
    use prism_commands::{Command, CommandEngine};
    use prism_core::{ClipId, MediaAssetId, SequenceId, TrackId};
    use prism_project::{
        AnimatedProperty, KeyframeInterpolation, Project, TrackKind, VideoEffect, VideoEffectKind,
    };
    use prism_timeline::RationalTime;
    use rusqlite::Connection;

    #[test]
    fn effect_keyframes_round_trip_beside_motion_ones_and_v26_projects_open_without_any()
    -> Result<(), Box<dyn std::error::Error>> {
        let mut project = Project::new("Keyed");
        let (media_id, sequence_id, track_id, clip_id) = (
            MediaAssetId::new(),
            SequenceId::new(),
            TrackId::new(),
            ClipId::new(),
        );
        let key = |property, seconds, value| Command::SetClipKeyframe {
            sequence_id,
            track_id,
            clip_id,
            property,
            time: RationalTime::from_integer(seconds),
            value,
            interpolation: KeyframeInterpolation::EaseInOut,
        };
        let blur = AnimatedProperty::Effect {
            effect: 0,
            setting: 0,
        };
        CommandEngine::execute_transaction(
            &mut project,
            "Setup",
            vec![
                Command::ImportMedia {
                    id: media_id,
                    source_path: "/media/a.mov".to_owned(),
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
                    source_start: RationalTime::ZERO,
                    source_duration: RationalTime::from_integer(4),
                },
                Command::SetClipEffects {
                    sequence_id,
                    track_id,
                    clip_id,
                    effects: vec![VideoEffect::new(VideoEffectKind::GaussianBlur {
                        radius: 10.0,
                    })],
                },
                key(blur, 0, 0.0),
                key(blur, 3, 40.0),
                key(AnimatedProperty::Opacity, 1, 0.5),
            ],
        )?;
        let mut connection = Connection::open_in_memory()?;
        save_to_connection(&mut connection, &project)?;
        let rows: u32 =
            connection.query_row("SELECT COUNT(*) FROM clip_effect_keyframe", [], |row| {
                row.get(0)
            })?;
        assert_eq!(rows, 2, "only the effect keyframes are in the new table");
        assert_eq!(
            load_from_connection(&connection)?.clip_keyframes(clip_id),
            project.clip_keyframes(clip_id)
        );
        // Recreate the v26 layout: no effect keyframe table.
        project.set_clip_keyframes(
            clip_id,
            project
                .clip_keyframes(clip_id)
                .iter()
                .copied()
                .filter(|keyframe| keyframe.property == AnimatedProperty::Opacity)
                .collect(),
        );
        save_to_connection(&mut connection, &project)?;
        connection.execute_batch("DROP TABLE clip_effect_keyframe; PRAGMA user_version = 26;")?;
        let migrated = load_from_connection(&connection)?;
        assert_eq!(migrated.clip_keyframes(clip_id).len(), 1);
        Ok(())
    }
}
