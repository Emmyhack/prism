//! Storage for video clip effects (schema v20): one row per effect, in stack
//! order. The first five kinds keep their parameters in the `a` to `e`
//! columns; Colour Wheels and Curves (schema v22) have more, kept in
//! `params` as space-separated numbers.

use super::{PersistenceError, Project, Transaction, parse_uuid};
use prism_core::{ClipId, LutId};
use prism_project::{MaskShapes, ShapeMode, VIDEO_EFFECTS, VideoEffect, VideoEffectKind};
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

/// Adds the `params` column (schema v22), for fresh databases and the v21 to
/// v22 migration alike.
pub(super) const CLIP_EFFECT_PARAMS: &str =
    "ALTER TABLE clip_effect ADD COLUMN params TEXT NOT NULL DEFAULT '';";

/// Adds the `limits_next` column (schema v47): whether a mask limits the
/// next effect instead of cutting the clip. Existing masks cut the clip.
pub(super) const CLIP_EFFECT_LIMITS_NEXT: &str = "ALTER TABLE clip_effect ADD COLUMN \
     limits_next INTEGER NOT NULL DEFAULT 0 CHECK(limits_next IN (0, 1));";

/// The project's LUT files (schema v23); a LUT effect keeps its LUT's ID in
/// `params`.
pub(super) const LUT_TABLE: &str = "CREATE TABLE IF NOT EXISTS lut (
     id TEXT PRIMARY KEY NOT NULL,
     source_path TEXT NOT NULL CHECK(length(source_path) > 0)
 );";

pub(super) fn write_luts(
    transaction: &Transaction<'_>,
    project: &Project,
) -> Result<(), PersistenceError> {
    for (id, path) in project.luts() {
        transaction.execute(
            "INSERT INTO lut(id, source_path) VALUES(?1, ?2)",
            params![id.as_uuid().to_string(), path],
        )?;
    }
    Ok(())
}

pub(super) fn read_luts(
    connection: &Connection,
) -> Result<BTreeMap<LutId, String>, PersistenceError> {
    let mut statement = connection.prepare("SELECT id, source_path FROM lut ORDER BY id")?;
    let rows = statement.query_map([], |row| {
        Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
    })?;
    let mut luts = BTreeMap::new();
    for row in rows {
        let (id, path) = row?;
        luts.insert(LutId::from_uuid(parse_uuid("lut.id", &id)?), path);
    }
    Ok(luts)
}

/// The stored kind name of an effect.
const fn kind_name(kind: &VideoEffectKind) -> &'static str {
    match kind {
        VideoEffectKind::BasicColor { .. } => "basic_color",
        VideoEffectKind::GaussianBlur { .. } => "gaussian_blur",
        VideoEffectKind::Sharpen { .. } => "sharpen",
        VideoEffectKind::BlackAndWhite => "black_and_white",
        VideoEffectKind::Vignette { .. } => "vignette",
        VideoEffectKind::ColorWheels { .. } => "color_wheels",
        VideoEffectKind::Curves { .. } => "curves",
        VideoEffectKind::Lut { .. } => "lut",
        VideoEffectKind::Tone { .. } => "tone",
        VideoEffectKind::ShapedVignette { .. } => "shaped_vignette",
        VideoEffectKind::HueSaturation { .. } => "hue_saturation",
        VideoEffectKind::HslSecondary { .. } => "hsl_secondary",
        VideoEffectKind::ColourMatch { .. } => "colour_match",
        VideoEffectKind::AntiFlicker { .. } => "anti_flicker",
        VideoEffectKind::Mask { .. } => "mask",
        VideoEffectKind::PathMask { .. } => "path_mask",
        VideoEffectKind::Invert { .. } => "invert",
        VideoEffectKind::Posterize { .. } => "posterize",
        VideoEffectKind::Mosaic { .. } => "mosaic",
        VideoEffectKind::DirectionalBlur { .. } => "directional_blur",
        VideoEffectKind::Tint { .. } => "tint",
        VideoEffectKind::Flip { .. } => "flip",
        VideoEffectKind::Crop { .. } => "crop",
        VideoEffectKind::FindEdges => "find_edges",
        VideoEffectKind::Emboss => "emboss",
        VideoEffectKind::LensDistortion { .. } => "lens_distortion",
        VideoEffectKind::Gamma { .. } => "gamma",
        VideoEffectKind::CornerPin { .. } => "corner_pin",
        VideoEffectKind::Vibrance { .. } => "vibrance",
        VideoEffectKind::ChromaticAberration { .. } => "chromatic_aberration",
        VideoEffectKind::RefineEdge { .. } => "refine_edge",
        VideoEffectKind::LumaMask { .. } => "luma_mask",
        VideoEffectKind::ColourMask { .. } => "colour_mask",
        VideoEffectKind::ChromaKey { .. } => "chroma_key",
        VideoEffectKind::Stabilise { .. } => "stabilise",
    }
}

