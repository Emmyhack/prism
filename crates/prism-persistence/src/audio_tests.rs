//! Schema v14 audio mix control storage, v15 clip speed, v16 sync-lock, v17
//! clip markers, v18 frame holds, v19 captions and v20 video effects.

use super::{PersistenceError, load_from_connection, save_to_connection};
use prism_commands::{AudioCommand, Command, CommandEngine};
use prism_core::{ClipId, MediaAssetId, SequenceId, TrackId};
use prism_project::{
    ClipFades, MarkerColor, Project, TrackAudio, TrackKind, VideoEffect, VideoEffectKind,
};
use prism_timeline::RationalTime;
use rusqlite::Connection;

type TestResult<T = ()> = Result<T, Box<dyn std::error::Error>>;

/// One audio track with one 4 s clip, plus gain, pan, solo, fades and
/// master gain set through commands.
fn mixed_project() -> TestResult<(Project, SequenceId, TrackId, ClipId)> {
    let mut project = Project::new("Mixed");
    let media_id = MediaAssetId::new();
    let sequence_id = SequenceId::new();
    let track_id = TrackId::new();
    let clip_id = ClipId::new();
    let audio = |command| Command::Audio(command);
    CommandEngine::execute_transaction(
        &mut project,
        "Mix",
        vec![
            Command::ImportMedia {
                id: media_id,
                source_path: "/media/voice.wav".to_owned(),
            },
            Command::CreateSequence {
                id: sequence_id,
                name: "Main".to_owned(),
            },
            Command::CreateTrack {
                sequence_id,
                id: track_id,
                kind: TrackKind::Audio,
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
            audio(AudioCommand::SetTrackGain {
                sequence_id,
                track_id,
                gain: 0.7,
            }),
            audio(AudioCommand::SetTrackPan {
                sequence_id,
                track_id,
                pan: -0.3,
            }),
            audio(AudioCommand::SetTrackSolo {
                sequence_id,
                track_id,
                solo: true,
            }),
            audio(AudioCommand::SetClipFades {
                sequence_id,
                track_id,
                clip_id,
                fade_in: RationalTime::new(1, 3)?,
                fade_out: RationalTime::new(3, 2)?,
            }),
            audio(AudioCommand::SetMasterGain {
                sequence_id,
                gain: 1.25,
            }),
        ],
    )?;
    Ok((project, sequence_id, track_id, clip_id))
}

#[test]
fn round_trips_every_audio_control_exactly() -> TestResult {
    let (mut project, sequence_id, track_id, clip_id) = mixed_project()?;
    CommandEngine::execute(
        &mut project,
        Command::Audio(AudioCommand::SetTrackEffects {
            sequence_id,
            track_id,
            stereo_width: 1.5,
            invert_polarity: true,
        }),
    )?;
    CommandEngine::execute(
        &mut project,
        Command::Audio(AudioCommand::SetTrackLimiter {
            sequence_id,
            track_id,
            ceiling_db: Some(-6.0),
        }),
    )?;
    let ducking = prism_project::Ducking {
        depth_db: 18.0,
        threshold_db: -45.0,
        fade_ms: 400.0,
    };
    CommandEngine::execute(
        &mut project,
        Command::Audio(AudioCommand::SetTrackDucking {
            sequence_id,
            track_id,
            voice: false,
            ducking: Some(ducking),
        }),
    )?;
    let mut connection = Connection::open_in_memory()?;
    save_to_connection(&mut connection, &project)?;
    let loaded = load_from_connection(&connection)?;
    assert_eq!(loaded.audio(), project.audio());
    assert_eq!(
        loaded.track_audio(track_id),
        TrackAudio {
            gain: 0.7,
            pan: -0.3,
            solo: true,
            stereo_width: 1.5,
            invert_polarity: true,
            limiter_db: Some(-6.0),
            voice: false,
            ducking: Some(ducking),
        }
    );
    assert_eq!(
        loaded.clip_fades(clip_id),
        ClipFades {
            fade_in: RationalTime::new(1, 3)?,
            fade_out: RationalTime::new(3, 2)?,
        }
    );
    assert!((loaded.master_gain(sequence_id) - 1.25).abs() < f32::EPSILON);
    Ok(())
}

#[test]
fn migrates_v37_track_audio_without_ducking() -> TestResult {
    let (project, _, id, _) = mixed_project()?;
    let mut connection = Connection::open_in_memory()?;
    save_to_connection(&mut connection, &project)?;
    connection.execute_batch(
        "ALTER TABLE track_audio DROP COLUMN voice;
         ALTER TABLE track_audio DROP COLUMN duck_depth_db;
         ALTER TABLE track_audio DROP COLUMN duck_threshold_db;
         ALTER TABLE track_audio DROP COLUMN duck_fade_ms;
         PRAGMA user_version = 37;",
    )?;
    let loaded = load_from_connection(&connection)?;
    assert_eq!(loaded.track_audio(id), project.track_audio(id));
    assert_eq!(loaded.track_audio(id).ducking, None);
    Ok(())
}

#[test]
fn rejects_incomplete_stored_ducking() -> TestResult {
    let (project, _, _, _) = mixed_project()?;
    let mut connection = Connection::open_in_memory()?;
    save_to_connection(&mut connection, &project)?;
    connection.execute_batch("UPDATE track_audio SET duck_depth_db = 12.0;")?;
    assert!(load_from_connection(&connection).is_err());
    Ok(())
}

#[test]
fn migrates_v25_track_audio_with_limiter_bypassed() -> TestResult {
    let (project, _, id, _) = mixed_project()?;
    let mut connection = Connection::open_in_memory()?;
    save_to_connection(&mut connection, &project)?;
    connection.execute_batch(
        "ALTER TABLE track_audio DROP COLUMN limiter_db; PRAGMA user_version = 25;",
    )?;
    let loaded = load_from_connection(&connection)?;
    assert_eq!(loaded.track_audio(id), project.track_audio(id));
    Ok(())
}

#[test]
fn migrates_v24_track_audio_to_neutral_effects() -> TestResult {
    let (project, _, id, _) = mixed_project()?;
    let mut connection = Connection::open_in_memory()?;
    save_to_connection(&mut connection, &project)?;
    connection.execute_batch(
        "ALTER TABLE track_audio DROP COLUMN stereo_width;
         ALTER TABLE track_audio DROP COLUMN invert_polarity;
         PRAGMA user_version = 24;",
    )?;
    let loaded = load_from_connection(&connection)?;
    assert_eq!(loaded.track_audio(id), project.track_audio(id));
    Ok(())
}

#[test]
fn migrates_v13_project_to_neutral_audio_controls() -> TestResult {
    let (project, _, _, _) = mixed_project()?;
    let mut connection = Connection::open_in_memory()?;
    save_to_connection(&mut connection, &project)?;
    // Recreate the v13 layout: no audio tables, earlier storage version.
    connection.execute_batch(
        "DROP TABLE track_audio; DROP TABLE clip_fade; DROP TABLE sequence_audio;
         PRAGMA user_version = 13;",
    )?;
    let migrated = load_from_connection(&connection)?;
    let version: u32 = connection.query_row("PRAGMA user_version", [], |row| row.get(0))?;
    assert_eq!(version, crate::STORAGE_SCHEMA_VERSION);
    assert_eq!(migrated.audio(), &prism_project::ProjectAudio::default());
    Ok(())
}

#[test]
fn rejects_stored_out_of_range_gain() -> TestResult {
    let (project, _, track_id, _) = mixed_project()?;
    let mut connection = Connection::open_in_memory()?;
    save_to_connection(&mut connection, &project)?;
    connection.execute(
        "UPDATE track_audio SET gain = 9.0 WHERE track_id = ?1",
        [track_id.as_uuid().to_string()],
    )?;
    let error = load_from_connection(&connection)
        .err()
        .ok_or("an out-of-range gain must not load")?;
    assert!(
        matches!(error, PersistenceError::Project(_)),
        "unexpected error: {error}"
    );
    Ok(())
}

#[test]
fn clip_speed_round_trips_and_v14_projects_play_at_normal_speed() -> TestResult {
    let (mut project, _, _, clip_id) = mixed_project()?;
    let clip = project
        .sequences
        .values_mut()
        .flat_map(|sequence| &mut sequence.tracks)
        .flat_map(|track| &mut track.clips)
        .find(|clip| clip.id == clip_id)
        .ok_or("missing clip")?;
    clip.speed = RationalTime::new(1, 2)?;
    let mut connection = Connection::open_in_memory()?;
    save_to_connection(&mut connection, &project)?;
    let speed_of = |project: &Project| {
        project
            .sequences
            .values()
            .flat_map(|sequence| &sequence.tracks)
            .flat_map(|track| &track.clips)
            .find(|clip| clip.id == clip_id)
            .map(|clip| clip.speed)
    };
    assert_eq!(
        speed_of(&load_from_connection(&connection)?),
        Some(RationalTime::new(1, 2)?)
    );
    // Recreate the v14 layout: no speed columns.
    connection.execute_batch(
        "ALTER TABLE clip DROP COLUMN speed_value; ALTER TABLE clip DROP COLUMN speed_scale;
         PRAGMA user_version = 14;",
    )?;
    let migrated = load_from_connection(&connection)?;
    let version: u32 = connection.query_row("PRAGMA user_version", [], |row| row.get(0))?;
    assert_eq!(version, crate::STORAGE_SCHEMA_VERSION);
    assert_eq!(speed_of(&migrated), Some(prism_project::NORMAL_SPEED));
    Ok(())
}

#[test]
fn sync_lock_round_trips_and_v15_projects_keep_every_track_locked() -> TestResult {
    let (mut project, _, track_id, _) = mixed_project()?;
    project.set_sync_locked(track_id, false);
    let mut connection = Connection::open_in_memory()?;
    save_to_connection(&mut connection, &project)?;
    assert!(!load_from_connection(&connection)?.is_sync_locked(track_id));
    // Recreate the v15 layout: no sync-lock table.
    connection.execute_batch("DROP TABLE track_sync_off; PRAGMA user_version = 15;")?;
    let migrated = load_from_connection(&connection)?;
    let version: u32 = connection.query_row("PRAGMA user_version", [], |row| row.get(0))?;
    assert_eq!(version, crate::STORAGE_SCHEMA_VERSION);
    assert!(migrated.is_sync_locked(track_id));
    Ok(())
}

#[test]
fn clip_markers_round_trip_and_v16_projects_open_without_any() -> TestResult {
    let (mut project, _, _, _) = mixed_project()?;
    let media_id = *project.media.keys().next().ok_or("media")?;
    let id = prism_core::MarkerId::new();
    project.insert_source_marker(prism_project::SourceMarker {
        id,
        media_id,
        time: RationalTime::new(3, 2)?,
        label: "Laugh".to_owned(),
    });
    let mut connection = Connection::open_in_memory()?;
    save_to_connection(&mut connection, &project)?;
    let loaded = load_from_connection(&connection)?;
    let marker = loaded.source_marker(id).ok_or("marker")?;
    assert_eq!(
        (marker.media_id, marker.time, marker.label.as_str()),
        (media_id, RationalTime::new(3, 2)?, "Laugh")
    );
    // Recreate the v16 layout: no clip marker table.
    connection.execute_batch("DROP TABLE source_marker; PRAGMA user_version = 16;")?;
    let migrated = load_from_connection(&connection)?;
    let version: u32 = connection.query_row("PRAGMA user_version", [], |row| row.get(0))?;
    assert_eq!(version, crate::STORAGE_SCHEMA_VERSION);
    assert!(migrated.source_markers().is_empty());
    Ok(())
}

#[test]
fn frame_holds_round_trip_and_v17_projects_open_without_any() -> TestResult {
    let mut project = Project::new("Holds");
    let (media_id, sequence_id, track_id, clip_id) = (
        MediaAssetId::new(),
        SequenceId::new(),
        TrackId::new(),
        ClipId::new(),
    );
    prism_commands::CommandEngine::execute_transaction(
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
                kind: prism_project::TrackKind::Video,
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
            Command::SetClipHold {
                sequence_id,
                track_id,
                clip_id,
                hold: Some(RationalTime::new(3, 2)?),
            },
        ],
    )?;
    let mut connection = Connection::open_in_memory()?;
    save_to_connection(&mut connection, &project)?;
    assert_eq!(
        load_from_connection(&connection)?.clip_hold(clip_id),
        Some(RationalTime::new(3, 2)?)
    );
    // Recreate the v17 layout: no hold table.
    connection.execute_batch("DROP TABLE clip_hold; PRAGMA user_version = 17;")?;
    let migrated = load_from_connection(&connection)?;
    let version: u32 = connection.query_row("PRAGMA user_version", [], |row| row.get(0))?;
    assert_eq!(version, crate::STORAGE_SCHEMA_VERSION);
    assert_eq!(migrated.clip_hold(clip_id), None);
    Ok(())
}

