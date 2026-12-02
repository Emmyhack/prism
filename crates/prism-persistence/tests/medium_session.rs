//! Task 7 done condition: one whole editing session on the Medium benchmark
//! project (brief section 8: ten minutes, 50 clips on 4 video and 6 audio
//! tracks) using every Task 7 operation through the command engine.
//!
//! Each step mirrors Studio's edit path: clone, execute one transaction,
//! `save_atomic`, keep the snapshot undo record. After every step the saved
//! file reopens to the same state and the timeline invariants hold (no
//! overlaps, every link group has two or more live clips on distinct tracks).
//! The session then undoes back to the original project and redoes to the
//! final one exactly.
//!
//! Media paths are synthetic, as agreed for the structural Medium benchmark
//! (`docs/QUESTIONS.md`, Task 7 item 13): editing, saving and undo do not
//! depend on decoded content.

use prism_commands::{
    ClipEdge, ClipRef, Command, CommandEngine, EditPlacement, LinkedClipId, PasteMode, SplitLinkId,
    UndoRecord, copy_clips,
};
use prism_core::{ClipId, LinkId, MediaAssetId, SequenceId, TrackId};
use prism_persistence::{load, save_atomic};
use prism_project::{Clip, Project, Sequence, TrackKind};
use prism_timeline::RationalTime;
use std::collections::BTreeSet;
use std::path::PathBuf;

type TestResult<T = ()> = Result<T, Box<dyn std::error::Error>>;

const VIDEO_TRACKS: usize = 4;
const AUDIO_TRACKS: usize = 6;
const CLIPS_PER_TRACK: usize = 5;
const CLIP_SECONDS: i64 = 120;

fn s(seconds: i64) -> RationalTime {
    RationalTime::from_integer(seconds)
}

fn end(clip: &Clip) -> TestResult<RationalTime> {
    Ok(clip.timeline_start.checked_add(clip.source_duration)?)
}

/// The Medium shape from `medium_benchmark.rs`, one media asset per track.
fn build_medium() -> TestResult<(Project, SequenceId, Vec<MediaAssetId>)> {
    let mut project = Project::new("Medium session");
    let sequence_id = SequenceId::new();
    let mut media = Vec::new();
    let mut commands = vec![Command::CreateSequence {
        id: sequence_id,
        name: "Medium".to_owned(),
    }];
    for index in 0..VIDEO_TRACKS + AUDIO_TRACKS {
        let kind = if index < VIDEO_TRACKS {
            TrackKind::Video
        } else {
            TrackKind::Audio
        };
        let track_id = TrackId::new();
        let media_id = MediaAssetId::new();
        media.push(media_id);
        commands.push(Command::ImportMedia {
            id: media_id,
            source_path: format!("/benchmark/medium/source-{index:02}.mp4"),
        });
        commands.push(Command::CreateTrack {
            sequence_id,
            id: track_id,
            kind,
        });
        for clip in 0..CLIPS_PER_TRACK {
            let start = i64::try_from(clip)? * CLIP_SECONDS;
            commands.push(Command::InsertClip {
                sequence_id,
                track_id,
                id: ClipId::new(),
                media_id,
                timeline_start: s(start),
                source_start: s(start),
                source_duration: s(CLIP_SECONDS),
            });
        }
    }
    CommandEngine::execute_transaction(&mut project, "Build Medium", commands)?;
    Ok((project, sequence_id, media))
}

/// Everything a saved project must reproduce, as a deterministic string.
fn state(project: &Project) -> String {
    format!(
        "{:?}\n{:?}\n{:?}",
        project.media,
        project.sequences,
        project.clip_links().collect::<Vec<_>>()
    )
}

