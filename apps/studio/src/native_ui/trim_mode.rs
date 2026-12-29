//! Trim mode (`timeline.trim_mode`, Shift+T): the Program monitor shows the
//! outgoing clip's last frame beside the incoming clip's first frame at the
//! edit nearest the playhead. Trims apply to the outgoing side (a ripple of
//! its out point), the incoming side (a ripple of its in point) or both (a
//! roll), one or five frames at a time, each as one undoable edit. Play
//! Around plays two seconds either side of the edit and returns to it.
//!
//! Multi-track trim (`docs/QUESTIONS.md`, "Multi-track trim (#704)"): the
//! edit at the same time on every other targeted track is trimmed with it,
//! a ripple moving later material once.

use super::playback_resolution::PlaybackResolution;
use super::preview::PreviewWorker;
use super::toolkit::Image;
use super::{NativeExportRuntime, PrismStudio};
use crate::native_ui::active_sequence::ActiveSequence as _;
use prism_commands::{ClipEdge, Command};
use prism_core::{ClipId, SequenceId, TrackId};
use prism_project::{Clip, Project, Sequence};
use prism_timeline::RationalTime;
use std::path::PathBuf;

/// Which side of the edit a trim moves.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum TrimSide {
    /// The outgoing clip's out point; later material ripples.
    Out,
    /// Both sides together; nothing ripples.
    #[default]
    Roll,
    /// The incoming clip's in point; later material ripples.
    In,
}

/// The cut where `outgoing` ends and `incoming` starts on one track.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct EditPoint {
    pub(super) sequence_id: SequenceId,
    pub(super) track_id: TrackId,
    pub(super) outgoing: ClipId,
    pub(super) incoming: ClipId,
    pub(super) time: RationalTime,
}

/// One side of the two-up: the frame shown and its caption.
#[derive(Default)]
pub(super) struct TrimFrame {
    pub(super) image: Option<Image>,
    pub(super) caption: String,
    /// The file and source time last requested, so unchanged sides are not
    /// decoded again.
    requested: Option<(PathBuf, RationalTime)>,
}

/// The open Trim mode session.
pub(super) struct TrimSession {
    pub(super) edit: EditPoint,
    /// The edits at the same time on the other targeted tracks, trimmed
    /// with `edit`.
    pub(super) also: Vec<EditPoint>,
    pub(super) side: TrimSide,
    pub(super) frames: [TrimFrame; 2],
    workers: [PreviewWorker; 2],
    play_until: Option<RationalTime>,
}

/// Every cut between touching clips on `track_id`, in time order.
fn track_edit_points(sequence: &Sequence, track_id: TrackId) -> Vec<EditPoint> {
    let Some(track) = sequence.tracks.iter().find(|track| track.id == track_id) else {
        return Vec::new();
    };
    let mut clips = track.clips.iter().collect::<Vec<_>>();
    clips.sort_by_key(|clip| clip.timeline_start);
    clips
        .windows(2)
        .filter_map(|pair| {
            let end = pair[0].timeline_end().ok()?;
            (end == pair[1].timeline_start).then_some(EditPoint {
                sequence_id: sequence.id,
                track_id,
                outgoing: pair[0].id,
                incoming: pair[1].id,
                time: end,
            })
        })
        .collect()
}

/// The edit nearest `time`: on `track` when given, otherwise on any
/// unlocked track, preferring the upper video tracks on a tie.
pub(super) fn nearest_edit_point(
    sequence: &Sequence,
    track: Option<TrackId>,
    time: RationalTime,
) -> Option<EditPoint> {
    let tracks = match track {
        Some(id) => vec![id],
        None => sequence
            .tracks
            .iter()
            .filter(|track| !track.locked)
            .map(|track| track.id)
            .collect(),
    };
    tracks
        .into_iter()
        .flat_map(|id| track_edit_points(sequence, id))
        .min_by_key(|edit| {
            // Unrepresentable distances sort last.
            edit.time
                .checked_sub(time)
                .and_then(RationalTime::checked_abs)
                .map_or((1, RationalTime::ZERO), |distance| (0, distance))
        })
}

