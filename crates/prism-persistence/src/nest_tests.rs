//! Nested sequences and adjustment layers are stored as ordinary media rows.

use super::{load_from_connection, save_to_connection};
use prism_commands::{Command, CommandEngine};
use prism_core::{ClipId, MediaAssetId, SequenceId, TrackId};
use prism_project::{Project, TrackKind};
use prism_timeline::RationalTime;
use rusqlite::Connection;

#[test]
fn a_nested_sequence_saves_and_reopens() -> Result<(), Box<dyn std::error::Error>> {
    let mut project = Project::new("Nest");
    let (outer, inner, track, nest) = (
        SequenceId::new(),
        SequenceId::new(),
        TrackId::new(),
        MediaAssetId::new(),
    );
    let sequence = |id, name: &str| Command::CreateSequence {
        id,
        name: name.to_owned(),
    };
    CommandEngine::execute_transaction(
        &mut project,
        "Nest",
        vec![
            sequence(inner, "Inner"),
            sequence(outer, "Outer"),
            Command::CreateTrack {
                sequence_id: outer,
                id: track,
                kind: TrackKind::Video,
            },
            Command::NestSequence {
                id: nest,
                sequence_id: inner,
            },
            Command::InsertClip {
                sequence_id: outer,
                track_id: track,
                id: ClipId::new(),
                media_id: nest,
                timeline_start: RationalTime::ZERO,
                source_start: RationalTime::ZERO,
                source_duration: RationalTime::from_integer(2),
            },
        ],
    )?;
    let mut connection = Connection::open_in_memory()?;
    save_to_connection(&mut connection, &project)?;
    let reopened = load_from_connection(&connection)?;
    assert_eq!(reopened.media[&nest].nested_sequence(), Some(inner));
    assert!(reopened.sequence_contains(outer, inner));
    Ok(())
}

#[test]
fn an_adjustment_layer_saves_and_reopens_with_its_effects() -> Result<(), Box<dyn std::error::Error>>
{
    let mut project = Project::new("Adjust");
    let (sequence_id, track, layer, clip) = (
        SequenceId::new(),
        TrackId::new(),
        MediaAssetId::new(),
        ClipId::new(),
    );
    CommandEngine::execute_transaction(
        &mut project,
        "Adjust",
        vec![
            Command::CreateSequence {
                id: sequence_id,
                name: "Main".to_owned(),
            },
            Command::CreateTrack {
                sequence_id,
                id: track,
                kind: TrackKind::Video,
            },
            Command::AddAdjustmentLayer { id: layer },
            Command::InsertClip {
                sequence_id,
                track_id: track,
                id: clip,
                media_id: layer,
                timeline_start: RationalTime::ZERO,
                source_start: RationalTime::ZERO,
                source_duration: RationalTime::from_integer(5),
            },
            Command::SetClipEffects {
                sequence_id,
                track_id: track,
                clip_id: clip,
                effects: vec![prism_project::VideoEffect::new(
                    prism_project::VideoEffectKind::BlackAndWhite,
                )],
            },
        ],
    )?;
    let mut connection = Connection::open_in_memory()?;
    save_to_connection(&mut connection, &project)?;
    let reopened = load_from_connection(&connection)?;
    assert!(reopened.is_adjustment_media(layer));
    assert_eq!(reopened.clip_effects(clip), project.clip_effects(clip));
    Ok(())
}