/// No overlaps on any track; every link has two or more live clips, each on
/// a distinct track of its sequence.
fn check_invariants(project: &Project) -> TestResult {
    for sequence in project.sequences.values() {
        for track in &sequence.tracks {
            let mut clips: Vec<&Clip> = track.clips.iter().collect();
            clips.sort_by_key(|clip| clip.timeline_start);
            for pair in clips.windows(2) {
                if end(pair[0])? > pair[1].timeline_start {
                    return Err(format!("clips {:?} overlap", (pair[0].id, pair[1].id)).into());
                }
            }
        }
    }
    for link in project.clip_links() {
        let sequence = project
            .sequences
            .get(&link.sequence_id)
            .ok_or("link names a missing sequence")?;
        let tracks: Vec<TrackId> = link
            .clips
            .iter()
            .map(|clip_id| {
                sequence
                    .tracks
                    .iter()
                    .find(|track| track.clips.iter().any(|clip| clip.id == *clip_id))
                    .map(|track| track.id)
                    .ok_or("link names a missing clip")
            })
            .collect::<Result<_, _>>()?;
        let distinct: BTreeSet<TrackId> = tracks.iter().copied().collect();
        if tracks.len() < 2 || distinct.len() != tracks.len() {
            return Err(format!("link {:?} is malformed", link.id).into());
        }
    }
    Ok(())
}

fn total_clips(sequence: &Sequence) -> usize {
    sequence.tracks.iter().map(|track| track.clips.len()).sum()
}

/// Fresh right-side IDs for clips on unlocked `tracks` (all unlocked tracks
/// when `None`) that strictly contain `start`..`end`; pass `end == start` for
/// a single edit point.
fn split_ids(
    sequence: &Sequence,
    tracks: Option<&[TrackId]>,
    start: RationalTime,
    stop: RationalTime,
) -> TestResult<Vec<LinkedClipId>> {
    let mut ids = Vec::new();
    for track in &sequence.tracks {
        if track.locked || tracks.is_some_and(|tracks| !tracks.contains(&track.id)) {
            continue;
        }
        for clip in &track.clips {
            if clip.timeline_start < start && end(clip)? > stop {
                ids.push(LinkedClipId {
                    clip_id: clip.id,
                    new_clip_id: ClipId::new(),
                });
            }
        }
    }
    Ok(ids)
}

/// Fresh link IDs for every group with two or more members being split.
fn split_link_ids(project: &Project, split: &[LinkedClipId]) -> Vec<SplitLinkId> {
    project
        .clip_links()
        .filter(|link| {
            split
                .iter()
                .filter(|id| link.clips.contains(&id.clip_id))
                .count()
                >= 2
        })
        .map(|link| SplitLinkId {
            link_id: link.id,
            new_link_id: LinkId::new(),
        })
        .collect()
}

/// A Studio-like session: every edit is saved, reopened and recorded.
struct Session {
    project: Project,
    sequence_id: SequenceId,
    media: Vec<MediaAssetId>,
    history: Vec<UndoRecord>,
    path: PathBuf,
}

impl Session {
    fn sequence(&self) -> TestResult<&Sequence> {
        Ok(self
            .project
            .sequences
            .get(&self.sequence_id)
            .ok_or("missing sequence")?)
    }

    fn track(&self, index: usize) -> TestResult<TrackId> {
        Ok(self
            .sequence()?
            .tracks
            .get(index)
            .ok_or("missing track")?
            .id)
    }

    fn clip(&self, track: usize, clip: usize) -> TestResult<ClipRef> {
        let track = self.sequence()?.tracks.get(track).ok_or("missing track")?;
        let mut clips: Vec<&Clip> = track.clips.iter().collect();
        clips.sort_by_key(|clip| clip.timeline_start);
        let clip = if clip == usize::MAX {
            clips.last()
        } else {
            clips.get(clip)
        }
        .ok_or("missing clip")?;
        Ok(ClipRef {
            track_id: track.id,
            clip_id: clip.id,
        })
    }

    fn clip_data(&self, clip: ClipRef) -> TestResult<Clip> {
        Ok(self
            .sequence()?
            .tracks
            .iter()
            .flat_map(|track| &track.clips)
            .find(|candidate| candidate.id == clip.clip_id)
            .ok_or("missing clip")?
            .clone())
    }

    fn duration(&self) -> TestResult<RationalTime> {
        Ok(self.sequence()?.duration()?)
    }

