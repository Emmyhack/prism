//! Custom keyframe eases (schema v39) and title styles (v40) survive a save
//! and load, and a v38 project opens with built-in eases and plain titles.
//! Shapes in titles (v46) round trip too, and a v45 project has none.
//! Title animation, line shapes and shape opacity (v58) round trip, and a
//! v57 project opens with still titles and opaque shapes.

use prism_commands::{Command, CommandEngine};
use prism_core::{ClipId, MediaAssetId, SequenceId, TitleId, TrackId};
use prism_project::{
    AnimatedProperty, BezierEase, KeyframeInterpolation, Project, RgbaColor, Title, TitleAlignment,
    TitleFontWeight, TitleShadow, TitleShape, TitleShapeKind, TitleStroke, TitleStyle, TrackKind,
    VideoEffect, VideoEffectKind,
};
use prism_timeline::RationalTime;
use rusqlite::Connection;

type TestResult<T = ()> = Result<T, Box<dyn std::error::Error>>;

/// The project, its clip, its two titles and the ease every keyframe has.
type Fixture = (Project, ClipId, [TitleId; 2], BezierEase);

fn title(id: TitleId) -> Title {
    Title {
        id,
        text: "Styled".to_owned(),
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
        duration: RationalTime::from_integer(2),
    }
}

fn style() -> TitleStyle {
    TitleStyle {
        italic: true,
        all_caps: true,
        underline: true,
        tracking: 0.125,
        leading: 1.5,
        offset: [0.25, -0.125],
        shadow: Some(TitleShadow {
            color: RgbaColor {
                red: 0.5,
                green: 0.25,
                blue: 1.0,
                alpha: 0.75,
            },
            distance: 8.0,
            angle: 135.0,
            softness: 3.0,
        }),
        shapes: Vec::new(),
        animation: prism_project::TitleAnimation::NONE,
        // Title keyframes (#714), each ease a stored one.
        keyframes: vec![
            prism_project::TitleKeyframe {
                property: prism_project::TitleProperty::PositionY,
                time: RationalTime::new(1, 2).unwrap_or(RationalTime::ZERO),
                value: -0.125,
                interpolation: prism_project::KeyframeInterpolation::Hold,
            },
            prism_project::TitleKeyframe {
                property: prism_project::TitleProperty::Scale,
                time: RationalTime::ZERO,
                value: 1.0,
                interpolation: prism_project::KeyframeInterpolation::EaseOut,
            },
            prism_project::TitleKeyframe {
                property: prism_project::TitleProperty::Scale,
                time: RationalTime::from_integer(1),
                value: 1.5,
                interpolation: prism_project::KeyframeInterpolation::Linear,
            },
        ],
    }
}

/// A clip whose opacity and blur keyframes all have a custom ease, and
/// two titles of which the first is styled.
fn project() -> TestResult<Fixture> {
    let mut project = Project::new("Ease and style");
    let (media_id, sequence_id, track_id, clip_id) = (
        MediaAssetId::new(),
        SequenceId::new(),
        TrackId::new(),
        ClipId::new(),
    );
    let (styled, plain) = (TitleId::new(), TitleId::new());
    let ease = BezierEase::new(600, 100, 300, 900).ok_or("invalid ease")?;
    let blur = AnimatedProperty::Effect {
        effect: 0,
        setting: 0,
    };
    let mut commands = vec![
        Command::ImportMedia {
            id: media_id,
            source_path: "clip.mov".to_owned(),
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
            effects: vec![VideoEffect::new(VideoEffectKind::GaussianBlur {
                radius: 4.0,
            })],
        },
    ];
    for (property, time, value) in [
        (AnimatedProperty::Opacity, 0, 1.0),
        (AnimatedProperty::Opacity, 2, 0.0),
        (blur, 1, 2.0),
        (blur, 3, 8.0),
    ] {
        commands.push(Command::SetClipKeyframe {
            sequence_id,
            track_id,
            clip_id,
            property,
            time: RationalTime::from_integer(time),
            value,
            interpolation: KeyframeInterpolation::Bezier(ease),
        });
    }
    for id in [styled, plain] {
        commands.push(Command::AddTitle {
            sequence_id,
            title: title(id),
        });
    }
    commands.push(Command::SetTitleStyle {
        sequence_id,
        title_id: styled,
        style: style(),
    });
    CommandEngine::execute_transaction(&mut project, "Ease and style", commands)?;
    Ok((project, clip_id, [styled, plain], ease))
}