#[test]
fn captions_round_trip_and_v18_projects_open_without_any() -> TestResult {
    let (mut project, sequence_id, _, _) = mixed_project()?;
    let captions = vec![
        prism_project::Caption {
            id: prism_core::CaptionId::new(),
            start: RationalTime::ZERO,
            duration: RationalTime::new(3, 2)?,
            text: "Hello\nthere".to_owned(),
            words: Vec::new(),
            style: None,
        },
        prism_project::Caption {
            id: prism_core::CaptionId::new(),
            start: RationalTime::from_integer(2),
            duration: RationalTime::from_integer(1),
            text: "Again now".to_owned(),
            words: vec![
                prism_project::CaptionWord {
                    offset: RationalTime::ZERO,
                    duration: RationalTime::new(1, 4)?,
                    text: "Again".to_owned(),
                },
                prism_project::CaptionWord {
                    offset: RationalTime::new(1, 2)?,
                    duration: RationalTime::new(1, 3)?,
                    text: "now".to_owned(),
                },
            ],
            style: None,
        },
    ];
    project.set_captions(sequence_id, captions.clone());
    let mut connection = Connection::open_in_memory()?;
    save_to_connection(&mut connection, &project)?;
    assert_eq!(
        load_from_connection(&connection)?.captions(sequence_id),
        captions.as_slice()
    );
    // A v48 project has no word timing; it opens with none.
    connection.execute_batch("DROP TABLE caption_word; PRAGMA user_version = 48;")?;
    let migrated = load_from_connection(&connection)?;
    assert!(migrated.captions(sequence_id)[1].words.is_empty());
    assert_eq!(migrated.captions(sequence_id)[1].text, "Again now");
    // Recreate the v18 layout: no caption table.
    connection.execute_batch("DROP TABLE caption; PRAGMA user_version = 18;")?;
    let migrated = load_from_connection(&connection)?;
    let version: u32 = connection.query_row("PRAGMA user_version", [], |row| row.get(0))?;
    assert_eq!(version, crate::STORAGE_SCHEMA_VERSION);
    assert!(migrated.captions(sequence_id).is_empty());
    Ok(())
}

