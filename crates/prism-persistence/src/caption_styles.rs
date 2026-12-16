//! Storage for caption styles (schema v50): one row per sequence with a
//! style. A sequence without a row uses the standard look.

use super::{PersistenceError, Project, Transaction, parse_uuid};
use prism_core::SequenceId;
use prism_project::{CaptionOutline, CaptionPlacement, CaptionStyle, RgbaColor, TitleAlignment};
use rusqlite::{Connection, params_from_iter, types::Value};
use std::collections::BTreeMap;

/// Table definition shared by fresh databases and the v49 to v50 migration.
pub(super) const TABLE: &str = "CREATE TABLE IF NOT EXISTS caption_style (
     sequence_id TEXT PRIMARY KEY NOT NULL REFERENCES sequence(id) ON DELETE CASCADE,
     size REAL NOT NULL,
     bold INTEGER NOT NULL CHECK(bold IN (0, 1)),
     italic INTEGER NOT NULL CHECK(italic IN (0, 1)),
     all_caps INTEGER NOT NULL CHECK(all_caps IN (0, 1)),
     alignment INTEGER NOT NULL CHECK(alignment IN (0, 1, 2)),
     placement INTEGER NOT NULL CHECK(placement IN (0, 1, 2)),
     fill_red REAL NOT NULL, fill_green REAL NOT NULL, fill_blue REAL NOT NULL,
     fill_alpha REAL NOT NULL,
     outline_red REAL, outline_green REAL, outline_blue REAL, outline_alpha REAL,
     outline_width REAL,
     background_red REAL, background_green REAL, background_blue REAL, background_alpha REAL,
     shadow_red REAL, shadow_green REAL, shadow_blue REAL, shadow_alpha REAL
 );";

const COLUMNS: &str = "sequence_id, size, bold, italic, all_caps, alignment, placement, \
     fill_red, fill_green, fill_blue, fill_alpha, \
     outline_red, outline_green, outline_blue, outline_alpha, outline_width, \
     background_red, background_green, background_blue, background_alpha, \
     shadow_red, shadow_green, shadow_blue, shadow_alpha";

fn colour(color: Option<RgbaColor>) -> [Value; 4] {
    let part =
        |value: Option<f32>| value.map_or(Value::Null, |value| Value::Real(f64::from(value)));
    [
        part(color.map(|c| c.red)),
        part(color.map(|c| c.green)),
        part(color.map(|c| c.blue)),
        part(color.map(|c| c.alpha)),
    ]
}

pub(super) fn write(
    transaction: &Transaction<'_>,
    project: &Project,
) -> Result<(), PersistenceError> {
    let placeholders = (1..=24)
        .map(|n| format!("?{n}"))
        .collect::<Vec<_>>()
        .join(", ");
    let sql = format!("INSERT INTO caption_style({COLUMNS}) VALUES({placeholders})");
    for (sequence_id, style) in project.caption_styles() {
        let mut values = vec![
            Value::Text(sequence_id.as_uuid().to_string()),
            Value::Real(f64::from(style.size)),
            Value::Integer(i64::from(style.bold)),
            Value::Integer(i64::from(style.italic)),
            Value::Integer(i64::from(style.all_caps)),
            Value::Integer(match style.alignment {
                TitleAlignment::Left => 0,
                TitleAlignment::Center => 1,
                TitleAlignment::Right => 2,
            }),
            Value::Integer(match style.placement {
                CaptionPlacement::Bottom => 0,
                CaptionPlacement::Middle => 1,
                CaptionPlacement::Top => 2,
            }),
        ];
        values.extend(colour(Some(style.fill)));
        values.extend(colour(style.outline.map(|outline| outline.color)));
        values.push(
            style
                .outline
                .map_or(Value::Null, |outline| Value::Real(f64::from(outline.width))),
        );
        values.extend(colour(style.background));
        values.extend(colour(style.shadow));
        transaction.execute(&sql, params_from_iter(values))?;
    }
    Ok(())
}

