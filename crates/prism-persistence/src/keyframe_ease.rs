//! Storage for custom keyframe eases (schema v39): one row per keyframe
//! whose interpolation is a bezier. The keyframe's own row says
//! `ease_in_out`, the closest built-in ease, so a copy of Prism from before
//! this table still opens the project with smooth motion.

use super::{
    PersistenceError, Project, Transaction, parse_property, parse_uuid, property_name, read_time,
};
use prism_core::ClipId;
use prism_project::{AnimatedProperty, BezierEase, KeyframeInterpolation, PropertyKeyframe};
use rusqlite::{Connection, params};
use std::collections::BTreeMap;

/// Table definition shared by fresh databases and the migration.
pub(super) const TABLE: &str = "CREATE TABLE IF NOT EXISTS clip_keyframe_ease (
     clip_id TEXT NOT NULL REFERENCES clip(id) ON DELETE CASCADE,
     property TEXT NOT NULL,
     time_value INTEGER NOT NULL CHECK(time_value >= 0),
     time_scale INTEGER NOT NULL CHECK(time_scale > 0),
     out_x INTEGER NOT NULL CHECK(out_x >= 0 AND out_x <= 1000),
     out_y INTEGER NOT NULL CHECK(out_y >= 0 AND out_y <= 1000),
     in_x INTEGER NOT NULL CHECK(in_x >= 0 AND in_x <= 1000),
     in_y INTEGER NOT NULL CHECK(in_y >= 0 AND in_y <= 1000),
     PRIMARY KEY(clip_id, property, time_value, time_scale)
 );";

/// A property as stored here: the keyframe table's name, or
/// `effect.<effect>.<setting>` for an effect setting.
fn stored_property(property: AnimatedProperty) -> String {
    match property {
        AnimatedProperty::Effect { effect, setting } => format!("effect.{effect}.{setting}"),
        other => property_name(other).to_owned(),
    }
}

fn read_property(value: &str) -> Result<AnimatedProperty, PersistenceError> {
    let invalid = || PersistenceError::InvalidEnum {
        field: "clip_keyframe_ease.property",
        value: value.to_owned(),
    };
    match value.strip_prefix("effect.") {
        Some(rest) => {
            let (effect, setting) = rest.split_once('.').ok_or_else(invalid)?;
            Ok(AnimatedProperty::Effect {
                effect: effect.parse().map_err(|_| invalid())?,
                setting: setting.parse().map_err(|_| invalid())?,
            })
        }
        None => parse_property(value),
    }
}

pub(super) fn write(
    transaction: &Transaction<'_>,
    project: &Project,
) -> Result<(), PersistenceError> {
    for (clip_id, keyframes) in project.keyed_clips() {
        for keyframe in keyframes {
            let KeyframeInterpolation::Bezier(ease) = keyframe.interpolation else {
                continue;
            };
            let [out_x, out_y, in_x, in_y] = ease.thousandths();
            transaction.execute(
                "INSERT INTO clip_keyframe_ease(clip_id, property, time_value, time_scale, \
                 out_x, out_y, in_x, in_y) VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
                params![
                    clip_id.as_uuid().to_string(),
                    stored_property(keyframe.property),
                    keyframe.time.value(),
                    i64::from(keyframe.time.timescale()),
                    out_x,
                    out_y,
                    in_x,
                    in_y,
                ],
            )?;
        }
    }
    Ok(())
}

/// Gives the read keyframes their stored eases; a row without a keyframe is
/// left out, as a cascade would have removed it.
pub(super) fn apply(
    connection: &Connection,
    keyframes: &mut BTreeMap<ClipId, Vec<PropertyKeyframe>>,
) -> Result<(), PersistenceError> {
    let mut statement = connection.prepare(
        "SELECT clip_id, property, time_value, time_scale, out_x, out_y, in_x, in_y \
         FROM clip_keyframe_ease",
    )?;
    let rows = statement.query_map([], |row| {
        Ok((
            row.get::<_, String>(0)?,
            row.get::<_, String>(1)?,
            row.get::<_, i64>(2)?,
            row.get::<_, i64>(3)?,
            [
                row.get::<_, u16>(4)?,
                row.get::<_, u16>(5)?,
                row.get::<_, u16>(6)?,
                row.get::<_, u16>(7)?,
            ],
        ))
    })?;
    for row in rows {
        let (raw_clip_id, property, time_value, time_scale, handles) = row?;
        let clip_id = ClipId::from_uuid(parse_uuid("clip_keyframe_ease.clip_id", &raw_clip_id)?);
        let property = read_property(&property)?;
        let time = read_time(time_value, time_scale, "clip_keyframe_ease.time_scale")?;
        let [out_x, out_y, in_x, in_y] = handles;
        let ease = BezierEase::new(out_x, out_y, in_x, in_y).ok_or_else(|| {
            PersistenceError::InvalidEnum {
                field: "clip_keyframe_ease.handles",
                value: format!("{handles:?}"),
            }
        })?;
        if let Some(keyframe) = keyframes.get_mut(&clip_id).and_then(|list| {
            list.iter_mut()
                .find(|keyframe| keyframe.property == property && keyframe.time == time)
        }) {
            keyframe.interpolation = KeyframeInterpolation::Bezier(ease);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn properties_round_trip() -> Result<(), PersistenceError> {
        for property in [
            AnimatedProperty::Opacity,
            AnimatedProperty::AudioGain,
            AnimatedProperty::Effect {
                effect: 3,
                setting: 7,
            },
        ] {
            assert_eq!(read_property(&stored_property(property))?, property);
        }
        assert!(read_property("effect.3").is_err());
        assert!(read_property("effect.x.1").is_err());
        Ok(())
    }
}