/// The effect named `name` with its stored values: `columns` for the first
/// five kinds, `params` for the rest.
fn kind(name: &str, columns: [f32; 5], params: &str) -> Result<VideoEffectKind, PersistenceError> {
    if name == "lut" {
        // `params` is the LUT's ID, then its intensity; rows saved before
        // intensity existed have only the ID and apply the whole LUT.
        let mut parts = params.split_whitespace();
        let lut = LutId::from_uuid(parse_uuid(
            "clip_effect.params",
            parts.next().unwrap_or_default(),
        )?);
        let intensity = match parts.next() {
            Some(value) => value.parse().map_err(|_| PersistenceError::InvalidEnum {
                field: "clip_effect.params",
                value: params.to_owned(),
            })?,
            None => 1.0,
        };
        return Ok(VideoEffectKind::Lut { lut, intensity });
    }
    if name == "path_mask" {
        // Its number of points varies, so it is not read through a template.
        return path_mask(params).ok_or_else(|| PersistenceError::InvalidEnum {
            field: "clip_effect.params",
            value: params.to_owned(),
        });
    }
    let template = VIDEO_EFFECTS
        .iter()
        .find(|effect| kind_name(effect) == name)
        .ok_or_else(|| PersistenceError::InvalidEnum {
            field: "clip_effect.kind",
            value: name.to_owned(),
        })?;
    let invalid = || PersistenceError::InvalidEnum {
        field: "clip_effect.params",
        value: params.to_owned(),
    };
    let mut values: Vec<f32> = if uses_params(template) {
        params
            .split_whitespace()
            .map(str::parse)
            .collect::<Result<_, _>>()
            .map_err(|_| invalid())?
    } else {
        columns[..template.values().len()].to_vec()
    };
    if matches!(template, VideoEffectKind::ColorWheels { .. }) && values.len() == 6 {
        values.extend([0.0; 3]);
    }
    template.with_values(&values).ok_or_else(invalid)
}

/// The leading word of a path mask's `params` when it has several shapes
/// (schema v37): `shapes=` and each shape's mode and point count, as in
/// `shapes=add:4,subtract:3`. A one-shape mask has no such word.
const SHAPES_WORD: &str = "shapes=";

/// A path mask from its `params`: an optional shapes word, then its values.
fn path_mask(params: &str) -> Option<VideoEffectKind> {
    let mut words = params.split_whitespace().peekable();
    let shapes = match words.peek().and_then(|word| word.strip_prefix(SHAPES_WORD)) {
        Some(list) => {
            words.next();
            let shapes: Vec<(usize, ShapeMode)> = list
                .split(',')
                .map(|shape| {
                    let (mode, size) = shape.split_once(':')?;
                    Some((size.parse().ok()?, ShapeMode::from_name(mode)?))
                })
                .collect::<Option<_>>()?;
            Some(MaskShapes::new(&shapes)?)
        }
        None => None,
    };
    let values: Vec<f32> = words.map(str::parse).collect::<Result<_, _>>().ok()?;
    let single = VideoEffectKind::path_mask_from_values(&values)?;
    match (shapes, single) {
        (
            Some(shapes),
            VideoEffectKind::PathMask {
                points,
                count,
                feather,
                expansion,
                invert,
                ..
            },
        ) => VideoEffectKind::path_mask_with_shapes(
            &points[..usize::from(count)],
            shapes,
            (feather, expansion, invert),
        ),
        (_, single) => Some(single),
    }
}

/// A path mask's shapes word, when it has more than one shape.
fn shapes_word(kind: &VideoEffectKind) -> Option<String> {
    let VideoEffectKind::PathMask { shapes, .. } = kind else {
        return None;
    };
    (shapes.len() > 1).then(|| {
        let list: Vec<String> = shapes
            .shapes()
            .into_iter()
            .map(|(range, mode)| format!("{}:{}", mode.name(), range.len()))
            .collect();
        format!("{SHAPES_WORD}{}", list.join(","))
    })
}

