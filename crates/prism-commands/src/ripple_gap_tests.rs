//! Ripple delete of a gap under track sync-lock.

use super::{Command, CommandEngine, CommandError, Event};
use prism_core::{ClipId, MediaAssetId, SequenceId, TrackId};
use prism_project::{Project, TrackKind};
use prism_timeline::RationalTime;

type TestResult = Result<(), Box<dyn std::error::Error>>;

fn s(seconds: i64) -> RationalTime {
    RationalTime::from_integer(seconds)
}

/// A video track with clips 0-2 and 5-7 (a gap 2-5) and an audio track with
/// clips 0-1 and 6-8 (a gap 1-6), both sync-locked.
fn fixture() -> Result<(Project, SequenceId, [TrackId; 2]), Box<dyn std::error::Error>> {
    let mut project = Project::new("Gaps");
    let (media_id, sequence_id) = (MediaAssetId::new(), SequenceId::new());
    let tracks = [TrackId::new(), TrackId::new()];
    let mut commands = vec![
        Command::ImportMedia {
            id: media_id,
            source_path: "/media/a.mov".to_owned(),
        },
        Command::CreateSequence {
            id: sequence_id,
            name: "Main".to_owned(),
        },
    ];
    for (track, kind) in tracks.iter().zip([TrackKind::Video, TrackKind::Audio]) {
        commands.push(Command::CreateTrack {
            sequence_id,
            id: *track,
            kind,
        });
    }
    for (track, start, end) in [(0, 0, 2), (0, 5, 7), (1, 0, 1), (1, 6, 8)] {
        commands.push(Command::InsertClip {
            sequence_id,
            track_id: tracks[track],
            id: ClipId::new(),
            media_id,
            timeline_start: s(start),
            source_start: RationalTime::ZERO,
            source_duration: s(end - start),
        });
    }
    CommandEngine::execute_transaction(&mut project, "Fixture", commands)?;
    Ok((project, sequence_id, tracks))
}

fn starts(project: &Project, sequence_id: SequenceId, track: TrackId) -> Vec<RationalTime> {
    project.sequences[&sequence_id]
        .tracks
        .iter()
        .find(|candidate| candidate.id == track)
        .map(|track| track.clips.iter().map(|clip| clip.timeline_start).collect())
        .unwrap_or_default()
}

fn gap(sequence_id: SequenceId, track_id: TrackId, start: i64, end: i64) -> Command {
    Command::RippleDeleteGap {
        sequence_id,
        track_id,
        start: s(start),
        end: s(end),
    }
}

#[test]
fn a_gap_closes_and_sync_locked_tracks_follow() -> TestResult {
    let (mut project, sequence_id, [video, audio]) = fixture()?;
    let revision = project.revision();
    // The audio track is empty from 2 to 5 too, so its clip at 6 moves back
    // with the video.
    let outcome = CommandEngine::execute_transaction(
        &mut project,
        "Ripple Delete",
        vec![gap(sequence_id, video, 2, 5)],
    )?;
    assert_eq!(
        outcome.events,
        vec![Event::GapRippleDeleted {
            track_id: video,
            start: s(2),
            end: s(5),
            shifted_count: 1,
        }]
    );
    assert_eq!(starts(&project, sequence_id, video), [s(0), s(2)]);
    assert_eq!(starts(&project, sequence_id, audio), [s(0), s(3)]);
    assert_eq!(project.revision(), revision + 1);
    Ok(())
}

#[test]
fn a_clip_on_a_sync_locked_track_refuses_and_turning_sync_lock_off_allows_it() -> TestResult {
    let (mut project, sequence_id, [video, audio]) = fixture()?;
    // The audio gap 1-6 runs under the video clip 0-2 and 5-7.
    assert!(matches!(
        CommandEngine::execute_transaction(
            &mut project,
            "Ripple Delete",
            vec![gap(sequence_id, audio, 1, 6)]
        ),
        Err(CommandError::SyncLockedClipInRange)
    ));
    assert_eq!(starts(&project, sequence_id, audio), [s(0), s(6)]);
    CommandEngine::execute_transaction(
        &mut project,
        "Sync",
        vec![
            Command::SetTrackSyncLock {
                sequence_id,
                track_id: video,
                sync_locked: false,
            },
            gap(sequence_id, audio, 1, 6),
        ],
    )?;
    assert_eq!(starts(&project, sequence_id, audio), [s(0), s(1)]);
    assert_eq!(starts(&project, sequence_id, video), [s(0), s(5)]);
    Ok(())
}

#[test]
fn only_empty_ranges_with_something_after_them_close() -> TestResult {
    let (mut project, sequence_id, [video, _]) = fixture()?;
    for (start, end, why) in [
        (1, 3, "a clip is in the range"),
        (7, 9, "nothing follows it on the track"),
        (
            3,
            3,
            "the range must start at or after 0 and end after it starts",
        ),
        (
            -1,
            1,
            "the range must start at or after 0 and end after it starts",
        ),
    ] {
        let result = CommandEngine::execute_transaction(
            &mut project,
            "Ripple Delete",
            vec![gap(sequence_id, video, start, end)],
        );
        assert!(
            matches!(result, Err(CommandError::NotAGap(reason)) if reason == why),
            "{start}-{end}: {result:?}"
        );
    }
    // Part of a gap is a gap too.
    CommandEngine::execute_transaction(
        &mut project,
        "Ripple Delete",
        vec![
            Command::SetTrackSyncLock {
                sequence_id,
                track_id: video,
                sync_locked: false,
            },
            gap(sequence_id, video, 3, 4),
        ],
    )?;
    assert_eq!(starts(&project, sequence_id, video), [s(0), s(4)]);
    // A locked track is refused.
    CommandEngine::execute_transaction(
        &mut project,
        "Lock",
        vec![Command::SetTrackLocked {
            sequence_id,
            track_id: video,
            locked: true,
        }],
    )?;
    assert!(matches!(
        CommandEngine::execute_transaction(
            &mut project,
            "Ripple Delete",
            vec![gap(sequence_id, video, 2, 4)]
        ),
        Err(CommandError::TrackLocked)
    ));
    Ok(())
}
