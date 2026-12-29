//! Storage for caption styles (schema v50): one row per sequence with a
//! style. A sequence without a row uses the standard look. Caption tracks
//! with a style of their own have a row in `caption_track_style` (v54), and
//! captions with one have a row in `caption_own_style` (v55). Each row's
//! `font` column (v64) names a packaged font family.

use super::{PersistenceError, Project, Transaction, parse_uuid};
use prism_core::{CaptionId, SequenceId};
use prism_project::{
    CaptionOutline, CaptionPlacement, CaptionStyle, FontFamily, RgbaColor, TitleAlignment,
};
use rusqlite::{Connection, Row, params_from_iter, types::Value};
use std::collections::BTreeMap;

/// The style columns both tables share.
macro_rules! style_columns {
    () => {
        "size REAL NOT NULL,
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
     shadow_red REAL, shadow_green REAL, shadow_blue REAL, shadow_alpha REAL"
    };
}

/// Adds the `font` column (v64) to each caption style table that lacks
/// it: fresh databases, which are written before they are migrated, and
/// the v63 to v64 migration. Older rows draw in Inter.
pub(super) fn add_font_columns(connection: &Connection) -> Result<(), PersistenceError> {
    for table in ["caption_style", "caption_track_style", "caption_own_style"] {
        let exists: bool = connection.query_row(
            &format!("SELECT COUNT(*) > 0 FROM pragma_table_info('{table}') WHERE name = 'font'"),
            [],
            |row| row.get(0),
        )?;
        if !exists {
            connection.execute_batch(&format!(
                "ALTER TABLE {table} ADD COLUMN font TEXT NOT NULL DEFAULT 'Inter';"
            ))?;
        }
    }
    Ok(())
}

/// Table definition shared by fresh databases and the v49 to v50 migration.
pub(super) const TABLE: &str = concat!(
    "CREATE TABLE IF NOT EXISTS caption_style (
     sequence_id TEXT PRIMARY KEY NOT NULL REFERENCES sequence(id) ON DELETE CASCADE,
     ",
    style_columns!(),
    "
 );"
);

/// A caption track's own style (schema v54).
pub(super) const TRACK_TABLE: &str = concat!(
    "CREATE TABLE IF NOT EXISTS caption_track_style (
     sequence_id TEXT NOT NULL REFERENCES sequence(id) ON DELETE CASCADE,
     position INTEGER NOT NULL CHECK(position >= 0),
     ",
    style_columns!(),
    ",
     PRIMARY KEY(sequence_id, position)
 );"
);

/// A caption's own style (schema v55), on any track.
pub(super) const CAPTION_TABLE: &str = concat!(
    "CREATE TABLE IF NOT EXISTS caption_own_style (
     caption_id TEXT PRIMARY KEY NOT NULL REFERENCES caption(id) ON DELETE CASCADE,
     ",
    style_columns!(),
    "
 );"
);

const COLUMNS: &str = "size, bold, italic, all_caps, alignment, placement, \
     fill_red, fill_green, fill_blue, fill_alpha, \
     outline_red, outline_green, outline_blue, outline_alpha, outline_width, \
     background_red, background_green, background_blue, background_alpha, \
     shadow_red, shadow_green, shadow_blue, shadow_alpha, font";

/// How many values [`COLUMNS`] holds.
const STYLE_VALUES: usize = 24;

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

