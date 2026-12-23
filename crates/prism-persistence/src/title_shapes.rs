//! Storage for the shapes in titles (schema v46; lines and opacity since
//! v58): one row per shape, in order, beside the title's style. A title
//! without rows has no shapes, as before.

use super::{PersistenceError, Project, Transaction, parse_uuid};
use prism_core::TitleId;
use prism_project::{RgbaColor, TitleShape, TitleShapeKind, TitleStroke, TitleStyle};
use rusqlite::{Connection, params};
use std::collections::BTreeMap;

/// Table definition shared by fresh databases and the migration.
pub(super) const TABLE: &str = "CREATE TABLE IF NOT EXISTS title_shape (
     title_id TEXT NOT NULL REFERENCES title(id) ON DELETE CASCADE,
     position INTEGER NOT NULL CHECK(position >= 0),
     kind TEXT NOT NULL CHECK(kind IN ('rectangle', 'ellipse', 'line')),
     center_x REAL NOT NULL, center_y REAL NOT NULL,
     width REAL NOT NULL, height REAL NOT NULL,
     rotation REAL NOT NULL,
     corner_radius REAL NOT NULL,
     fill_red REAL, fill_green REAL, fill_blue REAL, fill_alpha REAL,
     stroke_red REAL, stroke_green REAL, stroke_blue REAL, stroke_alpha REAL,
     stroke_width REAL,
     opacity REAL NOT NULL DEFAULT 1,
     PRIMARY KEY(title_id, position)
 );";

fn colour(values: [Option<f32>; 4]) -> Option<RgbaColor> {
    let [red, green, blue, alpha] = values;
    Some(RgbaColor {
        red: red?,
        green: green?,
        blue: blue?,
        alpha: alpha?,
    })
}

fn channels(colour: Option<RgbaColor>) -> [Option<f64>; 4] {
    colour.map_or([None; 4], |colour| {
        [colour.red, colour.green, colour.blue, colour.alpha].map(|value| Some(f64::from(value)))
    })
}

pub(super) fn write(
    transaction: &Transaction<'_>,
    project: &Project,
) -> Result<(), PersistenceError> {
    for (title_id, style) in project.title_styles() {
        for (position, shape) in style.shapes.iter().enumerate() {
            let fill = channels(shape.fill);
            let stroke = channels(shape.stroke.map(|stroke| stroke.color));
            transaction.execute(
                "INSERT INTO title_shape(title_id, position, kind, center_x, center_y, width, \
                 height, rotation, corner_radius, fill_red, fill_green, fill_blue, fill_alpha, \
                 stroke_red, stroke_green, stroke_blue, stroke_alpha, stroke_width, opacity) \
                 VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, \
                 ?17, ?18, ?19)",
                params![
                    title_id.as_uuid().to_string(),
                    i64::try_from(position).unwrap_or(i64::MAX),
                    shape.kind.name(),
                    f64::from(shape.center[0]),
                    f64::from(shape.center[1]),
                    f64::from(shape.size[0]),
                    f64::from(shape.size[1]),
                    f64::from(shape.rotation),
                    f64::from(shape.corner_radius),
                    fill[0],
                    fill[1],
                    fill[2],
                    fill[3],
                    stroke[0],
                    stroke[1],
                    stroke[2],
                    stroke[3],
                    shape.stroke.map(|stroke| f64::from(stroke.width)),
                    f64::from(shape.opacity),
                ],
            )?;
        }
    }
    Ok(())
}

/// Adds the stored shapes to `styles`, in order; a title with shapes and no
/// style row gets the default style with them. `Project::restore` checks
/// them.
pub(super) fn read(
    connection: &Connection,
    styles: &mut BTreeMap<TitleId, TitleStyle>,
) -> Result<(), PersistenceError> {
    let mut statement = connection.prepare(
        "SELECT title_id, kind, center_x, center_y, width, height, rotation, corner_radius, \
         fill_red, fill_green, fill_blue, fill_alpha, stroke_red, stroke_green, stroke_blue, \
         stroke_alpha, stroke_width, opacity FROM title_shape ORDER BY title_id, position",
    )?;
    let rows = statement.query_map([], |row| {
        let mut numbers = [0.0_f32; 6];
        for (slot, value) in numbers.iter_mut().enumerate() {
            *value = row.get(2 + slot)?;
        }
        let mut optional = [None; 9];
        for (slot, value) in optional.iter_mut().enumerate() {
            *value = row.get::<_, Option<f32>>(8 + slot)?;
        }
        Ok((
            row.get::<_, String>(0)?,
            row.get::<_, String>(1)?,
            numbers,
            optional,
            row.get::<_, f32>(17)?,
        ))
    })?;
    for row in rows {
        let (raw_id, kind, [x, y, width, height, rotation, corner_radius], optional, opacity) =
            row?;
        let [fr, fg, fb, fa, sr, sg, sb, sa, stroke_width] = optional;
        let kind =
            TitleShapeKind::from_name(&kind).ok_or_else(|| PersistenceError::InvalidEnum {
                field: "title_shape.kind",
                value: kind.clone(),
            })?;
        let stroke = colour([sr, sg, sb, sa])
            .zip(stroke_width)
            .map(|(color, width)| TitleStroke { color, width });
        styles
            .entry(TitleId::from_uuid(parse_uuid(
                "title_shape.title_id",
                &raw_id,
            )?))
            .or_default()
            .shapes
            .push(TitleShape {
                kind,
                center: [x, y],
                size: [width, height],
                rotation,
                corner_radius,
                fill: colour([fr, fg, fb, fa]),
                stroke,
                opacity,
            });
    }
    Ok(())
}

/// Rebuilds the shape table so it holds lines and each shape's opacity,
/// unless it already does. `SQLite` cannot widen a CHECK in place; rows keep
/// their values and become fully opaque.
pub(super) fn add_lines_and_opacity(connection: &Connection) -> Result<(), PersistenceError> {
    let needs_rebuild: bool = connection.query_row(
        "SELECT COUNT(*) > 0 FROM sqlite_master WHERE type = 'table' AND name = 'title_shape' \
         AND sql NOT LIKE '%''line''%'",
        [],
        |row| row.get(0),
    )?;
    if !needs_rebuild {
        return Ok(());
    }
    let enforced: bool = connection.query_row("PRAGMA foreign_keys", [], |row| row.get(0))?;
    connection.execute_batch("PRAGMA foreign_keys = OFF;")?;
    let columns = "title_id, position, kind, center_x, center_y, width, height, rotation, \
                   corner_radius, fill_red, fill_green, fill_blue, fill_alpha, stroke_red, \
                   stroke_green, stroke_blue, stroke_alpha, stroke_width";
    let rebuilt = connection.execute_batch(&format!(
        "BEGIN;
         {}
         INSERT INTO title_shape_rebuilt ({columns}) SELECT {columns} FROM title_shape;
         DROP TABLE title_shape;
         ALTER TABLE title_shape_rebuilt RENAME TO title_shape;
         COMMIT;",
        TABLE.replacen("title_shape (", "title_shape_rebuilt (", 1)
    ));
    if rebuilt.is_err() {
        let _ = connection.execute_batch("ROLLBACK;");
    }
    if enforced {
        connection.execute_batch("PRAGMA foreign_keys = ON;")?;
    }
    rebuilt.map_err(PersistenceError::from)
}