/// Schema v60: path masks saved before points had a feather of their own
/// get a zero feather per point after their points' numbers, the layout
/// [`VideoEffectKind::values`] now has. Rows that do not parse as the old
/// layout are left alone for loading to report.
pub(super) fn add_point_feathers(connection: &Connection) -> Result<(), PersistenceError> {
    let rows: Vec<(i64, String)> = {
        let mut statement =
            connection.prepare("SELECT rowid, params FROM clip_effect WHERE kind = 'path_mask'")?;
        statement
            .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?
            .collect::<Result<_, _>>()?
    };
    for (row, params) in rows {
        let values = params
            .split_whitespace()
            .filter(|word| !word.starts_with(SHAPES_WORD))
            .count();
        let Some(numbers) = values.checked_sub(prism_project::PATH_MASK_SETTINGS) else {
            continue;
        };
        if !numbers.is_multiple_of(prism_project::MASK_POINT_VALUES) {
            continue;
        }
        let feathers = " 0".repeat(numbers / prism_project::MASK_POINT_VALUES);
        connection.execute(
            "UPDATE clip_effect SET params = ?1 WHERE rowid = ?2",
            params![format!("{params}{feathers}"), row],
        )?;
    }
    Ok(())
}

/// Whether a kind keeps its values in `params`.
const fn uses_params(kind: &VideoEffectKind) -> bool {
    matches!(
        kind,
        VideoEffectKind::ColorWheels { .. }
            | VideoEffectKind::Curves { .. }
            | VideoEffectKind::HueSaturation { .. }
            | VideoEffectKind::HslSecondary { .. }
            | VideoEffectKind::ColourMatch { .. }
            | VideoEffectKind::Mask { .. }
            | VideoEffectKind::PathMask { .. }
            | VideoEffectKind::Tint { .. }
            | VideoEffectKind::CornerPin { .. }
            | VideoEffectKind::ColourMask { .. }
            | VideoEffectKind::ChromaKey { .. }
    )
}

pub(super) fn write_clip_effects(
    transaction: &Transaction<'_>,
    project: &Project,
) -> Result<(), PersistenceError> {
    for (clip_id, effects) in project.all_clip_effects() {
        for (position, effect) in effects.iter().enumerate() {
            let all = effect.kind.values();
            let (values, params) = if let VideoEffectKind::Lut { lut, intensity } = effect.kind {
                ([0.0; 5], format!("{} {intensity}", lut.as_uuid()))
            } else if uses_params(&effect.kind) {
                let params: Vec<String> = shapes_word(&effect.kind)
                    .into_iter()
                    .chain(all.iter().map(f32::to_string))
                    .collect();
                ([0.0; 5], params.join(" "))
            } else {
                let mut values = [0.0; 5];
                for (slot, value) in values.iter_mut().zip(&all) {
                    *slot = *value;
                }
                (values, String::new())
            };
            transaction.execute(
                "INSERT INTO clip_effect(clip_id, position, kind, enabled, a, b, c, d, e, params, \
                 limits_next) VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
                params![
                    clip_id.as_uuid().to_string(),
                    i64::try_from(position).unwrap_or(i64::MAX),
                    kind_name(&effect.kind),
                    effect.enabled,
                    f64::from(values[0]),
                    f64::from(values[1]),
                    f64::from(values[2]),
                    f64::from(values[3]),
                    f64::from(values[4]),
                    params,
                    effect.limits_next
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
        "SELECT clip_id, kind, enabled, a, b, c, d, e, params, limits_next FROM clip_effect
         ORDER BY clip_id, position",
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
            row.get::<_, String>(8)?,
            row.get::<_, bool>(9)?,
        ))
    })?;
    let mut stacks: BTreeMap<ClipId, Vec<VideoEffect>> = BTreeMap::new();
    for row in rows {
        let (raw_clip, name, enabled, values, params, limits_next) = row?;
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
                kind: kind(&name, values, &params)?,
                limits_next,
            });
    }
    Ok(stacks)
}

#[cfg(test)]
mod tests {
    use super::kind;
    use prism_project::VideoEffectKind;

