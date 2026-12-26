//! Clip › Detect Scene Cuts (#568; `docs/QUESTIONS.md`, "Scene-cut
//! detection"). The selected video clip's own source range is searched for
//! changes of shot in the background, with progress on the feedback line;
//! running the command again cancels it. Each cut found then splits the
//! clip (its linked audio with it) or adds a sequence marker, as one
//! undoable edit.

use super::clip_speed::selected;
use super::link_edits::split_command;
use super::{NativeExportRuntime, PrismStudio, media_tool};
use prism_commands::{Command, CommandEngine};
use prism_core::{ClipId, MarkerId, SequenceId, TrackId};
use prism_export::{ExportCancellation, SceneSensitivity, detect_scene_cuts};
use prism_project::{Clip, NORMAL_SPEED, Project};
use prism_timeline::RationalTime;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, channel};

/// What the worker reports.
enum Report {
    /// The fraction done.
    Progress(f32),
    /// The cuts in source time, or why there are none.
    Done(Result<Vec<RationalTime>, String>),
}

/// The clip searched, as it was when the search began.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Searched {
    sequence_id: SequenceId,
    track_id: TrackId,
    clip_id: ClipId,
    timeline_start: RationalTime,
    source_start: RationalTime,
    source_duration: RationalTime,
    speed: RationalTime,
}

impl Searched {
    fn of(sequence_id: SequenceId, track_id: TrackId, clip: &Clip) -> Self {
        Self {
            sequence_id,
            track_id,
            clip_id: clip.id,
            timeline_start: clip.timeline_start,
            source_start: clip.source_start,
            source_duration: clip.source_duration,
            speed: clip.speed,
        }
    }
}

/// A search in progress.
pub(super) struct SceneCutsJob {
    searched: Searched,
    split: bool,
    name: String,
    receiver: Receiver<Report>,
    cancellation: ExportCancellation,
    /// The last progress shown, in whole percent.
    shown: u32,
}

/// The selected clip, if it can be searched, with its source file.
fn searchable(project: &Project, index: i32) -> Result<(Searched, PathBuf), String> {
    let chosen = selected(project, index)?;
    if !chosen.video {
        return Err("Detect Scene Cuts needs a video clip".to_owned());
    }
    if project.clip_hold(chosen.clip.id).is_some() {
        return Err("A frame hold shows one frame, so it has no scene cuts".to_owned());
    }
    if project.clip_time_remap(chosen.clip.id).is_some() {
        return Err("Detect Scene Cuts does not work on a time-remapped clip".to_owned());
    }
    let asset = project
        .media
        .get(&chosen.clip.media_id)
        .ok_or("The clip's media is missing")?;
    if asset.is_nested_sequence() {
        return Err("Detect Scene Cuts does not work on a nested sequence".to_owned());
    }
    Ok((
        Searched::of(chosen.sequence_id, chosen.track_id, chosen.clip),
        PathBuf::from(&asset.source_path),
    ))
}

/// Where source time `cut` falls in the sequence, on the nearest frame,
/// when that is strictly inside the clip.
fn timeline_position(
    searched: &Searched,
    cut: RationalTime,
    frame: RationalTime,
) -> Option<RationalTime> {
    let offset = cut
        .checked_sub(searched.source_start)
        .ok()?
        .checked_mul_ratio(NORMAL_SPEED, searched.speed)
        .ok()?;
    let length = searched
        .source_duration
        .checked_mul_ratio(NORMAL_SPEED, searched.speed)
        .ok()?;
    let position = searched
        .timeline_start
        .checked_add(offset)
        .ok()?
        .snap_to_grid(frame)
        .ok()?;
    let end = searched.timeline_start.checked_add(length).ok()?;
    (position > searched.timeline_start && position < end).then_some(position)
}