/// The next (`forward`) or previous edit on the same track as `edit`.
pub(super) fn adjacent_edit_point(
    sequence: &Sequence,
    edit: &EditPoint,
    forward: bool,
) -> Option<EditPoint> {
    let points = track_edit_points(sequence, edit.track_id);
    if forward {
        points.into_iter().find(|point| point.time > edit.time)
    } else {
        points
            .into_iter()
            .rev()
            .find(|point| point.time < edit.time)
    }
}

/// The edit `edit` names as it stands now, or `None` once its clips no
/// longer touch.
fn current_edit_point(sequence: &Sequence, edit: &EditPoint) -> Option<EditPoint> {
    track_edit_points(sequence, edit.track_id)
        .into_iter()
        .find(|point| point.outgoing == edit.outgoing && point.incoming == edit.incoming)
}

/// The engine edits that move `side` of `edit` by `delta`.
pub(super) fn trim_commands(edit: &EditPoint, side: TrimSide, delta: RationalTime) -> Vec<Command> {
    let EditPoint {
        sequence_id,
        track_id,
        outgoing,
        incoming,
        ..
    } = *edit;
    vec![match side {
        TrimSide::Roll => Command::RollEdit {
            sequence_id,
            track_id,
            left_clip_id: outgoing,
            right_clip_id: incoming,
            delta,
        },
        TrimSide::Out => Command::RippleTrim {
            sequence_id,
            track_id,
            clip_id: outgoing,
            edge: ClipEdge::End,
            delta,
        },
        TrimSide::In => Command::RippleTrim {
            sequence_id,
            track_id,
            clip_id: incoming,
            edge: ClipEdge::Start,
            delta,
        },
    }]
}

/// The edits at `edit`'s time on the `targeted` tracks other than its own.
pub(super) fn companion_edits(
    sequence: &Sequence,
    edit: &EditPoint,
    targeted: &[TrackId],
) -> Vec<EditPoint> {
    targeted
        .iter()
        .filter(|track| **track != edit.track_id)
        .filter_map(|track| {
            track_edit_points(sequence, *track)
                .into_iter()
                .find(|point| point.time == edit.time)
        })
        .collect()
}

/// The engine edits that move `side` of every edit in `edits` by `delta`
/// together: one roll per track, or one ripple of all their clips, which
/// moves later material once. With `follows_links` the engine rolls linked
/// partners itself, so an edit between partners of one already rolled is
/// left to it.
pub(super) fn multi_trim_commands(
    project: &Project,
    edits: &[EditPoint],
    side: TrimSide,
    delta: RationalTime,
    follows_links: bool,
) -> Vec<Command> {
    let Some(first) = edits.first() else {
        return Vec::new();
    };
    if edits.len() == 1 {
        return trim_commands(first, side, delta);
    }
    let sequence_id = first.sequence_id;
    match side {
        TrimSide::Roll => {
            let link = |clip: ClipId| project.link_of_clip(clip).map(|link| link.id);
            let mut rolled: Vec<&EditPoint> = Vec::new();
            for edit in edits {
                let partner = |done: &&EditPoint| {
                    link(edit.outgoing).is_some_and(|id| link(done.outgoing) == Some(id))
                        && link(edit.incoming).is_some_and(|id| link(done.incoming) == Some(id))
                };
                if !(follows_links && rolled.iter().any(partner)) {
                    rolled.push(edit);
                }
            }
            rolled
                .into_iter()
                .flat_map(|edit| trim_commands(edit, side, delta))
                .collect()
        }
        TrimSide::Out | TrimSide::In => vec![Command::RippleTrimClips {
            sequence_id,
            clips: edits
                .iter()
                .map(|edit| prism_commands::ClipRef {
                    track_id: edit.track_id,
                    clip_id: if side == TrimSide::Out {
                        edit.outgoing
                    } else {
                        edit.incoming
                    },
                })
                .collect(),
            edge: if side == TrimSide::Out {
                ClipEdge::End
            } else {
                ClipEdge::Start
            },
            delta,
        }],
    }
}

