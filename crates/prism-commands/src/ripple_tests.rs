//! Ripple trim under the approved Task 7 ripple rule.

use super::{ClipEdge, Command, CommandEngine, CommandError, Event};
use prism_core::{ClipId, LinkId, MarkerId, MediaAssetId, SequenceId, TitleId, TrackId};
use prism_project::{Project, RgbaColor, Title, TitleAlignment, TitleFontWeight, TrackKind};
use prism_timeline::RationalTime;

/// Tracks, top to bottom:
/// - video `v`:  A 0-2, B 2-4
/// - audio `a`:  X 0-2 (linked to A), Y 2-4 (linked to B)
/// - audio `w`:  W 1-3 (straddles 2 s), Z 3-5
/// - audio `l`:  L 4-6 (track locked)
///
/// Marker at 3 s; title at 2-3 s.
struct Fixture {
    project: Project,
    sequence_id: SequenceId,
    tracks: [TrackId; 4],
    clips: [ClipId; 7],
}

const A: usize = 0;
const B: usize = 1;
const X: usize = 2;
const Y: usize = 3;
const W: usize = 4;
const Z: usize = 5;
const L: usize = 6;

fn s(seconds: i64) -> RationalTime {
    RationalTime::from_integer(seconds)
}

fn name_title() -> Title {
    Title {
        id: TitleId::new(),
        text: "Name".to_owned(),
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
        start: s(2),
        duration: s(1),
    }
}

fn fixture() -> Result<Fixture, Box<dyn std::error::Error>> {
    let mut project = Project::new("Ripple");
    let media_id = MediaAssetId::new();
    let sequence_id = SequenceId::new();
    let tracks = [
        TrackId::new(),
        TrackId::new(),
        TrackId::new(),
        TrackId::new(),
    ];
    let clips = [(); 7].map(|()| ClipId::new());
    let layout = [
        (A, 0, 0),
        (B, 0, 2),
        (X, 1, 0),
        (Y, 1, 2),
        (W, 2, 1),
        (Z, 2, 3),
        (L, 3, 4),
    ];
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
    for (index, track_id) in tracks.iter().enumerate() {
        commands.push(Command::CreateTrack {
            sequence_id,
            id: *track_id,
            kind: if index == 0 {
                TrackKind::Video
            } else {
                TrackKind::Audio
            },
        });
    }
    for (clip, track, start) in layout {
        commands.push(Command::InsertClip {
            sequence_id,
            track_id: tracks[track],
            id: clips[clip],
            media_id,
            timeline_start: s(start),
            source_start: s(1),
            source_duration: s(2),
        });
    }
    commands.extend([
        Command::LinkClips {
            sequence_id,
            link_id: LinkId::new(),
            clip_ids: vec![clips[A], clips[X]],
        },
        Command::LinkClips {
            sequence_id,
            link_id: LinkId::new(),
            clip_ids: vec![clips[B], clips[Y]],
        },
        Command::AddMarker {
            sequence_id,
            id: MarkerId::new(),
            time: s(3),
            label: "Beat".to_owned(),
        },
        Command::AddTitle {
            sequence_id,
            title: name_title(),
        },
        Command::SetTrackLocked {
            sequence_id,
            track_id: tracks[3],
            locked: true,
        },
    ]);
    CommandEngine::execute_transaction(&mut project, "Fixture", commands)?;
    Ok(Fixture {
        project,
        sequence_id,
        tracks,
        clips,
    })
}

/// (timeline start, source start, duration) of one fixture clip.
fn clip(fixture: &Fixture, index: usize) -> Option<(RationalTime, RationalTime, RationalTime)> {
    fixture.project.sequences[&fixture.sequence_id]
        .tracks
        .iter()
        .flat_map(|track| &track.clips)
        .find(|clip| clip.id == fixture.clips[index])
        .map(|clip| (clip.timeline_start, clip.source_start, clip.source_duration))
}

fn ripple(
    fixture: &Fixture,
    index: usize,
    track: usize,
    edge: ClipEdge,
    delta: RationalTime,
) -> Command {
    Command::RippleTrim {
        sequence_id: fixture.sequence_id,
        track_id: fixture.tracks[track],
        clip_id: fixture.clips[index],
        edge,
        delta,
    }
}

