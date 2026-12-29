//! Storage for title keyframes (#714, schema v74): one row per keyframe of
//! a title's position, scale or opacity, beside its style. A title without
//! rows has none, as before.

use super::{
    PersistenceError, Project, Transaction, interpolation_name, parse_interpolation, parse_uuid,
};
use prism_core::TitleId;
use prism_project::{TitleKeyframe, TitleProperty, TitleStyle};
use prism_timeline::RationalTime;
use rusqlite::{Connection, params};
use std::collections::BTreeMap;

/// Table definition shared by fresh databases and the migration.
pub(super) const TABLE: &str = "CREATE TABLE IF NOT EXISTS title_keyframe (
     title_id TEXT NOT NULL REFERENCES title(id) ON DELETE CASCADE,
     property TEXT NOT NULL CHECK(property IN ('position_x', 'position_y', 'scale', 'opacity')),
     time_value INTEGER NOT NULL CHECK(time_value >= 0),
     time_scale INTEGER NOT NULL CHECK(time_scale > 0),
     value REAL NOT NULL,
     interpolation TEXT NOT NULL,
     PRIMARY KEY(title_id, property, time_value, time_scale)
 );";

pub(super) fn write(
    transaction: &Transaction<'_>,
    project: &Project,
) -> Result<(), PersistenceError> {
    for (title_id, style) in project.title_styles() {
        for key in &style.keyframes {
            transaction.execute(
                "INSERT INTO title_keyframe(title_id, property, time_value, time_scale, value, \
                 interpolation) VALUES(?1, ?2, ?3, ?4, ?5, ?6)",
                params![
                    title_id.as_uuid().to_string(),
                    key.property.name(),
                    key.time.value(),
                    i64::from(key.time.timescale()),
                    f64::from(key.value),
                    interpolation_name(key.interpolation),
                ],
            )?;
        }
    }
    Ok(())
}

/// Adds the stored keyframes to `styles`; a title with keyframes and no
/// style row gets the default style with them. `Project::restore` checks
/// them.
pub(super) fn read(
    connection: &Connection,
    styles: &mut BTreeMap<TitleId, TitleStyle>,
) -> Result<(), PersistenceError> {
    let mut statement = connection.prepare(
        "SELECT title_id, property, time_value, time_scale, value, interpolation \
         FROM title_keyframe ORDER BY title_id, property, time_value * 1.0 / time_scale",
    )?;
    let rows = statement.query_map([], |row| {
        Ok((
            row.get::<_, String>(0)?,
            row.get::<_, String>(1)?,
            row.get::<_, i64>(2)?,
            row.get::<_, i64>(3)?,
            row.get::<_, f32>(4)?,
            row.get::<_, String>(5)?,
        ))
    })?;
    for row in rows {
        let (raw_id, property, value, scale, level, interpolation) = row?;
        let property =
            TitleProperty::from_name(&property).ok_or_else(|| PersistenceError::InvalidEnum {
                field: "title_keyframe.property",
                value: property.clone(),
            })?;
        let time = u32::try_from(scale)
            .ok()
            .and_then(|scale| RationalTime::new(value, scale).ok())
            .ok_or_else(|| PersistenceError::InvalidEnum {
                field: "title_keyframe.time",
                value: format!("{value}/{scale}"),
            })?;
        let style = styles
            .entry(TitleId::from_uuid(parse_uuid(
                "title_keyframe.title_id",
                &raw_id,
            )?))
            .or_default();
        style.keyframes.push(TitleKeyframe {
            property,
            time,
            value: level,
            interpolation: parse_interpolation(&interpolation)?,
        });
        style.keyframes.sort_by_key(|key| (key.property, key.time));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use prism_commands::{Command, CommandEngine};
    use prism_core::{SequenceId, TitleId};
    use prism_project::{
        KeyframeInterpolation, Project, RgbaColor, Title, TitleAlignment, TitleFontWeight,
        TitleKeyframe, TitleProperty, TitleStyle,
    };
    use prism_timeline::RationalTime;
    use rusqlite::Connection;

    #[test]
    fn title_keyframes_round_trip_and_migrate_from_v73() -> Result<(), Box<dyn std::error::Error>> {
        let mut project = Project::new("Title keys");
        let sequence_id = SequenceId::new();
        let title_id = TitleId::new();
        let style = TitleStyle {
            keyframes: vec![
                TitleKeyframe {
                    property: TitleProperty::Opacity,
                    time: RationalTime::ZERO,
                    value: 0.0,
                    interpolation: KeyframeInterpolation::EaseInOut,
                },
                TitleKeyframe {
                    property: TitleProperty::Opacity,
                    time: RationalTime::from_integer(1),
                    value: 1.0,
                    interpolation: KeyframeInterpolation::Linear,
                },
            ],
            ..TitleStyle::DEFAULT
        };
        CommandEngine::execute_transaction(
            &mut project,
            "Setup",
            vec![
                Command::CreateSequence {
                    id: sequence_id,
                    name: "Main".to_owned(),
                },
                Command::AddTitle {
                    sequence_id,
                    title: Title {
                        id: title_id,
                        text: "Hello".to_owned(),
                        font_family: "Inter".to_owned(),
                        font_size: 48.0,
                        font_weight: TitleFontWeight::Bold,
                        alignment: TitleAlignment::Center,
                        fill: RgbaColor {
                            red: 1.0,
                            green: 1.0,
                            blue: 1.0,
                            alpha: 1.0,
                        },
                        stroke: None,
                        background: None,
                        start: RationalTime::ZERO,
                        duration: RationalTime::from_integer(3),
                    },
                },
                Command::SetTitleStyle {
                    sequence_id,
                    title_id,
                    style: style.clone(),
                },
            ],
        )?;
        let folder = std::env::temp_dir().join(format!("prism-title-keys-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder)?;
        let path = folder.join("keys.prism");
        crate::save_atomic(&project, &path)?;
        let restored = crate::load(&path)?;
        assert_eq!(restored.title_style(title_id), style);

        // A v73 file has no table; titles open with no keyframes.
        let connection = Connection::open(&path)?;
        connection.execute_batch("DROP TABLE title_keyframe; PRAGMA user_version = 73;")?;
        drop(connection);
        let migrated = crate::load(&path)?;
        assert!(migrated.title_style(title_id).keyframes.is_empty());
        crate::save_atomic(&migrated, &path)?;
        std::fs::remove_dir_all(&folder)?;
        Ok(())
    }
}
