//! Storage for video clip effects (schema v20): one row per effect, in stack
//! order. Each kind keeps its parameters in the `a` to `e` columns.

use super::{PersistenceError, Project, Transaction, parse_uuid};
use prism_core::ClipId;
use prism_project::{VideoEffect, VideoEffectKind};
use rusqlite::{Connection, params};
use std::collections::BTreeMap;

/// Table definition shared by fresh databases and the v19 to v20 migration.
pub(super) const CLIP_EFFECT_TABLE: &str = "CREATE TABLE IF NOT EXISTS clip_effect (
     clip_id TEXT NOT NULL REFERENCES clip(id) ON DELETE CASCADE,
     position INTEGER NOT NULL CHECK(position >= 0),
     kind TEXT NOT NULL,
     enabled INTEGER NOT NULL CHECK(enabled IN (0, 1)),
     a REAL NOT NULL DEFAULT 0,
     b REAL NOT NULL DEFAULT 0,
     c REAL NOT NULL DEFAULT 0,
     d REAL NOT NULL DEFAULT 0,
     e REAL NOT NULL DEFAULT 0,
     PRIMARY KEY(clip_id, position)
 );";

/// The stored kind name and parameter columns of an effect.
fn columns(kind: VideoEffectKind) -> (&'static str, [f32; 5]) {
    match kind {
        VideoEffectKind::BasicColor {
            exposure,
            contrast,
            saturation,
            temperature,
            tint,
        } => (
            "basic_color",
            [exposure, contrast, saturation, temperature, tint],
        ),
        VideoEffectKind::GaussianBlur { radius } => ("gaussian_blur", [radius, 0.0, 0.0, 0.0, 0.0]),
        VideoEffectKind::Sharpen { amount } => ("sharpen", [amount, 0.0, 0.0, 0.0, 0.0]),
        VideoEffectKind::BlackAndWhite => ("black_and_white", [0.0; 5]),
        VideoEffectKind::Vignette { amount } => ("vignette", [amount, 0.0, 0.0, 0.0, 0.0]),
    }
}

fn kind(name: String, values: [f32; 5]) -> Result<VideoEffectKind, PersistenceError> {
    Ok(match name.as_str() {
        "basic_color" => VideoEffectKind::BasicColor {
            exposure: values[0],
            contrast: values[1],
            saturation: values[2],
            temperature: values[3],
            tint: values[4],
        },
        "gaussian_blur" => VideoEffectKind::GaussianBlur { radius: values[0] },
        "sharpen" => VideoEffectKind::Sharpen { amount: values[0] },
        "black_and_white" => VideoEffectKind::BlackAndWhite,
        "vignette" => VideoEffectKind::Vignette { amount: values[0] },
        _ => {
            return Err(PersistenceError::InvalidEnum {
                field: "clip_effect.kind",
                value: name,
            });
        }
    })
}

pub(super) fn write_clip_effects(
    transaction: &Transaction<'_>,
    project: &Project,
) -> Result<(), PersistenceError> {
    for (clip_id, effects) in project.all_clip_effects() {
        for (position, effect) in effects.iter().enumerate() {
            let (name, values) = columns(effect.kind);
            transaction.execute(
                "INSERT INTO clip_effect(clip_id, position, kind, enabled, a, b, c, d, e)
                 VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
                params![
                    clip_id.as_uuid().to_string(),
                    i64::try_from(position).unwrap_or(i64::MAX),
                    name,
                    effect.enabled,
                    f64::from(values[0]),
                    f64::from(values[1]),
                    f64::from(values[2]),
                    f64::from(values[3]),
                    f64::from(values[4])
                ],
            )?;
        }
    }
    Ok(())
}

/// Reads effect stacks in order; domain validation in `Project::restore`
/// rejects effects on a missing or non-video clip and out-of-range values.
pub(super) fn read_clip_effects(
    connection: &Connection,
) -> Result<BTreeMap<ClipId, Vec<VideoEffect>>, PersistenceError> {
    let mut statement = connection.prepare(
        "SELECT clip_id, kind, enabled, a, b, c, d, e FROM clip_effect ORDER BY clip_id, position",
    )?;
    let rows = statement.query_map([], |row| {
        Ok((
            row.get::<_, String>(0)?,
            row.get::<_, String>(1)?,
            row.get::<_, bool>(2)?,
            [
                row.get::<_, f64>(3)?,
                row.get::<_, f64>(4)?,
                row.get::<_, f64>(5)?,
                row.get::<_, f64>(6)?,
                row.get::<_, f64>(7)?,
            ],
        ))
    })?;
    let mut stacks: BTreeMap<ClipId, Vec<VideoEffect>> = BTreeMap::new();
    for row in rows {
        let (raw_clip, name, enabled, values) = row?;
        #[allow(clippy::cast_possible_truncation)]
        let values = values.map(|value| value as f32);
        stacks
            .entry(ClipId::from_uuid(parse_uuid(
                "clip_effect.clip_id",
                &raw_clip,
            )?))
            .or_default()
            .push(VideoEffect {
                enabled,
                kind: kind(name, values)?,
            });
    }
    Ok(stacks)
}