#[test]
fn eases_and_title_styles_round_trip_and_migrate_from_v38() -> TestResult {
    let (project, clip_id, [styled, plain], ease) = project()?;
    let mut connection = Connection::open_in_memory()?;
    crate::save_to_connection(&mut connection, &project)?;
    let restored = crate::load_from_connection(&connection)?;
    assert_eq!(
        restored.clip_keyframes(clip_id),
        project.clip_keyframes(clip_id)
    );
    assert!(
        restored
            .clip_keyframes(clip_id)
            .iter()
            .all(|key| key.interpolation == KeyframeInterpolation::Bezier(ease))
    );
    assert_eq!(restored.title_style(styled), style());
    assert_eq!(restored.title_style(plain), TitleStyle::DEFAULT);
    assert_eq!(restored.title_styles().len(), 1);

    // A v38 project: no ease or style tables. Keyframes keep the built-in
    // ease they were stored with, and titles are plain.
    connection.execute_batch(
        "DROP TABLE clip_keyframe_ease; DROP TABLE title_style; DROP TABLE title_keyframe; \
         PRAGMA user_version = 38;",
    )?;
    let migrated = crate::load_from_connection(&connection)?;
    assert!(
        migrated
            .clip_keyframes(clip_id)
            .iter()
            .all(|key| key.interpolation == KeyframeInterpolation::EaseInOut)
    );
    assert!(migrated.title_styles().is_empty());
    let version: u32 = connection.query_row("PRAGMA user_version", [], |row| row.get(0))?;
    assert_eq!(version, crate::STORAGE_SCHEMA_VERSION);
    Ok(())
}

#[test]
fn title_shapes_round_trip_in_order_and_v45_projects_have_none() -> TestResult {
    let (mut project, _, [styled, plain], _) = project()?;
    let sequence_id = project
        .sequences
        .keys()
        .next()
        .copied()
        .ok_or("no sequence")?;
    let outline = TitleShape {
        kind: TitleShapeKind::Ellipse,
        center: [0.25, 0.75],
        size: [0.5, 0.125],
        rotation: -30.0,
        corner_radius: 0.0,
        fill: None,
        stroke: Some(TitleStroke {
            color: RgbaColor {
                red: 1.0,
                green: 0.5,
                blue: 0.0,
                alpha: 0.75,
            },
            width: 6.0,
        }),
        opacity: 1.0,
        sides: 0,
        gradient: None,
    };
    let rounded = TitleShape {
        corner_radius: 0.25,
        ..TitleShape::BAR
    };
    let mut with_shapes = style();
    with_shapes.shapes = vec![rounded, outline];
    let shapes_only = TitleStyle {
        shapes: vec![outline],
        ..TitleStyle::DEFAULT
    };
    CommandEngine::execute_transaction(
        &mut project,
        "Shapes",
        vec![
            Command::SetTitleStyle {
                sequence_id,
                title_id: styled,
                style: with_shapes.clone(),
            },
            Command::SetTitleStyle {
                sequence_id,
                title_id: plain,
                style: shapes_only.clone(),
            },
        ],
    )?;
    let mut connection = Connection::open_in_memory()?;
    crate::save_to_connection(&mut connection, &project)?;
    let restored = crate::load_from_connection(&connection)?;
    assert_eq!(restored.title_style(styled), with_shapes);
    assert_eq!(restored.title_style(plain), shapes_only);

    // Saving again replaces the rows rather than adding to them.
    crate::save_to_connection(&mut connection, &restored)?;
    let again = crate::load_from_connection(&connection)?;
    assert_eq!(again.title_style(styled).shapes.len(), 2);

    // A v45 project: no shape table, so titles keep their styles and have
    // no shapes.
    connection.execute_batch("DROP TABLE title_shape; PRAGMA user_version = 45;")?;
    let migrated = crate::load_from_connection(&connection)?;
    assert_eq!(migrated.title_style(styled), style());
    assert_eq!(migrated.title_style(plain), TitleStyle::DEFAULT);
    let version: u32 = connection.query_row("PRAGMA user_version", [], |row| row.get(0))?;
    assert_eq!(version, crate::STORAGE_SCHEMA_VERSION);
    Ok(())
}