/// A style's values in [`COLUMNS`] order.
fn style_values(style: &CaptionStyle) -> Vec<Value> {
    let mut values = vec![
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
    values.push(Value::Text(style.font.name().to_owned()));
    values
}

/// `INSERT` into `table` with `keys` before the style columns.
fn insert_sql(table: &str, keys: &str, key_count: usize) -> String {
    let placeholders = (1..=key_count + STYLE_VALUES)
        .map(|n| format!("?{n}"))
        .collect::<Vec<_>>()
        .join(", ");
    format!("INSERT INTO {table}({keys}, {COLUMNS}) VALUES({placeholders})")
}

pub(super) fn write(
    transaction: &Transaction<'_>,
    project: &Project,
) -> Result<(), PersistenceError> {
    let sql = insert_sql("caption_style", "sequence_id", 1);
    for (sequence_id, style) in project.caption_styles() {
        let mut values = vec![Value::Text(sequence_id.as_uuid().to_string())];
        values.extend(style_values(style));
        transaction.execute(&sql, params_from_iter(values))?;
    }
    let sql = insert_sql("caption_track_style", "sequence_id, position", 2);
    for (sequence_id, tracks) in project.all_caption_tracks() {
        for (index, track) in tracks.tracks.iter().enumerate() {
            let Some(style) = &track.style else {
                continue;
            };
            let mut values = vec![
                Value::Text(sequence_id.as_uuid().to_string()),
                Value::Integer(i64::try_from(index).unwrap_or(i64::MAX)),
            ];
            values.extend(style_values(style));
            transaction.execute(&sql, params_from_iter(values))?;
        }
    }
    Ok(())
}

/// Writes a caption's own style, if it has one.
pub(super) fn write_caption_style(
    transaction: &Transaction<'_>,
    caption_id: CaptionId,
    style: Option<&CaptionStyle>,
) -> Result<(), PersistenceError> {
    let Some(style) = style else {
        return Ok(());
    };
    let mut values = vec![Value::Text(caption_id.as_uuid().to_string())];
    values.extend(style_values(style));
    transaction.execute(
        &insert_sql("caption_own_style", "caption_id", 1),
        params_from_iter(values),
    )?;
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

/// The style in a row's [`COLUMNS`], starting at column `first`.
fn read_style(row: &Row<'_>, first: usize) -> rusqlite::Result<CaptionStyle> {
    let mut reals = [None; 17];
    for (slot, value) in reals.iter_mut().enumerate() {
        *value = row.get::<_, Option<f32>>(first + 6 + slot)?;
    }
    let outline = read_colour(&reals[4..8]).and_then(|color| {
        Some(CaptionOutline {
            color,
            width: reals[8]?,
        })
    });
    Ok(CaptionStyle {
        size: row.get(first)?,
        bold: row.get(first + 1)?,
        italic: row.get(first + 2)?,
        all_caps: row.get(first + 3)?,
        fill: read_colour(&reals[0..4]).unwrap_or(CaptionStyle::STANDARD.fill),
        outline,
        background: read_colour(&reals[9..13]),
        shadow: read_colour(&reals[13..17]),
        alignment: match row.get::<_, i64>(first + 4)? {
            0 => TitleAlignment::Left,
            2 => TitleAlignment::Right,
            _ => TitleAlignment::Center,
        },
        placement: match row.get::<_, i64>(first + 5)? {
            1 => CaptionPlacement::Middle,
            2 => CaptionPlacement::Top,
            _ => CaptionPlacement::Bottom,
        },
        font: FontFamily::resolve(&row.get::<_, String>(first + 23)?),
    })
}

/// Reads the stored styles; `Project::restore` checks their ranges.
pub(super) fn read(
    connection: &Connection,
) -> Result<BTreeMap<SequenceId, CaptionStyle>, PersistenceError> {
    let mut statement = connection.prepare(&format!(
        "SELECT sequence_id, {COLUMNS} FROM caption_style ORDER BY sequence_id"
    ))?;
    let rows = statement.query_map([], |row| {
        Ok((row.get::<_, String>(0)?, read_style(row, 1)?))
    })?;
    let mut styles = BTreeMap::new();
    for row in rows {
        let (raw_id, style) = row?;
        styles.insert(
            SequenceId::from_uuid(parse_uuid("caption_style.sequence_id", &raw_id)?),
            style,
        );
    }
    Ok(styles)
}

/// Reads the caption tracks' own styles by sequence and track position.
pub(super) fn read_track_styles(
    connection: &Connection,
) -> Result<Vec<(SequenceId, i64, CaptionStyle)>, PersistenceError> {
    let mut statement = connection.prepare(&format!(
        "SELECT sequence_id, position, {COLUMNS} FROM caption_track_style"
    ))?;
    let rows = statement.query_map([], |row| {
        Ok((
            row.get::<_, String>(0)?,
            row.get::<_, i64>(1)?,
            read_style(row, 2)?,
        ))
    })?;
    let mut styles = Vec::new();
    for row in rows {
        let (raw_id, position, style) = row?;
        let sequence_id =
            SequenceId::from_uuid(parse_uuid("caption_track_style.sequence_id", &raw_id)?);
        styles.push((sequence_id, position, style));
    }
    Ok(styles)
}

/// Reads the captions' own styles by caption.
pub(super) fn read_caption_styles(
    connection: &Connection,
) -> Result<BTreeMap<CaptionId, CaptionStyle>, PersistenceError> {
    let mut statement = connection.prepare(&format!(
        "SELECT caption_id, {COLUMNS} FROM caption_own_style"
    ))?;
    let rows = statement.query_map([], |row| {
        Ok((row.get::<_, String>(0)?, read_style(row, 1)?))
    })?;
    let mut styles = BTreeMap::new();
    for row in rows {
        let (raw_id, style) = row?;
        styles.insert(
            CaptionId::from_uuid(parse_uuid("caption_own_style.caption_id", &raw_id)?),
            style,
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

    #[test]
    fn caption_own_styles_round_trip_on_every_track_and_v54_projects_open_without_any()
    -> Result<(), Box<dyn std::error::Error>> {
        let caption = |start: i64, style: Option<CaptionStyle>| prism_project::Caption {
            id: prism_core::CaptionId::new(),
            start: prism_timeline::RationalTime::from_integer(start),
            duration: prism_timeline::RationalTime::from_integer(1),
            text: "Styled".to_owned(),
            words: Vec::new(),
            style,
            speaker: None,
        };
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
        let social = CaptionStyle::PRESETS[3].1;
        let outline = CaptionStyle::PRESETS[2].1;
        project.set_captions(
            sequence_id,
            vec![caption(0, Some(social)), caption(2, None)],
        );
        project.add_caption_track(sequence_id, "Second")?;
        project.set_captions(sequence_id, vec![caption(0, Some(outline))]);

        let mut connection = Connection::open_in_memory()?;
        save_to_connection(&mut connection, &project)?;
        let loaded = load_from_connection(&connection)?;
        assert_eq!(
            loaded.caption_tracks(sequence_id),
            project.caption_tracks(sequence_id)
        );
        assert_eq!(loaded.captions(sequence_id)[0].style, Some(outline));

        connection.execute_batch("DROP TABLE caption_own_style; PRAGMA user_version = 54;")?;
        let migrated = load_from_connection(&connection)?;
        let tracks = migrated.caption_tracks(sequence_id);
        assert!(
            tracks
                .tracks
                .iter()
                .flat_map(|track| &track.captions)
                .all(|caption| caption.style.is_none())
        );
        Ok(())
    }

    #[test]
    fn caption_fonts_round_trip_and_v63_projects_draw_in_inter()
    -> Result<(), Box<dyn std::error::Error>> {
        use prism_project::FontFamily;
        let mut project = Project::new("Caption fonts");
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
        let in_font = |font| CaptionStyle {
            font,
            ..CaptionStyle::STANDARD
        };
        project.set_caption_style(sequence_id, Some(in_font(FontFamily::Oswald)));
        project.set_captions(
            sequence_id,
            vec![prism_project::Caption {
                id: prism_core::CaptionId::new(),
                start: prism_timeline::RationalTime::from_integer(0),
                duration: prism_timeline::RationalTime::from_integer(1),
                text: "Own".to_owned(),
                words: Vec::new(),
                style: Some(in_font(FontFamily::JetBrainsMono)),
                speaker: None,
            }],
        );
        project.add_caption_track(sequence_id, "Second")?;
        project.set_caption_track_style(sequence_id, 1, Some(in_font(FontFamily::Merriweather)))?;

        let mut connection = Connection::open_in_memory()?;
        save_to_connection(&mut connection, &project)?;
        let loaded = load_from_connection(&connection)?;
        assert_eq!(
            loaded.caption_style(sequence_id),
            Some(in_font(FontFamily::Oswald))
        );
        assert_eq!(
            loaded.caption_track_style(sequence_id, 1),
            Some(in_font(FontFamily::Merriweather))
        );
        assert_eq!(
            loaded.caption_tracks(sequence_id),
            project.caption_tracks(sequence_id)
        );

        connection.execute_batch(
            "ALTER TABLE caption_style DROP COLUMN font;
             ALTER TABLE caption_track_style DROP COLUMN font;
             ALTER TABLE caption_own_style DROP COLUMN font;
             PRAGMA user_version = 63;",
        )?;
        let migrated = load_from_connection(&connection)?;
        assert_eq!(
            migrated.caption_style(sequence_id),
            Some(CaptionStyle::STANDARD)
        );
        assert_eq!(
            migrated.caption_track_style(sequence_id, 1),
            Some(CaptionStyle::STANDARD)
        );
        assert_eq!(
            migrated.caption_tracks(sequence_id).tracks[0].captions[0].style,
            Some(CaptionStyle::STANDARD)
        );
        let version: u32 = connection.query_row("PRAGMA user_version", [], |row| row.get(0))?;
        assert_eq!(version, crate::STORAGE_SCHEMA_VERSION);
        Ok(())
    }
}
