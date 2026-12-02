//! Ripple delete under track sync-lock.

use super::{ClipRef, Command, CommandEngine, CommandError, Event};
use prism_core::{ClipId, LinkId, MediaAssetId, SequenceId, TrackId};
use prism_project::{Project, TrackKind};
use prism_timeline::RationalTime;

type TestResult = Result<(), Box<dyn std::error::Error>>;

fn s(seconds: i64) -> RationalTime {
    RationalTime::from_integer(seconds)
}

/// Tracks, top to bottom, with `(track, start, end)` clips:
/// - video `V`: A 0-2, B 2-4 (A linked to X)
/// - audio `S1`: X 0-2, Y 2-4
/// - audio `S2`: P 2-4, Q 4-6 (a second speaker, not linked)
/// - audio `M`: whatever `music` places
struct Fixture {
    project: Project,
    sequence_id: SequenceId,
    tracks: [TrackId; 4],
    clips: Vec<ClipId>,
}

const V: usize = 0;
const S1: usize = 1;
const S2: usize = 2;
const M: usize = 3;

fn fixture(music: &[(i64, i64)]) -> Result<Fixture, Box<dyn std::error::Error>> {
    let mut project = Project::new("Sync");
    let (media_id, sequence_id) = (MediaAssetId::new(), SequenceId::new());
    let tracks = [(); 4].map(|()| TrackId::new());
    let mut layout = vec![
        (V, 0, 2),
        (V, 2, 4),
        (S1, 0, 2),
        (S1, 2, 4),
        (S2, 2, 4),
        (S2, 4, 6),
    ];
    layout.extend(music.iter().map(|(start, end)| (M, *start, *end)));
    let clips: Vec<ClipId> = layout.iter().map(|_| ClipId::new()).collect();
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
    for (index, track) in tracks.iter().enumerate() {
        commands.push(Command::CreateTrack {
            sequence_id,
            id: *track,
            kind: if index == V {
                TrackKind::Video
            } else {
                TrackKind::Audio
            },
        });
    }
    for ((track, start, end), id) in layout.iter().zip(&clips) {
        commands.push(Command::InsertClip {
            sequence_id,
            track_id: tracks[*track],
            id: *id,
            media_id,
            timeline_start: s(*start),
            source_start: RationalTime::ZERO,
            source_duration: s(end - start),
        });
    }
    commands.push(Command::LinkClips {
        sequence_id,
        link_id: LinkId::new(),
        clip_ids: vec![clips[0], clips[2]],
    });
    CommandEngine::execute_transaction(&mut project, "Fixture", commands)?;
    Ok(Fixture {
        project,
        sequence_id,
        tracks,
        clips,
    })
}

/// Clip starts on track `track`, in order.
fn starts(fixture: &Fixture, track: usize) -> Vec<RationalTime> {
    fixture.project.sequences[&fixture.sequence_id]
        .tracks
        .iter()
        .find(|candidate| candidate.id == fixture.tracks[track])
        .map(|track| track.clips.iter().map(|clip| clip.timeline_start).collect())
        .unwrap_or_default()
}

fn delete_one(fixture: &Fixture, track: usize, clip: usize) -> Command {
    Command::RippleDelete {
        sequence_id: fixture.sequence_id,
        track_id: fixture.tracks[track],
        clip_id: fixture.clips[clip],
    }
}

#[test]
fn other_sync_locked_tracks_close_the_same_gap() -> TestResult {
    // Music after the deleted range moves with the picture and sound.
    let mut fixture = fixture(&[(3, 5)])?;
    // Second speaker's clips start at the range end, so they move too.
    let command = delete_one(&fixture, V, 0);
    let events = CommandEngine::execute(&mut fixture.project, command)?;
    assert_eq!(
        events,
        vec![Event::ClipRippleDeleted {
            id: fixture.clips[0],
            shifted_count: 2,
        }]
    );
    assert_eq!(starts(&fixture, V), vec![s(0)], "own track");
    assert_eq!(starts(&fixture, S1), vec![s(0)], "linked partner's track");
    assert_eq!(starts(&fixture, S2), vec![s(0), s(2)], "synced track");
    assert_eq!(starts(&fixture, M), vec![s(1)], "synced track");
    Ok(())
}

#[test]
fn a_synced_clip_in_the_range_refuses_until_its_sync_lock_is_off() -> TestResult {
    // Music across the deleted range cannot close up without being cut.
    let mut fixture = fixture(&[(1, 3)])?;
    let revision = fixture.project.revision();
    let command = delete_one(&fixture, V, 0);
    let refused = CommandEngine::execute(&mut fixture.project, command);
    assert_eq!(refused, Err(CommandError::SyncLockedClipInRange));
    assert_eq!(fixture.project.revision(), revision, "nothing changed");

    CommandEngine::execute(
        &mut fixture.project,
        Command::SetTrackSyncLock {
            sequence_id: fixture.sequence_id,
            track_id: fixture.tracks[M],
            sync_locked: false,
        },
    )?;
    let command = delete_one(&fixture, V, 0);
    CommandEngine::execute(&mut fixture.project, command)?;
    assert_eq!(starts(&fixture, V), vec![s(0)]);
    assert_eq!(starts(&fixture, M), vec![s(1)], "not synced, stays");
    Ok(())
}

#[test]
fn both_speakers_cut_together_in_one_step() -> TestResult {
    // The same 2-4 s range on both speakers' tracks, music after it.
    let mut fixture = fixture(&[(6, 8)])?;
    // Deleting one speaker's clip alone would cut through the other's.
    let command = delete_one(&fixture, S1, 3);
    assert_eq!(
        CommandEngine::execute(&mut fixture.project, command),
        Err(CommandError::SyncLockedClipInRange)
    );
    // Cut 2-4 s from both speakers and the picture in one step.
    let clips = [(S1, 3), (S2, 4), (V, 1)]
        .map(|(track, clip)| ClipRef {
            track_id: fixture.tracks[track],
            clip_id: fixture.clips[clip],
        })
        .to_vec();
    let outcome = CommandEngine::execute_transaction(
        &mut fixture.project,
        "Cut both",
        vec![Command::RippleDeleteClips {
            sequence_id: fixture.sequence_id,
            clips,
        }],
    )?;
    assert_eq!(starts(&fixture, V), vec![s(0)]);
    assert_eq!(starts(&fixture, S1), vec![s(0)]);
    assert_eq!(starts(&fixture, S2), vec![s(2)]);
    assert_eq!(starts(&fixture, M), vec![s(4)]);
    outcome.undo.apply(&mut fixture.project)?;
    assert_eq!(starts(&fixture, S2), vec![s(2), s(4)], "one undo");
    Ok(())
}