fn find_clip(sequence: &Sequence, track_id: TrackId, clip_id: ClipId) -> Option<&Clip> {
    sequence
        .tracks
        .iter()
        .find(|track| track.id == track_id)?
        .clips
        .iter()
        .find(|clip| clip.id == clip_id)
}

/// The source time `clip` shows `local` after its start.
fn clip_source_time(project: &Project, clip: &Clip, local: RationalTime) -> Option<RationalTime> {
    match project.clip_hold(clip.id) {
        Some(frame) => Some(frame),
        None => clip
            .source_start
            .checked_add(project.clip_source_offset(clip, local)?)
            .ok(),
    }
}

impl NativeExportRuntime {
    /// Routes `timeline.trim_mode` and the `trim.` commands.
    pub(super) fn trim_command(&self, command: &str, ui: &PrismStudio) -> Result<(), String> {
        let frames = |count: i64| {
            self.frame_duration()
                .checked_mul_i64(count)
                .map_err(|error| error.to_string())
        };
        match command {
            "timeline.trim_mode" if self.trim.borrow().is_some() => {
                self.exit_trim_mode(ui);
                Ok(())
            }
            "timeline.trim_mode" => self.enter_trim_mode(ui),
            "trim.exit" => {
                self.exit_trim_mode(ui);
                Ok(())
            }
            "trim.side.out" | "trim.side.roll" | "trim.side.in" => {
                let side = match command {
                    "trim.side.out" => TrimSide::Out,
                    "trim.side.in" => TrimSide::In,
                    _ => TrimSide::Roll,
                };
                self.trim
                    .borrow_mut()
                    .as_mut()
                    .ok_or_else(not_trimming)?
                    .side = side;
                Ok(())
            }
            "trim.backward" => self.trim_by(ui, frames(-1)?),
            "trim.forward" => self.trim_by(ui, frames(1)?),
            "trim.backward_many" => self.trim_by(ui, frames(-5)?),
            "trim.forward_many" => self.trim_by(ui, frames(5)?),
            "trim.next" | "trim.previous" => self.step_edit(ui, command == "trim.next"),
            "trim.play_around" => self.play_around_edit(ui),
            _ => Err(format!("Unknown trim command {command}")),
        }
    }

    fn enter_trim_mode(&self, ui: &PrismStudio) -> Result<(), String> {
        let edit = {
            let project = self.project.borrow();
            let project = project.as_ref().ok_or("Open a project first")?;
            let sequence = project.active_sequence().ok_or("Open a sequence first")?;
            let selected_track =
                usize::try_from(ui.get_selected_clip_index())
                    .ok()
                    .and_then(|selected| {
                        sequence
                            .tracks
                            .iter()
                            .flat_map(|track| track.clips.iter().map(move |_| track.id))
                            .nth(selected)
                    });
            let edit = nearest_edit_point(sequence, selected_track, self.playhead.get())
                .or_else(|| nearest_edit_point(sequence, None, self.playhead.get()))
                .ok_or("Trim mode needs two clips that touch on one track")?;
            let targeted = super::targeting::targeted_tracks(sequence, &ui.get_track_targets());
            (edit, companion_edits(sequence, &edit, &targeted))
        };
        let (edit, also) = edit;
        if self.playing.get() {
            self.stop_playback(ui);
        }
        let tracks = also.len() + 1;
        *self.trim.borrow_mut() = Some(TrimSession {
            edit,
            also,
            side: TrimSide::Roll,
            frames: [TrimFrame::default(), TrimFrame::default()],
            workers: [PreviewWorker::new(), PreviewWorker::new()],
            play_until: None,
        });
        self.seek_time(ui, edit.time);
        self.refresh_trim_frames();
        ui.set_feedback(
            if tracks > 1 {
                format!(
                    "Trim mode on {tracks} tracks · choose Out, Roll or In, then Ctrl/⌘ ← or → trims a frame"
                )
            } else {
                "Trim mode · choose Out, Roll or In, then Ctrl/⌘ ← or → trims a frame".to_owned()
            }
            .into(),
        );
        Ok(())
    }