/// A Colour Match effect with uneven gains and offsets.
fn colour_match_effect() -> VideoEffect {
    VideoEffect::new(VideoEffectKind::ColourMatch {
        gain: [1.25, 0.5, 2.0],
        offset: [0.125, -0.25, 0.0],
    })
}

/// A Hue/Saturation effect with two changed ranges.
fn hue_saturation_effect() -> VideoEffect {
    VideoEffect::new(VideoEffectKind::HueSaturation {
        ranges: [
            prism_project::HueRange {
                hue: -20.5,
                saturation: -0.75,
                luminance: 0.125,
            },
            prism_project::HueRange::NEUTRAL,
            prism_project::HueRange::NEUTRAL,
            prism_project::HueRange::NEUTRAL,
            prism_project::HueRange {
                hue: 45.0,
                saturation: 0.5,
                luminance: -0.25,
            },
            prism_project::HueRange::NEUTRAL,
        ],
    })
}

#[test]
fn clip_effects_round_trip_and_v19_projects_open_without_any() -> TestResult {
    let effects = vec![
        VideoEffect::new(VideoEffectKind::BasicColor {
            exposure: 0.5,
            contrast: -0.25,
            saturation: 0.75,
            temperature: -1.0,
            tint: 0.125,
        }),
        VideoEffect {
            enabled: false,
            kind: VideoEffectKind::GaussianBlur { radius: 12.5 },
            limits_next: false,
        },
        VideoEffect::new(VideoEffectKind::Sharpen { amount: 2.0 }),
        VideoEffect::new(VideoEffectKind::BlackAndWhite),
        VideoEffect::new(VideoEffectKind::Vignette { amount: 0.25 }),
        VideoEffect::new(VideoEffectKind::ColorWheels {
            wheels: [
                prism_project::ColorWheel {
                    hue: 210.5,
                    amount: 0.3,
                    lightness: -0.25,
                },
                prism_project::ColorWheel::NEUTRAL,
                prism_project::ColorWheel {
                    hue: 33.0,
                    amount: 0.125,
                    lightness: 0.0,
                },
            ],
        }),
        hue_saturation_effect(),
        colour_match_effect(),
        VideoEffect::new(VideoEffectKind::Curves {
            curves: [
                [0.0, 0.2, 0.5, 0.8, 1.0],
                prism_project::IDENTITY_CURVE,
                [0.05, 0.25, 0.55, 0.75, 0.95],
                prism_project::IDENTITY_CURVE,
            ],
        }),
    ];
    let mut project = Project::new("Effects");
    let (media_id, sequence_id, track_id, clip_id) = (
        MediaAssetId::new(),
        SequenceId::new(),
        TrackId::new(),
        ClipId::new(),
    );
    prism_commands::CommandEngine::execute_transaction(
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
                kind: prism_project::TrackKind::Video,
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
                effects: effects.clone(),
            },
        ],
    )?;
    let mut connection = Connection::open_in_memory()?;
    check_lut_round_trip(&mut connection, &mut project, clip_id, &effects)?;
    // Recreate the v21 layout (no params column) with the first five kinds,
    // which keep their values in the a to e columns.
    project.set_clip_effects(clip_id, effects[..5].to_vec());
    save_to_connection(&mut connection, &project)?;
    connection
        .execute_batch("ALTER TABLE clip_effect DROP COLUMN params; PRAGMA user_version = 21;")?;
    assert_eq!(
        load_from_connection(&connection)?.clip_effects(clip_id),
        &effects[..5]
    );
    // Recreate the v19 layout: no effect table.
    connection.execute_batch("DROP TABLE clip_effect; PRAGMA user_version = 19;")?;
    let migrated = load_from_connection(&connection)?;
    let version: u32 = connection.query_row("PRAGMA user_version", [], |row| row.get(0))?;
    assert_eq!(version, crate::STORAGE_SCHEMA_VERSION);
    assert!(migrated.clip_effects(clip_id).is_empty());
    Ok(())
}

