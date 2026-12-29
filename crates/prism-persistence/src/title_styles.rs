//! Storage for title styles (schema v40): one row per title whose style is
//! not the default. A title without a row is plain, as before.

use super::{PersistenceError, Project, Transaction, parse_uuid};
use prism_core::TitleId;
use prism_project::{RgbaColor, TitleShadow, TitleStyle};
use rusqlite::{Connection, params};
use std::collections::BTreeMap;

/// Table definition shared by fresh databases and the migration.
pub(super) const TABLE: &str = "CREATE TABLE IF NOT EXISTS title_style (
     title_id TEXT PRIMARY KEY NOT NULL REFERENCES title(id) ON DELETE CASCADE,
     italic INTEGER NOT NULL CHECK(italic IN (0, 1)),
     all_caps INTEGER NOT NULL CHECK(all_caps IN (0, 1)),
     underline INTEGER NOT NULL CHECK(underline IN (0, 1)),
     tracking REAL NOT NULL,
     leading REAL NOT NULL,
     offset_x REAL NOT NULL,
     offset_y REAL NOT NULL,
     shadow_red REAL, shadow_green REAL, shadow_blue REAL, shadow_alpha REAL,
     shadow_distance REAL, shadow_angle REAL, shadow_softness REAL
 );";

pub(super) fn write(
    transaction: &Transaction<'_>,
    project: &Project,
) -> Result<(), PersistenceError> {
    for (title_id, style) in project.title_styles() {
        let shadow = style.shadow;
        transaction.execute(
            "INSERT INTO title_style(title_id, italic, all_caps, underline, tracking, leading, \
             offset_x, offset_y, shadow_red, shadow_green, shadow_blue, shadow_alpha, \
             shadow_distance, shadow_angle, shadow_softness) \
             VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15)",
            params![
                title_id.as_uuid().to_string(),
                style.italic,
                style.all_caps,
                style.underline,
                f64::from(style.tracking),
                f64::from(style.leading),
                f64::from(style.offset[0]),
                f64::from(style.offset[1]),
                shadow.map(|shadow| f64::from(shadow.color.red)),
                shadow.map(|shadow| f64::from(shadow.color.green)),
                shadow.map(|shadow| f64::from(shadow.color.blue)),
                shadow.map(|shadow| f64::from(shadow.color.alpha)),
                shadow.map(|shadow| f64::from(shadow.distance)),
                shadow.map(|shadow| f64::from(shadow.angle)),
                shadow.map(|shadow| f64::from(shadow.softness)),
            ],
        )?;
    }
    Ok(())
}

/// The shadow from its seven stored columns; none when any is missing.
fn shadow(values: [Option<f32>; 7]) -> Option<TitleShadow> {
    let [red, green, blue, alpha, distance, angle, softness] = values;
    Some(TitleShadow {
        color: RgbaColor {
            red: red?,
            green: green?,
            blue: blue?,
            alpha: alpha?,
        },
        distance: distance?,
        angle: angle?,
        softness: softness?,
    })
}

/// Reads the stored styles; `Project::restore` checks them.
pub(super) fn read(
    connection: &Connection,
) -> Result<BTreeMap<TitleId, TitleStyle>, PersistenceError> {
    let mut statement = connection.prepare(
        "SELECT title_id, italic, all_caps, underline, tracking, leading, offset_x, offset_y, \
         shadow_red, shadow_green, shadow_blue, shadow_alpha, shadow_distance, shadow_angle, \
         shadow_softness FROM title_style ORDER BY title_id",
    )?;
    let rows = statement.query_map([], |row| {
        let mut shadow_values = [None; 7];
        for (slot, value) in shadow_values.iter_mut().enumerate() {
            *value = row.get::<_, Option<f32>>(8 + slot)?;
        }
        Ok((
            row.get::<_, String>(0)?,
            [
                row.get::<_, bool>(1)?,
                row.get::<_, bool>(2)?,
                row.get::<_, bool>(3)?,
            ],
            [
                row.get::<_, f32>(4)?,
                row.get::<_, f32>(5)?,
                row.get::<_, f32>(6)?,
                row.get::<_, f32>(7)?,
            ],
            shadow_values,
        ))
    })?;
    let mut styles = BTreeMap::new();
    for row in rows {
        let (raw_id, [italic, all_caps, underline], [tracking, leading, x, y], shadow_values) =
            row?;
        styles.insert(
            TitleId::from_uuid(parse_uuid("title_style.title_id", &raw_id)?),
            TitleStyle {
                italic,
                all_caps,
                underline,
                tracking,
                leading,
                offset: [x, y],
                shadow: shadow(shadow_values),
                shapes: Vec::new(),
                animation: prism_project::TitleAnimation::NONE,
                keyframes: Vec::new(),
            },
        );
    }
    Ok(styles)
}