    /// The tracks Trim mode trims, as "V1 · A1", when more than one.
    pub(super) fn trim_tracks(&self) -> Option<String> {
        let trim = self.trim.borrow();
        let session = trim.as_ref()?;
        if session.also.is_empty() {
            return None;
        }
        let project = self.project.borrow();
        let sequence = project.as_ref()?.active_sequence()?;
        let names = super::track_layout::placements(&sequence.tracks);
        let name = |track: TrackId| {
            sequence
                .tracks
                .iter()
                .position(|candidate| candidate.id == track)
                .and_then(|index| names.get(index))
                .map(|placement| (placement.row, placement.name.clone()))
        };
        let mut tracks: Vec<_> = std::iter::once(&session.edit)
            .chain(&session.also)
            .filter_map(|edit| name(edit.track_id))
            .collect();
        tracks.sort();
        Some(
            tracks
                .into_iter()
                .map(|(_, name)| name)
                .collect::<Vec<_>>()
                .join(" · "),
        )
    }

    pub(super) fn exit_trim_mode(&self, ui: &PrismStudio) {
        if self.trim.borrow_mut().take().is_some() {
            ui.set_feedback("Left Trim mode".into());
        }
    }

    /// The session's edits and side, and the engine edits that trim them
    /// by `delta`.
    fn session_trim(
        &self,
        ui: &PrismStudio,
        delta: impl FnOnce(&EditPoint) -> Result<RationalTime, String>,
    ) -> Result<(TrimSide, Vec<Command>), String> {
        let trim = self.trim.borrow();
        let session = trim.as_ref().ok_or_else(not_trimming)?;
        let delta = delta(&session.edit)?;
        let project = self.project.borrow();
        let project = project.as_ref().ok_or("Open a project first")?;
        let edits: Vec<EditPoint> = std::iter::once(session.edit)
            .chain(session.also.iter().copied())
            .collect();
        let follows_links = ui.get_linked_selection() && !ui.get_select_single_clip();
        Ok((
            session.side,
            multi_trim_commands(project, &edits, session.side, delta, follows_links),
        ))
    }

    fn trim_by(&self, ui: &PrismStudio, delta: RationalTime) -> Result<(), String> {
        let (side, commands) = self.session_trim(ui, |_| Ok(delta))?;
        let label = match side {
            TrimSide::Out => "Ripple trim out point",
            TrimSide::Roll => "Roll edit",
            TrimSide::In => "Ripple trim in point",
        };
        self.commit_commands(ui, commands, label)?;
        self.sync_trim_edit();
        self.refresh_trim_frames();
        if let Some(time) = self.trim.borrow().as_ref().map(|session| session.edit.time) {
            self.seek_time(ui, time);
        }
        Ok(())
    }

    /// A drag in the two-up (#710): sets the session's side and trims it by
    /// `frames`, as one undoable step; nothing for no frames.
    pub(super) fn drag_trim(
        &self,
        ui: &PrismStudio,
        side: TrimSide,
        frames: i64,
    ) -> Result<(), String> {
        self.trim
            .borrow_mut()
            .as_mut()
            .ok_or_else(not_trimming)?
            .side = side;
        if frames == 0 {
            return Ok(());
        }
        let delta = self
            .frame_duration()
            .checked_mul_i64(frames)
            .map_err(|error| error.to_string())?;
        self.trim_by(ui, delta)
    }

