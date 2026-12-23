//! Schema v60: path mask points keep a feather of their own, and v59
//! projects open with none while their keyframes keep pointing at the same
//! settings.

use super::{load_from_connection, save_to_connection};
use prism_commands::{Command, CommandEngine};
use prism_core::{ClipId, MediaAssetId, SequenceId, TrackId};
use prism_project::{
    AnimatedProperty, KeyframeInterpolation, MaskPoint, MaskShapes, Project, PropertyKeyframe,
    ShapeMode, TrackKind, VideoEffect, VideoEffectKind,
};
use prism_timeline::RationalTime;
use rusqlite::Connection;

type TestResult<T = ()> = Result<T, Box<dyn std::error::Error>>;

#[test]
fn point_feathers_round_trip_and_v59_masks_open_without_any() -> TestResult {
    let point = |x: f32, y: f32, feather: f32| MaskPoint {
        feather,
        ..MaskPoint::corner(x, y)
    };
    let points = [
        point(0.1, 0.1, 0.2),
        point(0.9, 0.1, 0.0),
        point(0.9, 0.9, 0.05),
        point(0.1, 0.9, 0.0),
        point(0.4, 0.4, 0.1),
        point(0.6, 0.4, 0.0),
        point(0.5, 0.6, 0.0),
    ];
    let shapes =
        MaskShapes::new(&[(4, ShapeMode::Add), (3, ShapeMode::Subtract)]).ok_or("two shapes")?;
    let mask = VideoEffectKind::path_mask_with_shapes(&points, shapes, (0.02, 0.0, 0.0))
        .ok_or("a path mask")?;
    assert!(mask.is_valid());
    // The second point's x, keyframed before point feathers existed.
    let keyed = AnimatedProperty::Effect {
        effect: 0,
        setting: 3 + 6,
    };
    let (project, clip_id) = project_with(&mask, keyed)?;
    let mut connection = Connection::open_in_memory()?;
    save_to_connection(&mut connection, &project)?;
    let restored = load_from_connection(&connection)?;
    assert_eq!(
        restored.clip_effects(clip_id),
        project.clip_effects(clip_id)
    );

    // A v59 file has six numbers per point and no point feathers.
    let params: String = connection.query_row(
        "SELECT params FROM clip_effect WHERE kind = 'path_mask'",
        [],
        |row| row.get(0),
    )?;
    let words: Vec<&str> = params.split_whitespace().collect();
    let old = words[..words.len() - points.len()].join(" ");
    connection.execute("UPDATE clip_effect SET params = ?1", [&old])?;
    connection.execute_batch("PRAGMA user_version = 59;")?;
    let migrated = load_from_connection(&connection)?;
    let VideoEffectKind::PathMask {
        points: loaded,
        count,
        shapes: kept,
        ..
    } = migrated.clip_effects(clip_id)[0].kind
    else {
        return Err("not a path mask".into());
    };
    assert_eq!((count, kept), (7, shapes));
    assert!(loaded[..7].iter().all(|point| point.feather <= 0.0));
    assert!((loaded[1].x - 0.9).abs() < 1e-6, "positions are kept");
    assert_eq!(
        migrated
            .clip_keyframes(clip_id)
            .iter()
            .filter(|keyframe| keyframe.property == keyed)
            .count(),
        2,
        "keyframes still name the second point's x"
    );
    let version: u32 = connection.query_row("PRAGMA user_version", [], |row| row.get(0))?;
    assert_eq!(version, crate::STORAGE_SCHEMA_VERSION);
    Ok(())
}

/// A project with one clip carrying `mask`, with `keyed` keyframed twice.
fn project_with(mask: &VideoEffectKind, keyed: AnimatedProperty) -> TestResult<(Project, ClipId)> {
    let mut project = Project::new("Feathers");
    let (media_id, sequence_id, track_id, clip_id) = (
        MediaAssetId::new(),
        SequenceId::new(),
        TrackId::new(),
        ClipId::new(),
    );
    let keyframe = |seconds: i64, value: f32| PropertyKeyframe {
        property: keyed,
        time: RationalTime::from_integer(seconds),
        value,
        interpolation: KeyframeInterpolation::Linear,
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
                effects: vec![VideoEffect::new(*mask)],
            },
        ],
    )?;
    project.set_clip_keyframes(clip_id, vec![keyframe(0, 0.9), keyframe(2, 0.7)]);
    Ok((project, clip_id))
}