#[test]
fn extending_an_end_ripples_unlocked_tracks_markers_and_titles()
-> Result<(), Box<dyn std::error::Error>> {
    let mut fixture = fixture()?;
    let command = ripple(&fixture, A, 0, ClipEdge::End, s(1));
    let events = CommandEngine::execute(&mut fixture.project, command)?;
    assert_eq!(
        events,
        vec![Event::ClipRippleTrimmed {
            id: fixture.clips[A],
            shift: s(1)
        }]
    );
    assert_eq!(clip(&fixture, A), Some((s(0), s(1), s(3))));
    assert_eq!(
        clip(&fixture, X),
        Some((s(0), s(1), s(3))),
        "linked partner shares the end"
    );
    assert_eq!(clip(&fixture, B).map(|c| c.0), Some(s(3)));
    assert_eq!(clip(&fixture, Y).map(|c| c.0), Some(s(3)));
    assert_eq!(
        clip(&fixture, W).map(|c| c.0),
        Some(s(1)),
        "straddling clip stays"
    );
    assert_eq!(clip(&fixture, Z).map(|c| c.0), Some(s(4)));
    assert_eq!(
        clip(&fixture, L).map(|c| c.0),
        Some(s(4)),
        "locked track never shifts"
    );
    let sequence = &fixture.project.sequences[&fixture.sequence_id];
    assert_eq!(sequence.markers[0].time, s(4));
    assert_eq!(sequence.titles[0].start, s(3));
    Ok(())
}

#[test]
fn head_ripple_trim_keeps_start_and_pulls_later_material() -> Result<(), Box<dyn std::error::Error>>
{
    let mut fixture = fixture()?;
    let half = RationalTime::new(1, 2)?;
    let command = ripple(&fixture, B, 0, ClipEdge::Start, half);
    CommandEngine::execute(&mut fixture.project, command)?;
    let three_halves = RationalTime::new(3, 2)?;
    // B keeps its 2 s start; half a second of source is trimmed from its head.
    assert_eq!(clip(&fixture, B), Some((s(2), three_halves, three_halves)));
    assert_eq!(clip(&fixture, Y), Some((s(2), three_halves, three_halves)));
    // Nothing unlocked starts at or after B's old end (4 s); L is locked.
    assert_eq!(clip(&fixture, Z).map(|c| c.0), Some(s(3)));
    assert_eq!(clip(&fixture, L).map(|c| c.0), Some(s(4)));
    Ok(())
}

#[test]
fn rejects_overlap_locked_partner_and_zero_delta_without_mutation()
-> Result<(), Box<dyn std::error::Error>> {
    let mut fixture = fixture()?;
    let revision = fixture.project.revision();
    // Shortening A pulls Z (3 s) to 2 s, into straddling W (1-3 s).
    let shorten = ripple(&fixture, A, 0, ClipEdge::End, s(-1));
    assert_eq!(
        CommandEngine::execute(&mut fixture.project, shorten),
        Err(CommandError::ClipOverlap)
    );
    let zero = ripple(&fixture, A, 0, ClipEdge::End, RationalTime::ZERO);
    assert_eq!(
        CommandEngine::execute(&mut fixture.project, zero),
        Err(CommandError::InvalidTime {
            field: "delta",
            constraint: "non-zero"
        })
    );
    assert_eq!(fixture.project.revision(), revision);
    assert_eq!(clip(&fixture, Z).map(|c| c.0), Some(s(3)));

    CommandEngine::execute(
        &mut fixture.project,
        Command::SetTrackLocked {
            sequence_id: fixture.sequence_id,
            track_id: fixture.tracks[1],
            locked: true,
        },
    )?;
    let extend = ripple(&fixture, A, 0, ClipEdge::End, s(1));
    assert_eq!(
        CommandEngine::execute(&mut fixture.project, extend),
        Err(CommandError::TrackLocked)
    );
    Ok(())
}

fn sync_off(fixture: &mut Fixture, track: usize) -> Result<(), Box<dyn std::error::Error>> {
    CommandEngine::execute(
        &mut fixture.project,
        Command::SetTrackSyncLock {
            sequence_id: fixture.sequence_id,
            track_id: fixture.tracks[track],
            sync_locked: false,
        },
    )?;
    Ok(())
}