/// The edit for `positions`, in order: splits, each at the right-hand part
/// the one before left, or markers.
fn cut_commands(
    project: &Project,
    searched: &Searched,
    positions: &[RationalTime],
    split: bool,
) -> Result<Vec<Command>, String> {
    if !split {
        return Ok(positions
            .iter()
            .enumerate()
            .map(|(number, position)| Command::AddMarker {
                sequence_id: searched.sequence_id,
                id: MarkerId::new(),
                time: *position,
                label: format!("Scene {}", number + 2),
            })
            .collect());
    }
    // Each split is worked out on the project as the ones before left it.
    let mut scratch = project.clone();
    let mut clip_id = searched.clip_id;
    let mut commands = Vec::with_capacity(positions.len());
    for position in positions {
        let sequence = scratch
            .sequences
            .get(&searched.sequence_id)
            .ok_or("The sequence is gone")?;
        let clip = sequence
            .tracks
            .iter()
            .find(|track| track.id == searched.track_id)
            .and_then(|track| track.clips.iter().find(|clip| clip.id == clip_id))
            .ok_or("The clip is gone")?;
        let command = split_command(&scratch, sequence, searched.track_id, clip, *position);
        let Command::SplitClip {
            sequence_id,
            track_id,
            clip_id: left,
            right_clip_id,
            timeline_position,
            linked_ids,
            new_link_id,
        } = command
        else {
            return Err("the clip cannot be split".to_owned());
        };
        clip_id = right_clip_id;
        let split = || Command::SplitClip {
            sequence_id,
            track_id,
            clip_id: left,
            right_clip_id,
            timeline_position,
            linked_ids: linked_ids.clone(),
            new_link_id,
        };
        CommandEngine::execute(&mut scratch, split()).map_err(|error| error.to_string())?;
        commands.push(split());
    }
    Ok(commands)
}

fn plural(count: usize, one: &str, many: &str) -> String {
    if count == 1 {
        format!("1 {one}")
    } else {
        format!("{count} {many}")
    }
}

impl NativeExportRuntime {
    /// `clip.scene_cuts` (open the dialog, or cancel a search running) and
    /// `clip.scene_cuts_apply` (the dialog's Detect).
    pub(super) fn scene_cuts_command(&self, command: &str, ui: &PrismStudio) -> Result<(), String> {
        if command == "clip.scene_cuts_apply" {
            ui.set_scene_dialog_open(false);
            return self.start_scene_cuts(ui);
        }
        if let Some(job) = self.scene_cuts.borrow_mut().take() {
            job.cancellation.cancel();
            ui.set_feedback("Scene detection cancelled".into());
            return Ok(());
        }
        let project = self.project.borrow();
        let project = project.as_ref().ok_or("Open a project first")?;
        searchable(project, ui.get_selected_clip_index())?;
        ui.set_scene_dialog_open(true);
        Ok(())
    }

    /// Whether a search is running, for the menus.
    pub(super) fn scene_cuts_running(&self) -> bool {
        self.scene_cuts.borrow().is_some()
    }

    /// Stops a search, as when the project closes.
    pub(super) fn cancel_scene_cuts(&self) {
        if let Some(job) = self.scene_cuts.borrow_mut().take() {
            job.cancellation.cancel();
        }
    }

    fn start_scene_cuts(&self, ui: &PrismStudio) -> Result<(), String> {
        let (searched, path) = {
            let project = self.project.borrow();
            let project = project.as_ref().ok_or("Open a project first")?;
            searchable(project, ui.get_selected_clip_index())?
        };
        let sensitivity = SceneSensitivity::from_name(ui.get_scene_dialog_sensitivity().as_str())
            .unwrap_or_default();
        let name = Path::new(&path).file_name().map_or_else(
            || path.display().to_string(),
            |name| name.to_string_lossy().into_owned(),
        );
        let cancellation = ExportCancellation::new();
        let worker = cancellation.clone();
        let (sender, receiver) = channel();
        std::thread::spawn(move || {
            let progress = sender.clone();
            let result = detect_scene_cuts(
                &media_tool("ffmpeg"),
                &path,
                (searched.source_start, searched.source_duration),
                sensitivity,
                Some(&worker),
                |done| {
                    let _ = progress.send(Report::Progress(done));
                },
            )
            .map_err(|error| error.to_string());
            let _ = sender.send(Report::Done(result));
        });
        ui.set_feedback(format!("Detecting scene cuts in {name}…").into());
        *self.scene_cuts.borrow_mut() = Some(SceneCutsJob {
            searched,
            split: ui.get_scene_dialog_split(),
            name,
            receiver,
            cancellation,
            shown: 0,
        });
        Ok(())
    }

