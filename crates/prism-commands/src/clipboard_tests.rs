//! Clipboard copy, cut and paste under the approved Task 7 contract.

use super::{
    CLIPBOARD_VERSION, ClipRef, ClipboardPayload, Command, CommandEngine, CommandError, Event,
    LinkedClipId, PasteMode, SplitLinkId, copy_clips,
};
use prism_core::{ClipId, LinkId, MediaAssetId, SequenceId, TrackId};
use prism_project::{AnimatedProperty, ClipTransform, KeyframeInterpolation, Project, TrackKind};
use prism_timeline::RationalTime;
use std::collections::BTreeSet;

/// Tracks, top to bottom:
/// - video `v`:  V1 1-3 s (scaled, opacity key at 1 s), V2 5-6 s
/// - audio `a`:  A1 1-3 s, linked to V1
/// - audio `bed`: BED 0-10 s
struct Fixture {
    project: Project,
    sequence_id: SequenceId,
    tracks: [TrackId; 3],
    clips: [ClipId; 4],
}

const VIDEO: usize = 0;
const AUDIO: usize = 1;
const BED_TRACK: usize = 2;

const V1: usize = 0;
const V2: usize = 1;
const A1: usize = 2;
const BED: usize = 3;

fn s(seconds: i64) -> RationalTime {
    RationalTime::from_integer(seconds)
}

fn scaled() -> ClipTransform {
    ClipTransform {
        scale_x: 2.0,
        scale_y: 2.0,
        ..ClipTransform::default()
    }
}