    /// Extend Edit (#692) in Trim mode: moves the open edit to the playhead
    /// with the session's side. `None` outside Trim mode.
    pub(super) fn extend_trim_edit(&self, ui: &PrismStudio) -> Option<Result<(), String>> {
        self.trim.borrow().as_ref()?;
        let playhead = self.playhead.get();
        let commands = match self.session_trim(ui, |edit| match playhead.checked_sub(edit.time) {
            Ok(delta) if delta == RationalTime::ZERO => {
                Err("The edit is already at the playhead".to_owned())
            }
            Ok(delta) => Ok(delta),
            Err(error) => Err(error.to_string()),
        }) {
            Ok((_, commands)) => commands,
            Err(error) => return Some(Err(error)),
        };
        Some(self.commit_commands(ui, commands, "Extend edit").map(|()| {
            self.sync_trim_edit();
            self.refresh_trim_frames();
        }))
    }

    fn step_edit(&self, ui: &PrismStudio, forward: bool) -> Result<(), String> {
        let next = {
            let project = self.project.borrow();
            let sequence = project
                .as_ref()
                .and_then(|project| project.active_sequence())
                .ok_or("Open a sequence first")?;
            let trim = self.trim.borrow();
            let edit = trim.as_ref().ok_or_else(not_trimming)?.edit;
            let next = adjacent_edit_point(sequence, &edit, forward).ok_or(if forward {
                "No later edit on this track"
            } else {
                "No earlier edit on this track"
            })?;
            let targeted = super::targeting::targeted_tracks(sequence, &ui.get_track_targets());
            (next, companion_edits(sequence, &next, &targeted))
        };
        let (next, also) = next;
        if let Some(session) = self.trim.borrow_mut().as_mut() {
            session.edit = next;
            session.also = also;
            session.play_until = None;
        }
        self.seek_time(ui, next.time);
        self.refresh_trim_frames();
        Ok(())
    }

    fn play_around_edit(&self, ui: &PrismStudio) -> Result<(), String> {
        let edit = self
            .trim
            .borrow()
            .as_ref()
            .ok_or_else(not_trimming)?
            .edit
            .time;
        let around = RationalTime::from_integer(2);
        let start = edit
            .checked_sub(around)
            .map_err(|error| error.to_string())?
            .max(RationalTime::ZERO);
        let until = edit
            .checked_add(around)
            .map_err(|error| error.to_string())?;
        if let Some(session) = self.trim.borrow_mut().as_mut() {
            session.play_until = Some(until);
        }
        self.seek_time(ui, start);
        self.playing.set(true);
        ui.set_playing(true);
        self.start_program_playback(ui);
        Ok(())
    }

    /// Follows the edit through undo and redo, requests frames whose source
    /// changed, collects decoded frames and ends Play Around.
    pub(super) fn poll_trim_mode(&self, ui: &PrismStudio) {
        if self.trim.borrow().is_none() {
            return;
        }
        if !self.sync_trim_edit() {
            self.trim.borrow_mut().take();
            ui.set_feedback("Left Trim mode: the edit no longer exists".into());
            return;
        }
        self.refresh_trim_frames();
        let finished = {
            let mut trim = self.trim.borrow_mut();
            let Some(session) = trim.as_mut() else {
                return;
            };
            for (frame, worker) in session.frames.iter_mut().zip(&session.workers) {
                match worker.poll() {
                    Some(Ok((image, _))) => frame.image = Some(image),
                    Some(Err(_)) => frame.image = None,
                    None => {}
                }
            }
            match session.play_until {
                Some(until) if !self.playing.get() || self.playhead.get() >= until => {
                    session.play_until = None;
                    Some(session.edit.time)
                }
                _ => None,
            }
        };
        if let Some(edit) = finished {
            if self.playing.get() {
                self.stop_playback(ui);
            }
            self.seek_time(ui, edit);
        }
    }