fn check_lut_round_trip(
    connection: &mut Connection,
    project: &mut Project,
    clip_id: ClipId,
    effects: &[prism_project::VideoEffect],
) -> TestResult {
    use prism_project::{VideoEffect, VideoEffectKind};
    let lut = prism_core::LutId::new();
    let mut with_lut = effects.to_vec();
    with_lut.push(VideoEffect::new(VideoEffectKind::Lut {
        lut,
        intensity: 0.4,
    }));
    project.set_lut_path(lut, "/looks/film.cube".to_owned());
    project.set_clip_effects(clip_id, with_lut.clone());
    project.validate()?;
    save_to_connection(connection, project)?;
    let loaded = load_from_connection(connection)?;
    assert_eq!(loaded.clip_effects(clip_id), with_lut.as_slice());
    assert_eq!(loaded.lut_path(lut), Some("/looks/film.cube"));
    // A row saved before intensity existed holds only the LUT's ID: it reads
    // as the whole LUT.
    connection.execute(
        "UPDATE clip_effect SET params = ?1 WHERE kind = 'lut'",
        [lut.as_uuid().to_string()],
    )?;
    let legacy = load_from_connection(connection)?;
    assert!(matches!(
        legacy.clip_effects(clip_id).last().map(|effect| effect.kind),
        Some(VideoEffectKind::Lut { intensity, .. }) if (intensity - 1.0).abs() < f32::EPSILON
    ));
    // Recreate the v22 layout: no LUT table.
    project.set_clip_effects(clip_id, effects.to_vec());
    save_to_connection(connection, project)?;
    connection.execute_batch("DROP TABLE lut; PRAGMA user_version = 22;")?;
    let migrated = load_from_connection(connection)?;
    assert_eq!(migrated.clip_effects(clip_id), effects);
    assert!(migrated.luts().is_empty());
    Ok(())
}