fn fixture() -> Result<Fixture, Box<dyn std::error::Error>> {
    let mut project = Project::new("Clipboard");
    let media_id = MediaAssetId::new();
    let sequence_id = SequenceId::new();
    let tracks = [(); 3].map(|()| TrackId::new());
    let clips = [(); 4].map(|()| ClipId::new());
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
            kind: if index == VIDEO {
                TrackKind::Video
            } else {
                TrackKind::Audio
            },
        });
    }
    for (clip, track, start, duration) in [
        (V1, VIDEO, 1, 2),
        (V2, VIDEO, 5, 1),
        (A1, AUDIO, 1, 2),
        (BED, BED_TRACK, 0, 10),
    ] {
        commands.push(Command::InsertClip {
            sequence_id,
            track_id: tracks[track],
            id: clips[clip],
            media_id,
            timeline_start: s(start),
            source_start: RationalTime::ZERO,
            source_duration: s(duration),
        });
    }
    commands.extend([
        Command::SetClipTransform {
            sequence_id,
            track_id: tracks[VIDEO],
            clip_id: clips[V1],
            transform: scaled(),
        },
        Command::SetClipKeyframe {
            sequence_id,
            track_id: tracks[VIDEO],
            clip_id: clips[V1],
            property: AnimatedProperty::Opacity,
            time: s(1),
            value: 0.5,
            interpolation: KeyframeInterpolation::Linear,
        },
        Command::LinkClips {
            sequence_id,
            link_id: LinkId::new(),
            clip_ids: vec![clips[V1], clips[A1]],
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

fn copy_v1(fixture: &Fixture) -> Result<ClipboardPayload, CommandError> {
    copy_clips(
        &fixture.project,
        fixture.sequence_id,
        &[ClipRef {
            track_id: fixture.tracks[VIDEO],
            clip_id: fixture.clips[V1],
        }],
    )
}

/// Fresh IDs for every payload clip and link, in payload order.
struct Fresh {
    clips: Vec<LinkedClipId>,
    links: Vec<SplitLinkId>,
}

fn fresh(payload: &ClipboardPayload) -> Fresh {
    Fresh {
        clips: payload
            .clips
            .iter()
            .map(|clip| LinkedClipId {
                clip_id: clip.source_id,
                new_clip_id: ClipId::new(),
            })
            .collect(),
        links: payload
            .links
            .iter()
            .map(|link| SplitLinkId {
                link_id: link.source_id,
                new_link_id: LinkId::new(),
            })
            .collect(),
    }
}

fn paste(
    fixture: &Fixture,
    payload: &ClipboardPayload,
    (time, base, mode): (i64, usize, PasteMode),
    ids: &Fresh,
    split_ids: Vec<LinkedClipId>,
) -> Command {
    Command::PasteClips {
        sequence_id: fixture.sequence_id,
        payload: payload.clone(),
        time: s(time),
        base_track_id: fixture.tracks[base],
        mode,
        clip_ids: ids.clips.clone(),
        link_ids: ids.links.clone(),
        split_ids,
        split_link_ids: vec![],
    }
}

/// (timeline start, duration) of a clip anywhere in the sequence.
fn at(fixture: &Fixture, id: ClipId) -> Option<(RationalTime, RationalTime)> {
    fixture.project.sequences[&fixture.sequence_id]
        .tracks
        .iter()
        .flat_map(|track| &track.clips)
        .find(|clip| clip.id == id)
        .map(|clip| (clip.timeline_start, clip.source_duration))
}

#[test]
fn copy_expands_links_and_records_relative_positions() -> Result<(), Box<dyn std::error::Error>> {
    let fixture = fixture()?;
    let payload = copy_v1(&fixture)?;
    assert_eq!(payload.version, CLIPBOARD_VERSION);
    let summary: Vec<_> = payload
        .clips
        .iter()
        .map(|clip| {
            (
                clip.source_id,
                clip.track_offset,
                clip.track_kind,
                clip.offset,
            )
        })
        .collect();
    assert_eq!(
        summary,
        vec![
            (fixture.clips[V1], 0, TrackKind::Video, s(0)),
            (fixture.clips[A1], 1, TrackKind::Audio, s(0)),
        ]
    );
    assert_eq!(payload.clips[0].transform, scaled());
    assert_eq!(payload.clips[0].keyframes.len(), 1);
    assert_eq!(payload.links.len(), 1);
    assert_eq!(payload.links[0].clips.len(), 2);
    Ok(())
}

#[test]
fn overwrite_paste_places_copies_with_transforms_keys_and_links()
-> Result<(), Box<dyn std::error::Error>> {
    let mut fixture = fixture()?;
    let payload = copy_v1(&fixture)?;
    let ids = fresh(&payload);
    let command = paste(
        &fixture,
        &payload,
        (7, VIDEO, PasteMode::Overwrite),
        &ids,
        vec![],
    );
    let events = CommandEngine::execute(&mut fixture.project, command)?;
    assert_eq!(events, vec![Event::ClipsPasted { count: 2 }]);
    let (video, audio) = (ids.clips[0].new_clip_id, ids.clips[1].new_clip_id);
    assert_eq!(at(&fixture, video), Some((s(7), s(2))));
    assert_eq!(at(&fixture, audio), Some((s(7), s(2))));
    assert_eq!(
        at(&fixture, fixture.clips[BED]),
        Some((s(0), s(10))),
        "not a target"
    );
    assert_eq!(fixture.project.clip_keyframes(video).len(), 1);
    let pasted = fixture.project.sequences[&fixture.sequence_id].tracks[VIDEO]
        .clips
        .iter()
        .find(|clip| clip.id == video)
        .map(|clip| clip.transform);
    assert_eq!(pasted, Some(scaled()));
    let link = fixture.project.clip_link(ids.links[0].new_link_id);
    assert_eq!(
        link.map(|link| link.clips.clone()),
        Some(BTreeSet::from([video, audio]))
    );
    Ok(())
}

#[test]
fn insert_paste_splits_and_ripples_every_unlocked_track() -> Result<(), Box<dyn std::error::Error>>
{
    let mut fixture = fixture()?;
    let payload = copy_v1(&fixture)?;
    let ids = fresh(&payload);
    let bed_right = ClipId::new();
    let split = vec![LinkedClipId {
        clip_id: fixture.clips[BED],
        new_clip_id: bed_right,
    }];
    let command = paste(
        &fixture,
        &payload,
        (4, VIDEO, PasteMode::Insert),
        &ids,
        split,
    );
    CommandEngine::execute(&mut fixture.project, command)?;
    assert_eq!(at(&fixture, ids.clips[0].new_clip_id), Some((s(4), s(2))));
    assert_eq!(at(&fixture, fixture.clips[V2]), Some((s(7), s(1))));
    assert_eq!(at(&fixture, fixture.clips[BED]), Some((s(0), s(4))));
    assert_eq!(at(&fixture, bed_right), Some((s(6), s(6))));
    Ok(())
}

#[test]
fn cut_then_paste_restores_the_selection_elsewhere() -> Result<(), Box<dyn std::error::Error>> {
    let mut fixture = fixture()?;
    let payload = copy_v1(&fixture)?;
    let cut = Command::DeleteClips {
        sequence_id: fixture.sequence_id,
        clips: vec![ClipRef {
            track_id: fixture.tracks[VIDEO],
            clip_id: fixture.clips[V1],
        }],
    };
    CommandEngine::execute_transaction(&mut fixture.project, "Cut", vec![cut])?;
    assert_eq!(
        at(&fixture, fixture.clips[A1]),
        None,
        "cut takes the partner"
    );
    let ids = fresh(&payload);
    let command = paste(
        &fixture,
        &payload,
        (1, VIDEO, PasteMode::Overwrite),
        &ids,
        vec![],
    );
    CommandEngine::execute(&mut fixture.project, command)?;
    assert_eq!(at(&fixture, ids.clips[1].new_clip_id), Some((s(1), s(2))));
    Ok(())
}

#[test]
fn rejects_invalid_pastes_without_mutation() -> Result<(), Box<dyn std::error::Error>> {
    let mut fixture = fixture()?;
    let payload = copy_v1(&fixture)?;
    let revision = fixture.project.revision();
    let ids = fresh(&payload);
    let future = ClipboardPayload {
        version: CLIPBOARD_VERSION + 1,
        ..payload.clone()
    };
    let missing_clip = Fresh {
        clips: ids.clips[..1].to_vec(),
        links: ids.links.clone(),
    };
    let missing_link = Fresh {
        clips: ids.clips.clone(),
        links: vec![],
    };
    let reused = Fresh {
        clips: vec![
            ids.clips[0],
            LinkedClipId {
                new_clip_id: fixture.clips[V2],
                ..ids.clips[1]
            },
        ],
        links: ids.links.clone(),
    };
    let overwrite = |time, base| (time, base, PasteMode::Overwrite);
    let cases = [
        (
            paste(&fixture, &future, overwrite(7, VIDEO), &ids, vec![]),
            CommandError::InvalidClipboard,
        ),
        (
            paste(&fixture, &payload, overwrite(7, AUDIO), &ids, vec![]),
            CommandError::PasteTrackMismatch,
        ),
        (
            paste(&fixture, &payload, overwrite(7, BED_TRACK), &ids, vec![]),
            CommandError::PasteTrackMismatch,
        ),
        (
            paste(
                &fixture,
                &payload,
                overwrite(7, VIDEO),
                &missing_clip,
                vec![],
            ),
            CommandError::LinkedIdsMismatch,
        ),
        (
            paste(
                &fixture,
                &payload,
                overwrite(7, VIDEO),
                &missing_link,
                vec![],
            ),
            CommandError::LinkedIdsMismatch,
        ),
        (
            paste(&fixture, &payload, overwrite(7, VIDEO), &reused, vec![]),
            CommandError::DuplicateId,
        ),
    ];
    for (command, expected) in cases {
        assert_eq!(
            CommandEngine::execute(&mut fixture.project, command),
            Err(expected)
        );
    }
    assert_eq!(fixture.project.revision(), revision);
    Ok(())
}

#[test]
fn paste_restores_a_lut_after_the_source_effect_is_removed()
-> Result<(), Box<dyn std::error::Error>> {
    use prism_project::{VideoEffect, VideoEffectKind};
    let mut fixture = fixture()?;
    let lut = prism_core::LutId::new();
    let path = "/looks/film.cube";
    let effect = VideoEffect::new(VideoEffectKind::Lut {
        lut,
        intensity: 1.0,
    });
    let (sequence_id, track_id, clip_id) = (
        fixture.sequence_id,
        fixture.tracks[VIDEO],
        fixture.clips[V1],
    );
    let set_effects = |effects| Command::SetClipEffects {
        sequence_id,
        track_id,
        clip_id,
        effects,
    };
    CommandEngine::execute_transaction(
        &mut fixture.project,
        "Apply LUT",
        vec![
            Command::AddLut {
                id: lut,
                source_path: path.to_owned(),
            },
            set_effects(vec![effect]),
        ],
    )?;
    let payload = copy_v1(&fixture)?;
    CommandEngine::execute(&mut fixture.project, set_effects(Vec::new()))?;
    assert!(fixture.project.luts().is_empty());
    let ids = fresh(&payload);
    let paste = paste(
        &fixture,
        &payload,
        (7, VIDEO, PasteMode::Overwrite),
        &ids,
        Vec::new(),
    );
    CommandEngine::execute(&mut fixture.project, paste)?;
    assert_eq!(fixture.project.lut_path(lut), Some(path));
    assert_eq!(
        fixture.project.clip_effects(ids.clips[0].new_clip_id),
        &[effect]
    );
    Ok(())
}
