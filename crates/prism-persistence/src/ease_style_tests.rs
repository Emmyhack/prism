//! Custom keyframe eases (schema v39) and title styles (v40) survive a save
//! and load, and a v38 project opens with built-in eases and plain titles.

use prism_commands::{Command, CommandEngine};
use prism_core::{ClipId, MediaAssetId, SequenceId, TitleId, TrackId};
use prism_project::{
    AnimatedProperty, BezierEase, KeyframeInterpolation, Project, RgbaColor, Title, TitleAlignment,
    TitleFontWeight, TitleShadow, TitleStyle, TrackKind, VideoEffect, VideoEffectKind,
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
        "DROP TABLE clip_keyframe_ease; DROP TABLE title_style; PRAGMA user_version = 38;",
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