#[test]
fn marker_colours_round_trip_and_v20_projects_open_amber() -> TestResult {
    let (mut project, sequence_id, _, _) = mixed_project()?;
    let media_id = *project.media.keys().next().ok_or("media")?;
    let (sequence_marker, clip_marker, gone) = (
        prism_core::MarkerId::new(),
        prism_core::MarkerId::new(),
        prism_core::MarkerId::new(),
    );
    project
        .sequences
        .get_mut(&sequence_id)
        .ok_or("sequence")?
        .markers
        .push(prism_project::Marker {
            id: sequence_marker,
            time: RationalTime::ZERO,
            label: "Intro".to_owned(),
        });
    project.insert_source_marker(prism_project::SourceMarker {
        id: clip_marker,
        media_id,
        time: RationalTime::ZERO,
        label: "Laugh".to_owned(),
    });
    project.set_marker_color(sequence_marker, MarkerColor::Green);
    project.set_marker_color(clip_marker, MarkerColor::Blue);
    let duration = RationalTime::new(3, 2)?;
    project.set_marker_duration(sequence_marker, duration);
    project.set_marker_duration(clip_marker, duration);
    project.set_marker_comment(sequence_marker, "Opening note".to_owned());
    project.set_marker_comment(clip_marker, "Use the quieter take".to_owned());
    // A colour left behind by a deleted marker is not saved.
    project.set_marker_color(gone, MarkerColor::Red);
    let mut connection = Connection::open_in_memory()?;
    save_to_connection(&mut connection, &project)?;
    let rows: u32 =
        connection.query_row("SELECT COUNT(*) FROM marker_color", [], |row| row.get(0))?;
    assert_eq!(rows, 2);
    let loaded = load_from_connection(&connection)?;
    assert_eq!(loaded.marker_color(sequence_marker), MarkerColor::Green);
    assert_eq!(loaded.marker_color(clip_marker), MarkerColor::Blue);
    assert_eq!(loaded.marker_duration(sequence_marker), duration);
    assert_eq!(loaded.marker_duration(clip_marker), duration);
    assert_eq!(loaded.marker_comment(sequence_marker), "Opening note");
    assert_eq!(loaded.marker_comment(clip_marker), "Use the quieter take");
    connection.execute_batch("DROP TABLE marker_comment; PRAGMA user_version = 31;")?;
    let migrated = load_from_connection(&connection)?;
    assert_eq!(migrated.marker_comment(sequence_marker), "");
    assert_eq!(migrated.marker_duration(sequence_marker), duration);
    // Recreate the v30 layout: no marker durations; markers are points.
    connection.execute_batch("DROP TABLE marker_duration; PRAGMA user_version = 30;")?;
    let migrated = load_from_connection(&connection)?;
    assert_eq!(
        migrated.marker_duration(sequence_marker),
        RationalTime::ZERO
    );
    let version: u32 = connection.query_row("PRAGMA user_version", [], |row| row.get(0))?;
    assert_eq!(version, super::STORAGE_SCHEMA_VERSION);
    // Recreate the v20 layout: point markers with the default colour.
    connection.execute_batch(
        "DROP TABLE marker_duration; DROP TABLE marker_color; PRAGMA user_version = 20;",
    )?;
    let migrated = load_from_connection(&connection)?;
    let version: u32 = connection.query_row("PRAGMA user_version", [], |row| row.get(0))?;
    assert_eq!(version, crate::STORAGE_SCHEMA_VERSION);
    assert_eq!(migrated.marker_color(sequence_marker), MarkerColor::Amber);
    assert!(migrated.marker_colors().is_empty());
    assert_eq!(
        migrated.marker_duration(sequence_marker),
        RationalTime::ZERO
    );
    Ok(())
}