    fn step(&mut self, label: &str, commands: Vec<Command>) -> TestResult {
        let mut updated = self.project.clone();
        let outcome = CommandEngine::execute_transaction(&mut updated, label, commands)
            .map_err(|error| format!("{label}: {error}"))?;
        save_atomic(&updated, &self.path)?;
        let reopened = load(&self.path)?;
        assert_eq!(state(&reopened), state(&updated), "{label}: reopen differs");
        check_invariants(&updated).map_err(|error| format!("{label}: {error}"))?;
        self.project = updated;
        self.history.push(outcome.undo);
        Ok(())
    }
}

#[test]
#[allow(clippy::too_many_lines)]
fn medium_project_survives_a_whole_task7_editing_session() -> TestResult {
    let (project, sequence_id, media) = build_medium()?;
    let directory =
        std::env::temp_dir().join(format!("prism-medium-session-{}", std::process::id()));
    std::fs::create_dir_all(&directory)?;
    let path = directory.join("medium.prism");
    save_atomic(&project, &path)?;
    let initial = state(&project);
    let mut session = Session {
        project,
        sequence_id,
        media,
        history: Vec::new(),
        path,
    };
    assert_eq!(total_clips(session.sequence()?), 50);
    assert_eq!(session.duration()?, s(600));

    // 1. Link every clip on video track 0 with the audio clip under it.
    let mut links = Vec::new();
    for index in 0..CLIPS_PER_TRACK {
        links.push(Command::LinkClips {
            sequence_id,
            link_id: LinkId::new(),
            clip_ids: vec![
                session.clip(0, index)?.clip_id,
                session.clip(VIDEO_TRACKS, index)?.clip_id,
            ],
        });
    }
    session.step("Link A/V", links)?;
    assert_eq!(session.project.clip_links().count(), 5);

    // 2. Split a linked clip: both halves of the pair stay grouped by side.
    let video = session.clip(0, 0)?;
    let audio = session.clip(VIDEO_TRACKS, 0)?;
    session.step(
        "Split linked",
        vec![Command::SplitClip {
            sequence_id,
            track_id: video.track_id,
            clip_id: video.clip_id,
            right_clip_id: ClipId::new(),
            timeline_position: s(60),
            linked_ids: vec![LinkedClipId {
                clip_id: audio.clip_id,
                new_clip_id: ClipId::new(),
            }],
            new_link_id: Some(LinkId::new()),
        }],
    )?;
    assert_eq!(session.project.clip_links().count(), 6);
    assert_eq!(total_clips(session.sequence()?), 52);

    // 3. Duplicate the last linked pair after the end: a new group.
    let video = session.clip(0, usize::MAX)?;
    let audio = session.clip(VIDEO_TRACKS, usize::MAX)?;
    session.step(
        "Duplicate linked",
        vec![Command::DuplicateClip {
            sequence_id,
            track_id: video.track_id,
            clip_id: video.clip_id,
            new_clip_id: ClipId::new(),
            timeline_start: s(600),
            linked_ids: vec![LinkedClipId {
                clip_id: audio.clip_id,
                new_clip_id: ClipId::new(),
            }],
            new_link_id: Some(LinkId::new()),
        }],
    )?;
    assert_eq!(session.project.clip_links().count(), 7);
    assert_eq!(session.duration()?, s(720));

    // 4. Insert 10 s of linked A/V at 30 s: every unlocked track splits and
    //    ripples, and the split 0-60 s group regroups on the right side.
    let time = s(30);
    let split = split_ids(session.sequence()?, None, time, time)?;
    assert_eq!(split.len(), VIDEO_TRACKS + AUDIO_TRACKS);
    let split_links = split_link_ids(&session.project, &split);
    assert_eq!(split_links.len(), 1);
    let placements = [2, VIDEO_TRACKS + 2]
        .into_iter()
        .map(|track| {
            Ok(EditPlacement {
                track_id: session.track(track)?,
                clip_id: ClipId::new(),
                media_id: session.media[track],
                source_start: s(500),
                source_duration: s(10),
            })
        })
        .collect::<TestResult<Vec<_>>>()?;
    session.step(
        "Insert edit",
        vec![Command::InsertEdit {
            sequence_id,
            time,
            placements,
            split_ids: split,
            split_link_ids: split_links,
            link_id: Some(LinkId::new()),
        }],
    )?;
    assert_eq!(session.duration()?, s(730));
    assert_eq!(session.project.clip_links().count(), 9);
    assert_eq!(total_clips(session.sequence()?), 54 + 10 + 2);

    // 5. Lock the last audio track: later ripples must leave it alone.
    let locked = session.track(VIDEO_TRACKS + AUDIO_TRACKS - 1)?;
    session.step(
        "Lock track",
        vec![Command::SetTrackLocked {
            sequence_id,
            track_id: locked,
            locked: true,
        }],
    )?;
    let locked_track = |session: &Session| -> TestResult<String> {
        Ok(format!(
            "{:?}",
            session
                .sequence()?
                .tracks
                .iter()
                .find(|track| track.id == locked)
                .ok_or("missing locked track")?
                .clips
        ))
    };
    let locked_before = locked_track(&session)?;

    // 6. Overwrite 5 s at 200 s on video track 3 without rippling.
    let track = session.track(3)?;
    let clips_before = total_clips(session.sequence()?);
    let split = split_ids(session.sequence()?, Some(&[track]), s(200), s(205))?;
    assert_eq!(split.len(), 1);
    session.step(
        "Overwrite edit",
        vec![Command::OverwriteEdit {
            sequence_id,
            time: s(200),
            placements: vec![EditPlacement {
                track_id: track,
                clip_id: ClipId::new(),
                media_id: session.media[3],
                source_start: RationalTime::ZERO,
                source_duration: s(5),
            }],
            split_ids: split,
            link_id: None,
        }],
    )?;
    assert_eq!(total_clips(session.sequence()?), clips_before + 2);
    assert_eq!(session.duration()?, s(730));

    // 7. Lift 300-310 s on video track 1, leaving a gap.
    let track = session.track(1)?;
    let split = split_ids(session.sequence()?, Some(&[track]), s(300), s(310))?;
    session.step(
        "Lift",
        vec![Command::LiftRange {
            sequence_id,
            track_ids: vec![track],
            start: s(300),
            end: s(310),
            split_ids: split,
        }],
    )?;
    assert_eq!(session.duration()?, s(730));

    // 8. Extract 400-410 s on every unlocked track: the gap closes.
    let unlocked: Vec<TrackId> = session
        .sequence()?
        .tracks
        .iter()
        .filter(|track| !track.locked)
        .map(|track| track.id)
        .collect();
    let split = split_ids(session.sequence()?, Some(&unlocked), s(400), s(410))?;
    session.step(
        "Extract",
        vec![Command::ExtractRange {
            sequence_id,
            track_ids: unlocked,
            start: s(400),
            end: s(410),
            split_ids: split,
        }],
    )?;
    assert_eq!(session.duration()?, s(720));

    // 9. Ripple trim the end of video track 3's last clip out by 2 s.
    let clip = session.clip(3, usize::MAX)?;
    let clip_end = end(&session.clip_data(clip)?)?;
    session.step(
        "Ripple trim",
        vec![Command::RippleTrim {
            sequence_id,
            track_id: clip.track_id,
            clip_id: clip.clip_id,
            edge: ClipEdge::End,
            delta: s(2),
        }],
    )?;
    assert_eq!(end(&session.clip_data(clip)?)?, clip_end.checked_add(s(2))?);
    assert_eq!(session.duration()?, s(722));

    // 10. Move a two-clip multiselection 5 s later as one group.
    let group = vec![session.clip(1, usize::MAX)?, session.clip(5, usize::MAX)?];
    let starts = group
        .iter()
        .map(|clip| Ok(session.clip_data(*clip)?.timeline_start))
        .collect::<TestResult<Vec<_>>>()?;
    session.step(
        "Move selection",
        vec![Command::MoveClips {
            sequence_id,
            clips: group.clone(),
            delta: s(5),
        }],
    )?;
    for (clip, start) in group.iter().zip(starts) {
        assert_eq!(
            session.clip_data(*clip)?.timeline_start,
            start.checked_add(s(5))?
        );
    }

    // 11. Delete a multiselection holding a linked clip: its partner goes too.
    let clips_before = total_clips(session.sequence()?);
    let group = vec![session.clip(0, 0)?, session.clip(1, 0)?];
    session.step(
        "Delete selection",
        vec![Command::DeleteClips {
            sequence_id,
            clips: group,
        }],
    )?;
    assert_eq!(total_clips(session.sequence()?), clips_before - 3);

    // 12. Copy a linked pair and paste it (overwrite) after the end.
    let payload = copy_clips(&session.project, sequence_id, &[session.clip(0, 1)?])?;
    assert_eq!(payload.clips.len(), 2, "the linked partner is copied");
    let extent = payload
        .clips
        .iter()
        .map(|clip| Ok(clip.offset.checked_add(clip.source_duration)?))
        .collect::<TestResult<Vec<_>>>()?
        .into_iter()
        .max()
        .ok_or("empty payload")?;
    let paste = |session: &Session, time: RationalTime, mode: PasteMode| -> TestResult<Command> {
        let (split, split_links) = match mode {
            PasteMode::Insert => {
                let split = split_ids(session.sequence()?, None, time, time)?;
                let links = split_link_ids(&session.project, &split);
                (split, links)
            }
            PasteMode::Overwrite => (Vec::new(), Vec::new()),
        };
        Ok(Command::PasteClips {
            sequence_id,
            payload: payload.clone(),
            time,
            base_track_id: session.track(0)?,
            mode,
            clip_ids: payload
                .clips
                .iter()
                .map(|clip| LinkedClipId {
                    clip_id: clip.source_id,
                    new_clip_id: ClipId::new(),
                })
                .collect(),
            link_ids: payload
                .links
                .iter()
                .map(|link| SplitLinkId {
                    link_id: link.source_id,
                    new_link_id: LinkId::new(),
                })
                .collect(),
            split_ids: split,
            split_link_ids: split_links,
        })
    };
    let links_before = session.project.clip_links().count();
    let duration = session.duration()?;
    let command = paste(&session, duration, PasteMode::Overwrite)?;
    session.step("Paste", vec![command])?;
    assert_eq!(session.project.clip_links().count(), links_before + 1);
    assert_eq!(session.duration()?, duration.checked_add(extent)?);

    // 13. Paste the same payload again as an insert at 50 s: it ripples.
    let duration = session.duration()?;
    let command = paste(&session, s(50), PasteMode::Insert)?;
    session.step("Paste insert", vec![command])?;
    assert_eq!(session.duration()?, duration.checked_add(extent)?);

    // 14. Ripple delete one unlinked clip on its own track only: the other
    //     tracks have clips in that range, so their sync-lock goes off first
    //     (a sync-locked track there would refuse the delete).
    let clips_before = total_clips(session.sequence()?);
    let clip = session.clip(VIDEO_TRACKS + 3, 1)?;
    let mut commands: Vec<Command> = session
        .sequence()?
        .tracks
        .iter()
        .filter(|track| track.id != clip.track_id)
        .map(|track| Command::SetTrackSyncLock {
            sequence_id,
            track_id: track.id,
            sync_locked: false,
        })
        .collect();
    commands.push(Command::RippleDelete {
        sequence_id,
        track_id: clip.track_id,
        clip_id: clip.clip_id,
    });
    session.step("Ripple delete", commands)?;
    assert_eq!(total_clips(session.sequence()?), clips_before - 1);

    // 15. Unlink one group.
    let link_id = session
        .project
        .clip_links()
        .next()
        .ok_or("no link left")?
        .id;
    session.step(
        "Unlink",
        vec![Command::UnlinkClips {
            sequence_id,
            link_id,
        }],
    )?;

    assert_eq!(
        locked_track(&session)?,
        locked_before,
        "the locked track never moved"
    );

    // The whole session undoes to the original and redoes to the final state.
    let edited = state(&session.project);
    assert_eq!(state(&load(&session.path)?), edited);
    let mut redo = Vec::new();
    while let Some(record) = session.history.pop() {
        redo.push(record.apply(&mut session.project)?);
        check_invariants(&session.project)?;
    }
    assert_eq!(
        state(&session.project),
        initial,
        "undo restores the original"
    );
    while let Some(record) = redo.pop() {
        session.history.push(record.apply(&mut session.project)?);
    }
    assert_eq!(state(&session.project), edited, "redo restores the edit");

    std::fs::remove_file(&session.path)?;
    std::fs::remove_dir(&directory)?;
    Ok(())
}