/// A colour from four stored columns; none when any is missing.
fn read_colour(parts: &[Option<f32>]) -> Option<RgbaColor> {
    Some(RgbaColor {
        red: (*parts.first()?)?,
        green: (*parts.get(1)?)?,
        blue: (*parts.get(2)?)?,
        alpha: (*parts.get(3)?)?,
    })
}

/// Reads the stored styles; `Project::restore` checks their ranges.
pub(super) fn read(
    connection: &Connection,
) -> Result<BTreeMap<SequenceId, CaptionStyle>, PersistenceError> {
    let mut statement = connection.prepare(&format!(
        "SELECT {COLUMNS} FROM caption_style ORDER BY sequence_id"
    ))?;
    let rows = statement.query_map([], |row| {
        let mut reals = [None; 17];
        for (slot, value) in reals.iter_mut().enumerate() {
            *value = row.get::<_, Option<f32>>(7 + slot)?;
        }
        Ok((
            row.get::<_, String>(0)?,
            row.get::<_, f32>(1)?,
            [
                row.get::<_, bool>(2)?,
                row.get::<_, bool>(3)?,
                row.get::<_, bool>(4)?,
            ],
            [row.get::<_, i64>(5)?, row.get::<_, i64>(6)?],
            reals,
        ))
    })?;
    let mut styles = BTreeMap::new();
    for row in rows {
        let (raw_id, size, [bold, italic, all_caps], [alignment, placement], reals) = row?;
        let outline = read_colour(&reals[4..8]).and_then(|color| {
            Some(CaptionOutline {
                color,
                width: reals[8]?,
            })
        });
        styles.insert(
            SequenceId::from_uuid(parse_uuid("caption_style.sequence_id", &raw_id)?),
            CaptionStyle {
                size,
                bold,
                italic,
                all_caps,
                fill: read_colour(&reals[0..4]).unwrap_or(CaptionStyle::STANDARD.fill),
                outline,
                background: read_colour(&reals[9..13]),
                shadow: read_colour(&reals[13..17]),
                alignment: match alignment {
                    0 => TitleAlignment::Left,
                    2 => TitleAlignment::Right,
                    _ => TitleAlignment::Center,
                },
                placement: match placement {
                    1 => CaptionPlacement::Middle,
                    2 => CaptionPlacement::Top,
                    _ => CaptionPlacement::Bottom,
                },
            },
        );
    }
    Ok(styles)
}

#[cfg(test)]
mod tests {
    use crate::{load_from_connection, save_to_connection};
    use prism_project::{CaptionStyle, Project, Sequence};
    use rusqlite::Connection;

    #[test]
    fn caption_styles_round_trip_and_v49_projects_open_without_one()
    -> Result<(), Box<dyn std::error::Error>> {
        let mut project = Project::new("Styled captions");
        let sequence_id = prism_core::SequenceId::new();
        project.sequences.insert(
            sequence_id,
            Sequence {
                id: sequence_id,
                name: "Main".to_owned(),
                tracks: Vec::new(),
                markers: Vec::new(),
                titles: Vec::new(),
                transitions: Vec::new(),
            },
        );
        for (_, preset) in CaptionStyle::PRESETS {
            project.set_caption_style(sequence_id, Some(preset));
            let mut connection = Connection::open_in_memory()?;
            save_to_connection(&mut connection, &project)?;
            assert_eq!(
                load_from_connection(&connection)?.caption_style(sequence_id),
                Some(preset)
            );
        }
        let mut connection = Connection::open_in_memory()?;
        save_to_connection(&mut connection, &project)?;
        connection.execute_batch("DROP TABLE caption_style; PRAGMA user_version = 49;")?;
        let migrated = load_from_connection(&connection)?;
        assert_eq!(migrated.caption_style(sequence_id), None);
        Ok(())
    }
}