#[test]
fn v29_colour_wheel_rows_read_with_neutral_brightness() -> TestResult {
    use prism_project::{ColorWheel, VideoEffect, VideoEffectKind};
    let mut project = Project::new("Wheels");
    let (media_id, sequence_id, track_id, clip_id) = (
        MediaAssetId::new(),
        SequenceId::new(),
        TrackId::new(),
        ClipId::new(),
    );
    let push = |hue, amount| ColorWheel {
        hue,
        amount,
        ..ColorWheel::NEUTRAL
    };
    let wheels = VideoEffectKind::ColorWheels {
        wheels: [push(240.0, 0.25), ColorWheel::NEUTRAL, push(30.0, 0.5)],
    };
    prism_commands::CommandEngine::execute_transaction(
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
                source_duration: RationalTime::from_integer(2),
            },
            Command::SetClipEffects {
                sequence_id,
                track_id,
                clip_id,
                effects: vec![VideoEffect::new(wheels)],
            },
        ],
    )?;
    let mut connection = Connection::open_in_memory()?;
    save_to_connection(&mut connection, &project)?;
    // Before v30 a wheels row held six values: hue and amount per wheel.
    connection.execute_batch(
        "UPDATE clip_effect SET params = '240 0.25 0 0 30 0.5' WHERE kind = 'color_wheels';
         PRAGMA user_version = 29;",
    )?;
    let migrated = load_from_connection(&connection)?;
    assert_eq!(migrated.clip_effects(clip_id), [VideoEffect::new(wheels)]);
    Ok(())
}