/// Turns a saved project back into v76: no polygons, sides or gradients,
/// and every title with text.
const TO_V76: &str = "PRAGMA foreign_keys = OFF;
     DELETE FROM title_shape WHERE kind = 'polygon';
     UPDATE title SET text = 'Back' WHERE text = '';
     CREATE TABLE title_shape_v76 (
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
     );
     INSERT INTO title_shape_v76 SELECT title_id, 0, kind, center_x, center_y, width,
         height, rotation, corner_radius, fill_red, fill_green, fill_blue, fill_alpha,
         stroke_red, stroke_green, stroke_blue, stroke_alpha, stroke_width, opacity
         FROM title_shape;
     DROP TABLE title_shape;
     ALTER TABLE title_shape_v76 RENAME TO title_shape;
     PRAGMA foreign_keys = ON;
     PRAGMA user_version = 76;";

/// Polygons, gradients and a shape graphic with no text (#721) survive a
/// save, and a v76 file (no polygons, sides or gradients) opens with its
/// shapes as they were.
#[test]
fn polygons_gradients_and_shape_graphics_round_trip_and_v76_opens() -> TestResult {
    let (mut project, _, [styled, plain], _) = project()?;
    let sequence_id = project
        .sequences
        .keys()
        .next()
        .copied()
        .ok_or("no sequence")?;
    let hexagon = TitleShape {
        kind: TitleShapeKind::Polygon,
        sides: 6,
        gradient: Some(prism_project::TitleGradient {
            color: RgbaColor {
                red: 0.0,
                green: 0.25,
                blue: 1.0,
                alpha: 0.5,
            },
            angle: 0.0,
            radial: true,
        }),
        ..TitleShape::BAR
    };
    let across = TitleShape {
        gradient: Some(prism_project::TitleGradient {
            color: RgbaColor {
                red: 0.0,
                green: 0.0,
                blue: 0.0,
                alpha: 1.0,
            },
            angle: -45.0,
            radial: false,
        }),
        ..TitleShape::BAR
    };
    let graphic = TitleStyle {
        shapes: vec![hexagon, across],
        ..TitleStyle::DEFAULT
    };
    let mut blank = project.sequences[&sequence_id]
        .titles
        .iter()
        .find(|title| title.id == plain)
        .cloned()
        .ok_or("no title")?;
    blank.text.clear();
    CommandEngine::execute_transaction(
        &mut project,
        "Shape graphic",
        vec![
            Command::UpdateTitle {
                sequence_id,
                title: blank,
            },
            Command::SetTitleStyle {
                sequence_id,
                title_id: plain,
                style: graphic.clone(),
            },
        ],
    )?;
    let mut connection = Connection::open_in_memory()?;
    crate::save_to_connection(&mut connection, &project)?;
    let restored = crate::load_from_connection(&connection)?;
    assert_eq!(restored.title_style(plain), graphic);
    assert!(
        restored.sequences[&sequence_id]
            .titles
            .iter()
            .any(|title| title.id == plain && title.text.is_empty())
    );
    assert_eq!(restored.title_style(styled), style());

    // A v76 file: the old table, without polygons, sides or gradients.
    connection.execute_batch(TO_V76)?;
    let migrated = crate::load_from_connection(&connection)?;
    assert_eq!(
        migrated.title_style(plain).shapes,
        vec![TitleShape::BAR],
        "the bar keeps its place and loses only its gradient"
    );
    let version: u32 = connection.query_row("PRAGMA user_version", [], |row| row.get(0))?;
    assert_eq!(version, crate::STORAGE_SCHEMA_VERSION);
    Ok(())
}

