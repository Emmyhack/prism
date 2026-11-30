//! Schema v14 audio mix control storage.

use super::{PersistenceError, load_from_connection, save_to_connection};
use prism_commands::{AudioCommand, Command, CommandEngine};
use prism_core::{ClipId, MediaAssetId, SequenceId, TrackId};
use prism_project::{ClipFades, Project, TrackAudio, TrackKind};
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
    let (project, sequence_id, track_id, clip_id) = mixed_project()?;
    let mut connection = Connection::open_in_memory()?;
    save_to_connection(&mut connection, &project)?;
    let loaded = load_from_connection(&connection)?;
    assert_eq!(loaded.audio(), project.audio());
    assert_eq!(
        loaded.track_audio(track_id),
        TrackAudio {
            gain: 0.7,
            pan: -0.3,
            solo: true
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
    assert_eq!(version, 14);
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