/// Two adjacent clips of one source on a new `kind` track, joined by a
/// 1 s centred transition of `transition`.
fn joined(kind: TrackKind, transition: prism_project::TransitionKind) -> TestResult<Project> {
    let mut project = Project::new("Joined");
    let (media_id, sequence_id, track_id) =
        (MediaAssetId::new(), SequenceId::new(), TrackId::new());
    let (outgoing, incoming) = (ClipId::new(), ClipId::new());
    let s = RationalTime::from_integer;
    let insert = |id, start: i64| Command::InsertClip {
        sequence_id,
        track_id,
        id,
        media_id,
        timeline_start: s(start),
        source_start: s(start + 1),
        source_duration: s(2),
    };
    CommandEngine::execute_transaction(
        &mut project,
        "Build",
        vec![
            Command::ImportMedia {
                id: media_id,
                source_path: "/media/voice.wav".to_owned(),
            },
            Command::CreateSequence {
                id: sequence_id,
                name: "Main".to_owned(),
            },
            Command::CreateTrack {
                sequence_id,
                id: track_id,
                kind,
            },
            insert(outgoing, 0),
            insert(incoming, 2),
            Command::AddTransition {
                sequence_id,
                id: prism_core::TransitionId::new(),
                outgoing_clip: outgoing,
                incoming_clip: incoming,
                duration: s(1),
                alignment: prism_project::TransitionAlignment::Centered,
                kind: transition,
            },
        ],
    )?;
    Ok(project)
}