/// Turns a saved project back into v57: shapes without lines or opacity,
/// and no animations.
const TO_V57: &str = "PRAGMA foreign_keys = OFF;
         DELETE FROM title_shape WHERE kind = 'line';
         CREATE TABLE title_shape_v57 (
             title_id TEXT NOT NULL REFERENCES title(id) ON DELETE CASCADE,
             position INTEGER NOT NULL CHECK(position >= 0),
             kind TEXT NOT NULL CHECK(kind IN ('rectangle', 'ellipse')),
             center_x REAL NOT NULL, center_y REAL NOT NULL,
             width REAL NOT NULL, height REAL NOT NULL,
             rotation REAL NOT NULL,
             corner_radius REAL NOT NULL,
             fill_red REAL, fill_green REAL, fill_blue REAL, fill_alpha REAL,
             stroke_red REAL, stroke_green REAL, stroke_blue REAL, stroke_alpha REAL,
             stroke_width REAL,
             PRIMARY KEY(title_id, position)
         );
         INSERT INTO title_shape_v57 SELECT title_id, position, kind, center_x, center_y, width,
             height, rotation, corner_radius, fill_red, fill_green, fill_blue, fill_alpha,
             stroke_red, stroke_green, stroke_blue, stroke_alpha, stroke_width FROM title_shape;
         DROP TABLE title_shape;
         ALTER TABLE title_shape_v57 RENAME TO title_shape;
         DROP TABLE title_animation;
         PRAGMA foreign_keys = ON;
         PRAGMA user_version = 57;";

#[test]
fn title_animations_lines_and_opacity_round_trip_and_v57_projects_open_still() -> TestResult {
    use prism_project::{
        TitleAnimation, TitleEase, TitleEdge, TitleMotion, TitleMove, TitleMoveKind,
        TitleRevealUnit,
    };
    let (mut project, _, [styled, plain], _) = project()?;
    let sequence_id = project
        .sequences
        .keys()
        .next()
        .copied()
        .ok_or("no sequence")?;
    let line = TitleShape {
        kind: TitleShapeKind::Line,
        fill: None,
        stroke: Some(TitleStroke {
            color: RgbaColor {
                red: 1.0,
                green: 1.0,
                blue: 1.0,
                alpha: 1.0,
            },
            width: 4.0,
        }),
        opacity: 0.5,
        ..TitleShape::BAR
    };
    let animation = TitleAnimation {
        entrance: Some(TitleMove {
            kind: TitleMoveKind::Slide(TitleEdge::Bottom),
            duration: RationalTime::new(3, 4)?,
            ease: TitleEase::EaseOut,
        }),
        exit: Some(TitleMove {
            kind: TitleMoveKind::Typewriter(TitleRevealUnit::Word),
            duration: RationalTime::new(1_001, 1_000)?,
            ease: TitleEase::Linear,
        }),
        motion: TitleMotion::Crawl,
    };
    let mut moving = style();
    moving.shapes = vec![TitleShape::BAR, line];
    moving.animation = animation;
    let rolling = TitleAnimation {
        motion: TitleMotion::Roll,
        ..TitleAnimation::NONE
    };
    CommandEngine::execute_transaction(
        &mut project,
        "Animate",
        vec![
            Command::SetTitleStyle {
                sequence_id,
                title_id: styled,
                style: moving.clone(),
            },
            // Animating a plain title gives it a style of its own.
            Command::SetTitleAnimation {
                sequence_id,
                title_id: plain,
                animation: rolling,
            },
        ],
    )?;
    let mut connection = Connection::open_in_memory()?;
    crate::save_to_connection(&mut connection, &project)?;
    let restored = crate::load_from_connection(&connection)?;
    assert_eq!(restored.title_style(styled), moving);
    assert_eq!(restored.title_style(plain).animation, rolling);
    crate::save_to_connection(&mut connection, &restored)?;
    assert_eq!(
        crate::load_from_connection(&connection)?.title_style(styled),
        moving
    );

    // A v57 project: shapes without lines or opacity, and no animations.
    connection.execute_batch(TO_V57)?;
    let migrated = crate::load_from_connection(&connection)?;
    let mut still = style();
    still.shapes = vec![TitleShape::BAR];
    assert_eq!(migrated.title_style(styled), still);
    assert_eq!(migrated.title_style(plain), TitleStyle::DEFAULT);
    let version: u32 = connection.query_row("PRAGMA user_version", [], |row| row.get(0))?;
    assert_eq!(version, crate::STORAGE_SCHEMA_VERSION);
    // The rebuilt table takes lines again.
    crate::save_to_connection(&mut connection, &restored)?;
    assert_eq!(
        crate::load_from_connection(&connection)?.title_style(styled),
        moving
    );
    Ok(())
}