    /// Moves the session's edit to where its two clips now meet. False when
    /// the sequence changed or the clips no longer touch.
    fn sync_trim_edit(&self) -> bool {
        let project = self.project.borrow();
        let sequence = project
            .as_ref()
            .and_then(|project| project.active_sequence());
        let mut trim = self.trim.borrow_mut();
        let (Some(sequence), Some(session)) = (sequence, trim.as_mut()) else {
            return false;
        };
        if sequence.id != session.edit.sequence_id {
            return false;
        }
        let Some(edit) = current_edit_point(sequence, &session.edit) else {
            return false;
        };
        session.edit = edit;
        // Companions follow their clips, and leave once apart from the edit.
        session.also = session
            .also
            .iter()
            .filter_map(|other| current_edit_point(sequence, other))
            .filter(|other| other.time == edit.time)
            .collect();
        true
    }

    /// Requests each side's frame when its file or source time changed.
    fn refresh_trim_frames(&self) {
        let project = self.project.borrow();
        let Some(project) = project.as_ref() else {
            return;
        };
        let mut trim = self.trim.borrow_mut();
        let Some(session) = trim.as_mut() else {
            return;
        };
        let Some(sequence) = project.sequences.get(&session.edit.sequence_id) else {
            return;
        };
        let frame = self.frame_duration();
        for (index, clip_id) in [session.edit.outgoing, session.edit.incoming]
            .into_iter()
            .enumerate()
        {
            let Some(clip) = find_clip(sequence, session.edit.track_id, clip_id) else {
                continue;
            };
            let local = if index == 0 {
                clip.timeline_duration()
                    .ok()
                    .and_then(|length| length.checked_sub(frame).ok())
                    .unwrap_or(RationalTime::ZERO)
                    .max(RationalTime::ZERO)
            } else {
                RationalTime::ZERO
            };
            let Some(asset) = project.media.get(&clip.media_id) else {
                continue;
            };
            let Some(source) = clip_source_time(project, clip, local) else {
                continue;
            };
            let path = self.program_media_path(project, asset);
            let side = &mut session.frames[index];
            let name = std::path::Path::new(&asset.source_path)
                .file_name()
                .map_or_else(
                    || asset.source_path.clone(),
                    |name| name.to_string_lossy().into_owned(),
                );
            side.caption = format!(
                "{} {name} · {}",
                if index == 0 { "Out" } else { "In" },
                super::preview::display_timecode(source)
            );
            let wanted = (path.clone(), source);
            if side.requested.as_ref() == Some(&wanted) {
                continue;
            }
            side.requested = Some(wanted);
            let path_text = path.to_string_lossy();
            if super::nest_ui::is_nest_path(&path_text)
                || super::nest_ui::is_adjustment_path(&path_text)
            {
                side.image = None;
                continue;
            }
            session.workers[index].request(path, source, PlaybackResolution::Full);
        }
    }
}

fn not_trimming() -> String {
    "Open Trim mode first (Shift+T)".to_owned()
}

#[cfg(test)]
mod tests {
    use super::{EditPoint, TrimSide, adjacent_edit_point, nearest_edit_point, trim_commands};
    use prism_commands::CommandEngine;
    use prism_core::{ClipId, MediaAssetId, SequenceId, TrackId};
    use prism_project::{
        Clip, ClipTransform, MediaAsset, NORMAL_SPEED, Project, Sequence, Track, TrackKind,
    };
    use prism_timeline::RationalTime;

    type TestResult = Result<(), Box<dyn std::error::Error>>;

    fn seconds(value: i64) -> RationalTime {
        RationalTime::from_integer(value)
    }

    fn clip(media: MediaAssetId, start: i64, source: i64, length: i64) -> Clip {
        Clip {
            id: ClipId::new(),
            media_id: media,
            timeline_start: seconds(start),
            source_start: seconds(source),
            source_duration: seconds(length),
            speed: NORMAL_SPEED,
            transform: ClipTransform::default(),
        }
    }