fn kinds(project: &Project) -> Vec<prism_project::TransitionKind> {
    project
        .sequences
        .values()
        .flat_map(|sequence| sequence.transitions.iter().map(|t| t.kind))
        .collect()
}

/// Rewrites the saved transition table to allow only `kinds` and marks the
/// file as `version`, as an older Prism would have written it.
fn downgrade_transitions(connection: &Connection, kinds: &str, version: u32) -> TestResult {
    let sql: String = connection.query_row(
        "SELECT sql FROM sqlite_master WHERE name = 'transition'",
        [],
        |row| row.get(0),
    )?;
    let current = "'dissolve', 'dip_to_black', 'dip_to_white', 'wipe', 'push', 'slide', 'constant_power', 'constant_gain', 'exponential_fade'";
    let old = sql.replace(current, kinds);
    assert_ne!(old, sql, "{sql}");
    let create = old
        .replacen("CREATE TABLE \"transition\"", "CREATE TABLE transition", 1)
        .replacen(
            "CREATE TABLE transition_rebuilt",
            "CREATE TABLE transition",
            1,
        );
    connection.execute_batch(&format!(
        "ALTER TABLE transition RENAME TO transition_old;
         {create};
         INSERT INTO transition SELECT * FROM transition_old;
         DROP TABLE transition_old;
         PRAGMA user_version = {version};"
    ))?;
    Ok(())
}

#[test]
fn audio_crossfades_round_trip_and_v44_dissolves_migrate() -> TestResult {
    use prism_project::TransitionKind;
    for kind in TransitionKind::AUDIO {
        let mut connection = Connection::open_in_memory()?;
        let project = joined(TrackKind::Audio, kind)?;
        save_to_connection(&mut connection, &project)?;
        assert_eq!(kinds(&load_from_connection(&connection)?), vec![kind]);
    }
    // A version 44 file only allowed dissolves; migrating keeps them and
    // then accepts crossfades.
    let mut connection = Connection::open_in_memory()?;
    save_to_connection(
        &mut connection,
        &joined(TrackKind::Video, TransitionKind::Dissolve)?,
    )?;
    downgrade_transitions(&connection, "'dissolve'", 44)?;
    let migrated = load_from_connection(&connection)?;
    assert_eq!(kinds(&migrated), vec![TransitionKind::Dissolve]);
    save_to_connection(
        &mut connection,
        &joined(TrackKind::Audio, TransitionKind::ExponentialFade)?,
    )?;
    assert_eq!(
        kinds(&load_from_connection(&connection)?),
        vec![TransitionKind::ExponentialFade]
    );
    Ok(())
}

#[test]
fn dips_round_trip_and_v55_transitions_migrate() -> TestResult {
    use prism_project::TransitionKind;
    for kind in TransitionKind::VIDEO {
        let mut connection = Connection::open_in_memory()?;
        save_to_connection(&mut connection, &joined(TrackKind::Video, kind)?)?;
        assert_eq!(kinds(&load_from_connection(&connection)?), vec![kind]);
    }
    // A version 55 file allowed dissolves and crossfades only; migrating
    // keeps its transitions and then accepts dips.
    let mut connection = Connection::open_in_memory()?;
    save_to_connection(
        &mut connection,
        &joined(TrackKind::Video, TransitionKind::Dissolve)?,
    )?;
    downgrade_transitions(
        &connection,
        "'dissolve', 'constant_power', 'constant_gain', 'exponential_fade'",
        55,
    )?;
    assert_eq!(
        kinds(&load_from_connection(&connection)?),
        vec![TransitionKind::Dissolve]
    );
    let version: u32 = connection.query_row("PRAGMA user_version", [], |row| row.get(0))?;
    assert_eq!(version, crate::STORAGE_SCHEMA_VERSION);
    save_to_connection(
        &mut connection,
        &joined(TrackKind::Video, TransitionKind::DipToWhite)?,
    )?;
    assert_eq!(
        kinds(&load_from_connection(&connection)?),
        vec![TransitionKind::DipToWhite]
    );
    Ok(())
}