    /// Shows progress and makes the edit when the search ends; called from
    /// the poll loop.
    pub(super) fn poll_scene_cuts(&self, ui: &PrismStudio) {
        let finished = {
            let mut job = self.scene_cuts.borrow_mut();
            let Some(running) = job.as_mut() else {
                return;
            };
            let mut finished = None;
            while let Ok(report) = running.receiver.try_recv() {
                match report {
                    Report::Progress(done) => {
                        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
                        let percent = (done * 100.0).round() as u32;
                        if percent >= running.shown + 5 && percent < 100 {
                            running.shown = percent;
                            ui.set_feedback(
                                format!("Detecting scene cuts in {}… {percent}%", running.name)
                                    .into(),
                            );
                        }
                    }
                    Report::Done(result) => finished = Some(result),
                }
            }
            let Some(result) = finished else {
                return;
            };
            let Some(done) = job.take() else {
                return;
            };
            (done, result)
        };
        let (job, result) = finished;
        let outcome = result.and_then(|cuts| self.make_scene_cuts(ui, &job, &cuts));
        match outcome {
            Ok(message) => ui.set_feedback(message.into()),
            Err(reason) => ui.set_feedback(
                format!("Could not detect scene cuts in {}: {reason}", job.name).into(),
            ),
        }
    }

    /// Splits or marks the clip at `cuts` (source time) as one edit, when
    /// the clip is as it was; the message for the feedback line.
    fn make_scene_cuts(
        &self,
        ui: &PrismStudio,
        job: &SceneCutsJob,
        cuts: &[RationalTime],
    ) -> Result<String, String> {
        let commands = {
            let project = self.project.borrow();
            let project = project.as_ref().ok_or("the project is closed")?;
            let unchanged = project
                .sequences
                .get(&job.searched.sequence_id)
                .and_then(|sequence| {
                    sequence
                        .tracks
                        .iter()
                        .find(|track| track.id == job.searched.track_id)
                })
                .and_then(|track| {
                    track
                        .clips
                        .iter()
                        .find(|clip| clip.id == job.searched.clip_id)
                })
                .is_some_and(|clip| {
                    Searched::of(job.searched.sequence_id, job.searched.track_id, clip)
                        == job.searched
                });
            if !unchanged {
                return Err(
                    "the clip changed while it was searched; run Detect Scene Cuts again"
                        .to_owned(),
                );
            }
            let frame = project
                .sequence_frame_duration(job.searched.sequence_id)
                .ok_or("the sequence has no frame rate")?;
            let mut positions: Vec<RationalTime> = cuts
                .iter()
                .filter_map(|cut| timeline_position(&job.searched, *cut, frame))
                .collect();
            positions.dedup();
            if positions.is_empty() {
                return Ok(format!("No scene cuts found in {}", job.name));
            }
            cut_commands(project, &job.searched, &positions, job.split)?
        };
        let count = commands.len();
        let label = if job.split {
            "Split at scene cuts"
        } else {
            "Mark scene cuts"
        };
        self.commit_commands(ui, commands, label)?;
        Ok(if job.split {
            format!(
                "Split {} at {}",
                job.name,
                plural(count, "scene cut", "scene cuts")
            )
        } else {
            format!(
                "Added {} at scene cuts in {}",
                plural(count, "marker", "markers"),
                job.name
            )
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn searched(timeline_start: i64, source_start: i64, speed: RationalTime) -> Searched {
        Searched {
            sequence_id: SequenceId::new(),
            track_id: TrackId::new(),
            clip_id: ClipId::new(),
            timeline_start: RationalTime::from_integer(timeline_start),
            source_start: RationalTime::from_integer(source_start),
            source_duration: RationalTime::from_integer(4),
            speed,
        }
    }

    #[test]
    fn a_cut_lands_on_the_sequence_frame_showing_it() -> Result<(), Box<dyn std::error::Error>> {
        let frame = RationalTime::new(1, 30)?;
        // At 100%, from source 10 s placed at 2 s: source 11.5 s is at 3.5 s.
        let normal = searched(2, 10, NORMAL_SPEED);
        assert_eq!(
            timeline_position(&normal, RationalTime::new(23, 2)?, frame),
            Some(RationalTime::new(7, 2)?)
        );
        // At 50% the same cut is twice as far in: 2 + 3 s.
        let slow = searched(2, 10, RationalTime::new(1, 2)?);
        assert_eq!(
            timeline_position(&slow, RationalTime::new(23, 2)?, frame),
            Some(RationalTime::from_integer(5))
        );
        // Rounded to the nearest frame: 11.52 s is 3.52 s, frame 106 of 30.
        assert_eq!(
            timeline_position(&normal, RationalTime::new(1152, 100)?, frame),
            Some(RationalTime::new(106, 30)?)
        );
        // Not at the clip's edges, nor outside it.
        for edge in [10, 14, 9, 15] {
            assert_eq!(
                timeline_position(&normal, RationalTime::from_integer(edge), frame),
                None,
                "{edge}"
            );
        }
        Ok(())
    }
}

#[cfg(test)]
#[path = "scene_cuts_ui_tests.rs"]
mod ui_tests;
