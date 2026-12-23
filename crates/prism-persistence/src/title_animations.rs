//! Storage for title animation (schema v58): one row per animated title,
//! beside its style. A title without a row does not move, as before.

use super::{PersistenceError, Project, Transaction, parse_uuid};
use prism_core::TitleId;
use prism_project::{TitleAnimation, TitleEase, TitleMotion, TitleMove, TitleMoveKind, TitleStyle};
use prism_timeline::RationalTime;
use rusqlite::{Connection, params};
use std::collections::BTreeMap;

/// Table definition shared by fresh databases and the migration.
pub(super) const TABLE: &str = "CREATE TABLE IF NOT EXISTS title_animation (
     title_id TEXT PRIMARY KEY NOT NULL REFERENCES title(id) ON DELETE CASCADE,
     entrance_kind TEXT, entrance_value INTEGER, entrance_scale INTEGER, entrance_ease TEXT,
     exit_kind TEXT, exit_value INTEGER, exit_scale INTEGER, exit_ease TEXT,
     motion TEXT NOT NULL CHECK(motion IN ('still', 'roll', 'crawl'))
 );";

/// A move's four columns: kind, duration ticks and timescale, and ease.
type MoveColumns = (Option<String>, Option<i64>, Option<i64>, Option<String>);

fn columns(movement: Option<TitleMove>) -> MoveColumns {
    movement.map_or((None, None, None, None), |movement| {
        (
            Some(movement.kind.name().to_owned()),
            Some(movement.duration.value()),
            Some(i64::from(movement.duration.timescale())),
            Some(movement.ease.name().to_owned()),
        )
    })
}

fn movement(
    field: &'static str,
    (kind, value, scale, ease): MoveColumns,
) -> Result<Option<TitleMove>, PersistenceError> {
    let (Some(kind), Some(value), Some(scale), Some(ease)) = (kind, value, scale, ease) else {
        return Ok(None);
    };
    let invalid = |value: String| PersistenceError::InvalidEnum { field, value };
    let kind = TitleMoveKind::from_name(&kind).ok_or_else(|| invalid(kind.clone()))?;
    let ease = TitleEase::from_name(&ease).ok_or_else(|| invalid(ease.clone()))?;
    let duration = u32::try_from(scale)
        .ok()
        .and_then(|scale| RationalTime::new(value, scale).ok())
        .ok_or_else(|| invalid(format!("{value}/{scale}")))?;
    Ok(Some(TitleMove {
        kind,
        duration,
        ease,
    }))
}

pub(super) fn write(
    transaction: &Transaction<'_>,
    project: &Project,
) -> Result<(), PersistenceError> {
    for (title_id, style) in project.title_styles() {
        let animation = style.animation;
        if !animation.is_animated() {
            continue;
        }
        let entrance = columns(animation.entrance);
        let exit = columns(animation.exit);
        transaction.execute(
            "INSERT INTO title_animation(title_id, entrance_kind, entrance_value, \
             entrance_scale, entrance_ease, exit_kind, exit_value, exit_scale, exit_ease, \
             motion) VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
            params![
                title_id.as_uuid().to_string(),
                entrance.0,
                entrance.1,
                entrance.2,
                entrance.3,
                exit.0,
                exit.1,
                exit.2,
                exit.3,
                animation.motion.name(),
            ],
        )?;
    }
    Ok(())
}

/// Adds the stored animations to `styles`; a title with an animation and
/// no style row gets the default style with it. `Project::restore` checks
/// them.
pub(super) fn read(
    connection: &Connection,
    styles: &mut BTreeMap<TitleId, TitleStyle>,
) -> Result<(), PersistenceError> {
    let mut statement = connection.prepare(
        "SELECT title_id, entrance_kind, entrance_value, entrance_scale, entrance_ease, \
         exit_kind, exit_value, exit_scale, exit_ease, motion FROM title_animation",
    )?;
    let rows = statement.query_map([], |row| {
        Ok((
            row.get::<_, String>(0)?,
            (row.get(1)?, row.get(2)?, row.get(3)?, row.get(4)?),
            (row.get(5)?, row.get(6)?, row.get(7)?, row.get(8)?),
            row.get::<_, String>(9)?,
        ))
    })?;
    for row in rows {
        let (raw_id, entrance, exit, motion) = row?;
        let motion =
            TitleMotion::from_name(&motion).ok_or_else(|| PersistenceError::InvalidEnum {
                field: "title_animation.motion",
                value: motion.clone(),
            })?;
        styles
            .entry(TitleId::from_uuid(parse_uuid(
                "title_animation.title_id",
                &raw_id,
            )?))
            .or_default()
            .animation = TitleAnimation {
            entrance: movement("title_animation.entrance", entrance)?,
            exit: movement("title_animation.exit", exit)?,
            motion,
        };
    }
    Ok(())
}