#[test]
fn a_track_with_sync_lock_off_stays_put_unless_it_is_edited()
-> Result<(), Box<dyn std::error::Error>> {
    // Track `w` is not edited: with sync-lock off its later clip stays.
    let mut unsynced = fixture()?;
    sync_off(&mut unsynced, 2)?;
    let command = ripple(&unsynced, A, 0, ClipEdge::End, s(1));
    CommandEngine::execute(&mut unsynced.project, command)?;
    assert_eq!(clip(&unsynced, B).map(|c| c.0), Some(s(3)));
    assert_eq!(clip(&unsynced, Y).map(|c| c.0), Some(s(3)));
    assert_eq!(clip(&unsynced, Z).map(|c| c.0), Some(s(3)), "not synced");

    // The edited track (and its linked partner's) shifts even with it off.
    let mut edited = fixture()?;
    sync_off(&mut edited, 0)?;
    sync_off(&mut edited, 1)?;
    let command = ripple(&edited, A, 0, ClipEdge::End, s(1));
    CommandEngine::execute(&mut edited.project, command)?;
    assert_eq!(clip(&edited, B).map(|c| c.0), Some(s(3)), "own track");
    assert_eq!(clip(&edited, Y).map(|c| c.0), Some(s(3)), "partner track");
    assert_eq!(clip(&edited, Z).map(|c| c.0), Some(s(4)), "still synced");
    Ok(())
}

fn ripple_many(
    fixture: &Fixture,
    clips: &[(usize, usize)],
    edge: ClipEdge,
    delta: RationalTime,
) -> Command {
    Command::RippleTrimClips {
        sequence_id: fixture.sequence_id,
        clips: clips
            .iter()
            .map(|&(index, track)| super::ClipRef {
                track_id: fixture.tracks[track],
                clip_id: fixture.clips[index],
            })
            .collect(),
        edge,
        delta,
    }
}

#[test]
fn trimming_several_tracks_ripples_later_material_once() -> Result<(), Box<dyn std::error::Error>> {
    // A ends at 2 s on the video track, W at 3 s on another audio track;
    // both tails grow a second, and everything from 2 s on moves once.
    let mut fixture = fixture()?;
    let command = ripple_many(&fixture, &[(A, 0), (W, 2)], ClipEdge::End, s(1));
    let events = CommandEngine::execute(&mut fixture.project, command)?;
    assert_eq!(
        events,
        vec![Event::ClipRippleTrimmed {
            id: fixture.clips[A],
            shift: s(1)
        }]
    );
    assert_eq!(clip(&fixture, A), Some((s(0), s(1), s(3))));
    assert_eq!(clip(&fixture, X), Some((s(0), s(1), s(3))), "A's partner");
    assert_eq!(clip(&fixture, W), Some((s(1), s(1), s(3))));
    assert_eq!(clip(&fixture, B).map(|c| c.0), Some(s(3)));
    assert_eq!(clip(&fixture, Y).map(|c| c.0), Some(s(3)));
    assert_eq!(clip(&fixture, Z).map(|c| c.0), Some(s(4)), "shifted once");
    assert_eq!(clip(&fixture, L).map(|c| c.0), Some(s(4)), "locked");

    // Two separate ripples would have moved Z twice.
    let mut separate = self::fixture()?;
    let commands = vec![
        ripple(&separate, A, 0, ClipEdge::End, s(1)),
        ripple(&separate, W, 2, ClipEdge::End, s(1)),
    ];
    CommandEngine::execute_transaction(&mut separate.project, "Two", commands)?;
    assert_eq!(clip(&separate, Z).map(|c| c.0), Some(s(5)));
    Ok(())
}

#[test]
fn a_partner_named_twice_is_trimmed_once() -> Result<(), Box<dyn std::error::Error>> {
    let mut fixture = fixture()?;
    let command = ripple_many(&fixture, &[(B, 0), (Y, 1)], ClipEdge::Start, s(1));
    CommandEngine::execute(&mut fixture.project, command)?;
    assert_eq!(clip(&fixture, B), Some((s(2), s(2), s(1))));
    assert_eq!(clip(&fixture, Y), Some((s(2), s(2), s(1))));
    let empty = ripple_many(&fixture, &[], ClipEdge::End, s(1));
    assert!(matches!(
        CommandEngine::execute(&mut fixture.project, empty),
        Err(CommandError::InvalidTime { field: "clips", .. })
    ));
    Ok(())
}
