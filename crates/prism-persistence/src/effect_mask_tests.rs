//! Masks that limit an effect (schema v47) survive a save and load, and a
//! v46 project's masks cut the clip as before.

use prism_commands::{Command, CommandEngine};
use prism_core::{ClipId, MediaAssetId, SequenceId, TrackId};
use prism_project::{Project, TrackKind, VIDEO_EFFECTS, VideoEffect, VideoEffectKind};
use prism_timeline::RationalTime;
use rusqlite::Connection;

type TestResult<T = ()> = Result<T, Box<dyn std::error::Error>>;

fn project(stack: Vec<VideoEffect>) -> TestResult<(Project, ClipId)> {
    let mut project = Project::new("Effect masks");
    let (media_id, sequence_id, track_id, clip_id) = (
        MediaAssetId::new(),
        SequenceId::new(),
        TrackId::new(),
        ClipId::new(),
    );
    CommandEngine::execute_transaction(
        &mut project,
        "Setup",
        vec![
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
                source_duration: RationalTime::from_integer(2),
            },
            Command::SetClipEffects {
                sequence_id,
                track_id,
                clip_id,
                effects: stack,
            },
        ],
    )?;
    Ok((project, clip_id))
}

#[test]
fn limiting_masks_round_trip_and_v46_masks_cut_the_clip() -> TestResult {
    let mask = VIDEO_EFFECTS
        .iter()
        .copied()
        .find(|kind| matches!(kind, VideoEffectKind::Mask { .. }))
        .ok_or("no Mask")?;
    let stack = vec![
        VideoEffect {
            limits_next: true,
            ..VideoEffect::new(mask)
        },
        VideoEffect::new(VideoEffectKind::BlackAndWhite),
        VideoEffect::new(mask),
    ];
    let (project, clip_id) = project(stack.clone())?;
    let mut connection = Connection::open_in_memory()?;
    crate::save_to_connection(&mut connection, &project)?;
    let restored = crate::load_from_connection(&connection)?;
    assert_eq!(restored.clip_effects(clip_id), stack.as_slice());

    // A v46 project has no column: every mask cuts the clip.
    connection.execute_batch(
        "ALTER TABLE clip_effect DROP COLUMN limits_next; PRAGMA user_version = 46;",
    )?;
    let migrated = crate::load_from_connection(&connection)?;
    assert!(
        migrated
            .clip_effects(clip_id)
            .iter()
            .all(|effect| !effect.limits_next)
    );
    assert_eq!(migrated.clip_effects(clip_id).len(), 3);
    let version: u32 = connection.query_row("PRAGMA user_version", [], |row| row.get(0))?;
    assert_eq!(version, crate::STORAGE_SCHEMA_VERSION);
    Ok(())
}