    /// V1: A 0–4, B 4–8, C 8–12 (touching); V2: D 1–3, gap, E 5–7.
    fn fixture() -> (Project, SequenceId, [TrackId; 2], [ClipId; 3]) {
        let media = MediaAssetId::new();
        let (sequence_id, v1, v2) = (SequenceId::new(), TrackId::new(), TrackId::new());
        let mut project = Project::new("Trim");
        project.media.insert(
            media,
            MediaAsset {
                id: media,
                source_path: "clip.mp4".to_owned(),
                proxy_path: None,
                proxy_source_fingerprint: None,
            },
        );
        let (a, b, c) = (
            clip(media, 0, 10, 4),
            clip(media, 4, 20, 4),
            clip(media, 8, 30, 4),
        );
        let ids = [a.id, b.id, c.id];
        let track = |id, clips| Track {
            id,
            kind: TrackKind::Video,
            clips,
            locked: false,
            visible: true,
            muted: false,
        };
        project.sequences.insert(
            sequence_id,
            Sequence {
                id: sequence_id,
                name: "Main".to_owned(),
                markers: Vec::new(),
                transitions: Vec::new(),
                titles: Vec::new(),
                tracks: vec![
                    track(v1, vec![a, b, c]),
                    track(v2, vec![clip(media, 1, 0, 2), clip(media, 5, 0, 2)]),
                ],
            },
        );
        (project, sequence_id, [v1, v2], ids)
    }

    #[test]
    fn finds_the_nearest_touching_edit_and_steps_along_its_track() -> TestResult {
        let (project, sequence_id, [v1, v2], [a, b, c]) = fixture();
        let sequence = project.sequences.get(&sequence_id).ok_or("sequence")?;
        let edit = nearest_edit_point(sequence, None, seconds(5)).ok_or("no edit")?;
        assert_eq!((edit.track_id, edit.outgoing, edit.incoming), (v1, a, b));
        assert_eq!(edit.time, seconds(4));
        let next = adjacent_edit_point(sequence, &edit, true).ok_or("no next edit")?;
        assert_eq!(
            (next.outgoing, next.incoming, next.time),
            (b, c, seconds(8))
        );
        assert!(adjacent_edit_point(sequence, &next, true).is_none());
        assert_eq!(adjacent_edit_point(sequence, &next, false), Some(edit));
        // V2's clips do not touch, so it has no edit to trim.
        assert!(nearest_edit_point(sequence, Some(v2), seconds(4)).is_none());
        Ok(())
    }

    fn timing(project: &Project, sequence_id: SequenceId, id: ClipId) -> Option<[i64; 3]> {
        let clip = project
            .sequences
            .get(&sequence_id)?
            .tracks
            .iter()
            .flat_map(|track| &track.clips)
            .find(|clip| clip.id == id)?;
        let whole = |time: RationalTime| time.value() / i64::from(time.timescale());
        Some([
            whole(clip.timeline_start),
            whole(clip.source_start),
            whole(clip.source_duration),
        ])
    }

    #[test]
    fn each_side_trims_through_the_engine() -> TestResult {
        for (side, expected) in [
            // Roll: A gains a second, B loses its first; C stays.
            (TrimSide::Roll, [[0, 10, 5], [5, 21, 3], [8, 30, 4]]),
            // Out: A gains a second and B and C ripple later.
            (TrimSide::Out, [[0, 10, 5], [5, 20, 4], [9, 30, 4]]),
            // In: B starts a second later in its source and C ripples earlier.
            (TrimSide::In, [[0, 10, 4], [4, 21, 3], [7, 30, 4]]),
        ] {
            let (mut project, sequence_id, [v1, _], [a, b, c]) = fixture();
            let edit = EditPoint {
                sequence_id,
                track_id: v1,
                outgoing: a,
                incoming: b,
                time: seconds(4),
            };
            CommandEngine::execute_transaction(
                &mut project,
                "Trim",
                trim_commands(&edit, side, seconds(1)),
            )?;
            let actual = [a, b, c].map(|id| timing(&project, sequence_id, id));
            assert_eq!(actual, expected.map(Some), "{side:?}");
        }
        Ok(())
    }
}