    /// Every catalogued effect (but the LUT, which names a file, and the
    /// path mask, stored by its own rules) reads back as it was written.
    #[test]
    fn every_effect_round_trips() -> Result<(), Box<dyn std::error::Error>> {
        for effect in prism_project::VIDEO_EFFECTS.iter().filter(|effect| {
            !matches!(
                effect,
                VideoEffectKind::Lut { .. } | VideoEffectKind::PathMask { .. }
            )
        }) {
            let values = effect.values();
            let (columns, params) = if super::uses_params(effect) {
                let params: Vec<String> = values.iter().map(f32::to_string).collect();
                ([0.0; 5], params.join(" "))
            } else {
                let mut columns = [0.0; 5];
                columns[..values.len()].copy_from_slice(&values);
                (columns, String::new())
            };
            assert!(
                values.len() <= 5 || super::uses_params(effect),
                "{effect:?}"
            );
            assert_eq!(kind(super::kind_name(effect), columns, &params)?, *effect);
        }
        Ok(())
    }

    #[test]
    fn a_mask_is_stored_in_params_and_read_back() -> Result<(), Box<dyn std::error::Error>> {
        let mask = VideoEffectKind::Mask {
            center_x: 0.3,
            center_y: 0.6,
            width: 1.25,
            height: 0.4,
            roundness: 0.2,
            feather: 0.35,
            invert: 1.0,
        };
        assert!(super::uses_params(&mask));
        assert_eq!(super::kind_name(&mask), "mask");
        let params: Vec<String> = mask.values().iter().map(f32::to_string).collect();
        assert_eq!(kind("mask", [0.0; 5], &params.join(" "))?, mask);
        assert!(kind("mask", [0.0; 5], "0.5 0.5").is_err(), "too few values");
        Ok(())
    }

    #[test]
    fn a_path_mask_keeps_its_points() -> Result<(), Box<dyn std::error::Error>> {
        let triangle = [
            prism_project::MaskPoint::corner(0.1, 0.1),
            prism_project::MaskPoint {
                out_x: 0.2,
                ..prism_project::MaskPoint::corner(0.9, 0.2)
            },
            prism_project::MaskPoint::corner(0.5, 0.9),
        ];
        let mask = VideoEffectKind::path_mask(&triangle, 0.05, 0.0, 0.0).ok_or("no path mask")?;
        assert!(super::uses_params(&mask));
        assert_eq!(super::kind_name(&mask), "path_mask");
        let params: Vec<String> = mask.values().iter().map(f32::to_string).collect();
        assert_eq!(kind("path_mask", [0.0; 5], &params.join(" "))?, mask);
        assert!(
            kind("path_mask", [0.0; 5], "0.05 0 0 0.1 0.1").is_err(),
            "half a point"
        );
        Ok(())
    }

    #[test]
    fn a_path_mask_keeps_its_shapes() -> Result<(), Box<dyn std::error::Error>> {
        use prism_project::{MaskPoint, MaskShapes, ShapeMode};
        let points: Vec<MaskPoint> = [(0.1, 0.1), (0.9, 0.1), (0.9, 0.9), (0.1, 0.9)]
            .into_iter()
            .chain([(0.4, 0.4), (0.6, 0.4), (0.5, 0.6)])
            .map(|(x, y)| MaskPoint::corner(x, y))
            .collect();
        let shapes =
            MaskShapes::new(&[(4, ShapeMode::Add), (3, ShapeMode::Subtract)]).ok_or("no shapes")?;
        let mask = VideoEffectKind::path_mask_with_shapes(&points, shapes, (0.02, 0.0, 0.0))
            .ok_or("no path mask")?;
        let word = super::shapes_word(&mask).ok_or("no shapes word")?;
        assert_eq!(word, "shapes=add:4,subtract:3");
        let values: Vec<String> = mask.values().iter().map(f32::to_string).collect();
        let params = format!("{word} {}", values.join(" "));
        assert_eq!(kind("path_mask", [0.0; 5], &params)?, mask);
        // One shape writes no word, as before shapes existed.
        let single = VideoEffectKind::path_mask(&points, 0.02, 0.0, 0.0).ok_or("no path")?;
        assert_eq!(super::shapes_word(&single), None);
        // Shapes that do not fit the points, or an unknown mode, are refused.
        let wrong = format!("shapes=add:4,subtract:4 {}", values.join(" "));
        assert!(kind("path_mask", [0.0; 5], &wrong).is_err());
        let unknown = format!("shapes=add:4,xor:3 {}", values.join(" "));
        assert!(kind("path_mask", [0.0; 5], &unknown).is_err());
        Ok(())
    }
}
