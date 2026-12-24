//! Multicam in Studio (`docs/QUESTIONS.md`, "Multicam (#508)").
//!
//! New Multicam Source lines up 2 to 9 media files by timecode, by the In
//! points marked on them in the Source monitor, or by sound, and adds the
//! source to the project in one undoable step. Timecode and sound are read
//! in the background and can be cancelled. The source is listed at the top
//! of the Project panel; dropping it on the timeline, or Insert at
//! Playhead, places angle 1's picture with the sound angle's sound as one
//! linked multicam clip. Clip › Switch Angle and the keys 1 to 9 change the
//! angle of the multicam clip under the playhead; during playback they cut
//! to that angle at the playhead. The Program monitor's angle grid is in
//! `multicam_grid.rs`.

use super::active_sequence::ActiveSequence as _;
use super::link_edits;
use super::{NativeExportRuntime, PrismStudio, media_tool, source_length};
use prism_commands::{Command, EditPlacement};
use prism_core::{ClipId, LinkId, MediaAssetId, MulticamId, TrackId};
use prism_media::{
    FfmpegReferenceDecoder, FfprobeInspector, MediaProcessControl, delays_from_in_points,
    delays_from_sound, delays_from_timecode,
};
use prism_project::{MAX_ANGLES, MulticamAngle, MulticamSource, Project, TrackKind};
use prism_timeline::RationalTime;
use std::cell::RefCell;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::time::Duration;

/// A `dragging_media` value at or above this is multicam source
/// `value - MULTICAM_DRAG` being dragged, not a media item.
pub(super) const MULTICAM_DRAG: i32 = 1 << 24;

/// The multicam source a `dragging_media` value names, if it names one.
pub(super) fn dragged_source(dragging: i32) -> Option<usize> {
    dragging
        .checked_sub(MULTICAM_DRAG)
        .and_then(|index| usize::try_from(index).ok())
}

/// Clip › Switch Angle's commands, angle 1 to 9.
pub(super) const ANGLE_COMMANDS: [&str; MAX_ANGLES] = [
    "multicam.angle.1",
    "multicam.angle.2",
    "multicam.angle.3",
    "multicam.angle.4",
    "multicam.angle.5",
    "multicam.angle.6",
    "multicam.angle.7",
    "multicam.angle.8",
    "multicam.angle.9",
];

/// The keys that switch to angle 1 to 9.
pub(super) const ANGLE_KEYS: [&str; MAX_ANGLES] = ["1", "2", "3", "4", "5", "6", "7", "8", "9"];

/// How New Multicam Source lines its angles up.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum MulticamSync {
    /// The timecode each file's picture recorded.
    Timecode,
    /// An In point marked on the same moment in every angle.
    InPoints,
    /// Each file's sound, matched against angle 1's.
    Sound,
}

impl MulticamSync {
    /// Every method, in the order the dialog offers them.
    pub(crate) const ALL: [Self; 3] = [Self::Timecode, Self::InPoints, Self::Sound];

    /// The dialog's name for the method.
    pub(crate) const fn label(self) -> &'static str {
        match self {
            Self::Timecode => "Timecode",
            Self::InPoints => "In points",
            Self::Sound => "Sound",
        }
    }

    /// What the method needs, shown under the choice.
    pub(crate) const fn hint(self) -> &'static str {
        match self {
            Self::Timecode => "Uses the timecode each camera recorded.",
            Self::InPoints => {
                "Mark In on the same moment, such as a clap, in each angle in the Source monitor first."
            }
            Self::Sound => {
                "Matches each angle's sound to angle 1's within a minute either way. Every angle needs sound."
            }
        }
    }
}

/// New Multicam Source's dialog: the source's name, its angles in order
/// and how to line them up.
#[derive(Clone, Debug)]
pub(crate) struct MulticamDraft {
    pub(crate) name: String,
    pub(crate) angles: Vec<MediaAssetId>,
    pub(crate) sync: MulticamSync,
    /// Why Create did not work, shown in the dialog.
    pub(crate) error: String,
}

/// Angles being lined up by timecode or sound.
pub(super) struct MulticamSyncJob {
    receiver: mpsc::Receiver<Result<Vec<RationalTime>, String>>,
    cancelled: Arc<AtomicBool>,
    name: String,
    angles: Vec<MediaAssetId>,
    sync: MulticamSync,
}

/// Multicam state kept by the runtime.
#[derive(Default)]
pub(super) struct MulticamState {
    /// New Multicam Source's dialog, while it is open.
    pub(super) draft: RefCell<Option<MulticamDraft>>,
    /// Angles being lined up by timecode or sound in the background.
    pub(super) sync: RefCell<Option<MulticamSyncJob>>,
    /// The last In point marked on each media item in the Source monitor,
    /// for lining up angles by In points.
    pub(super) in_points: RefCell<HashMap<MediaAssetId, RationalTime>>,
    /// The Program monitor's angle grid.
    pub(super) grid: super::multicam_grid::AngleGrid,
}

/// How long lining angles up by sound may take before it gives up.
const SOUND_TIMEOUT: Duration = Duration::from_secs(600);

/// A media item's file name, for menus and feedback.
pub(crate) fn media_name(project: &Project, media: MediaAssetId) -> String {
    project.media.get(&media).map_or_else(String::new, |asset| {
        Path::new(&asset.source_path).file_name().map_or_else(
            || asset.source_path.clone(),
            |name| name.to_string_lossy().into_owned(),
        )
    })
}

/// Media items that can be multicam angles: files, not sequences or
/// adjustment layers.
pub(crate) fn angle_candidates(project: &Project) -> Vec<MediaAssetId> {
    project
        .media
        .values()
        .filter(|asset| !asset.is_nested_sequence() && !asset.is_adjustment_layer())
        .map(|asset| asset.id)
        .collect()
}

/// The multicam source at `index` in the Project panel's list.
fn source_at(project: &Project, index: usize) -> Result<&MulticamSource, String> {
    project
        .multicam_sources()
        .nth(index)
        .ok_or_else(|| "That multicam source is no longer in the project".to_owned())
}

/// The multicam clip that Switch Angle changes at `time`: the selected clip
/// when it is a multicam clip there, else the multicam picture clip on the
/// highest video track, else a multicam sound clip. Returns its track and
/// clip and its source and current angle.
pub(crate) fn clip_to_switch(
    project: &Project,
    time: RationalTime,
    selected: Option<ClipId>,
) -> Option<(TrackId, ClipId, MulticamId, usize)> {
    let sequence = project.active_sequence()?;
    let mut found: Vec<(TrackKind, TrackId, ClipId, MulticamId, usize)> = Vec::new();
    for track in &sequence.tracks {
        for clip in &track.clips {
            let covers =
                clip.timeline_start <= time && clip.timeline_end().is_ok_and(|end| time < end);
            if let (true, Some(angle)) = (covers, project.clip_angle(clip.id)) {
                found.push((track.kind, track.id, clip.id, angle.source, angle.angle));
            }
        }
    }
    let pick = selected
        .and_then(|selected| found.iter().find(|entry| entry.2 == selected))
        .or_else(|| found.iter().rev().find(|entry| entry.0 == TrackKind::Video))
        .or_else(|| found.first())?;
    Some((pick.1, pick.2, pick.3, pick.4))
}

/// The commands that place `source` at `start`: angle 1's picture and the
/// sound angle's sound, linked, overwriting what is there, as one multicam
/// clip. It covers the time every angle was recording, so it can switch to
/// any of them. `lengths` gives each angle file's length.
fn place_commands(
    project: &Project,
    source: &MulticamSource,
    start: RationalTime,
    targets: &[TrackId],
    lengths: &[Option<RationalTime>],
) -> Result<Vec<Command>, String> {
    let sequence = project.active_sequence().ok_or("Open a sequence first")?;
    let sound = source.sound_angle.unwrap_or(0);
    let (Some(picture_angle), Some(sound_angle)) =
        (source.angles.first(), source.angles.get(sound))
    else {
        return Err("The multicam source has no angles".to_owned());
    };
    let length = |angle: usize| {
        lengths
            .get(angle)
            .copied()
            .flatten()
            .ok_or_else(|| format!("Angle {} has no length: is it a still picture?", angle + 1))
    };
    let time = |result: Result<RationalTime, prism_timeline::TimeError>| {
        result.map_err(|error| error.to_string())
    };
    // From where every angle is recording, for as long as all are, so the
    // clip can switch to any angle.
    let mut picture_start = RationalTime::ZERO;
    for angle in &source.angles {
        picture_start = picture_start.max(time(angle.delay.checked_sub(picture_angle.delay))?);
    }
    let mut duration: Option<RationalTime> = None;
    for index in 0..source.angles.len() {
        let start = source
            .matching_time(0, index, picture_start)
            .ok_or("The angles were not recording together")?;
        let left = time(length(index)?.checked_sub(start))?;
        duration = Some(duration.map_or(left, |duration| duration.min(left)));
    }
    let duration = duration.unwrap_or(RationalTime::ZERO);
    if !duration.is_positive() {
        return Err("The angles never all record at the same time".to_owned());
    }
    let sound_start = source
        .matching_time(0, sound, picture_start)
        .ok_or("The sound angle was not recording")?;
    let (video, _, _) = super::media_stream_summary(project, picture_angle.media_id);
    let (_, audio, _) = super::media_stream_summary(project, sound_angle.media_id);
    if !video && !audio {
        return Err("Angle 1 has no picture and the sound angle has no sound".to_owned());
    }
    let mut commands = Vec::new();
    let destinations =
        super::source_edit_destinations(sequence, video, audio, targets, &mut commands)?;
    let kinds = [(video, TrackKind::Video), (audio, TrackKind::Audio)]
        .into_iter()
        .filter_map(|(wanted, kind)| wanted.then_some(kind));
    let placements: Vec<EditPlacement> = destinations
        .iter()
        .zip(kinds)
        .map(|(track_id, kind)| {
            let (media_id, source_start) = if kind == TrackKind::Video {
                (picture_angle.media_id, picture_start)
            } else {
                (sound_angle.media_id, sound_start)
            };
            EditPlacement {
                track_id: *track_id,
                clip_id: ClipId::new(),
                media_id,
                source_start,
                source_duration: duration,
            }
        })
        .collect();
    let end = time(start.checked_add(duration))?;
    // The picture makes the clip a multicam clip; its sound follows when
    // the source's sound follows the picture.
    let angle_clip = placements
        .first()
        .map(|placement| (placement.track_id, placement.clip_id));
    commands.push(Command::OverwriteEdit {
        sequence_id: sequence.id,
        time: start,
        split_ids: link_edits::overwrite_split_ids(sequence, &destinations, start, end),
        link_id: (placements.len() >= 2).then(LinkId::new),
        placements,
    });
    if let Some((track_id, clip_id)) = angle_clip {
        commands.push(Command::SetClipAngle {
            sequence_id: sequence.id,
            track_id,
            clip_id,
            multicam_id: source.id,
            angle: if video { 0 } else { sound },
        });
    }
    Ok(commands)
}

impl NativeExportRuntime {
    /// The `multicam.*` commands:
    /// - `multicam.new` opens New Multicam Source, `multicam.create` makes
    ///   the source it describes and `multicam.cancel` stops lining up.
    /// - `multicam.angle.N` switches the clip under the playhead to angle N.
    /// - `multicam.insert.I` places source I at the playhead,
    ///   `multicam.sound.I.N` keeps its sound on angle N (0: follows the
    ///   picture) and `multicam.remove.I` removes it.
    pub(super) fn multicam_command(&self, command: &str, ui: &PrismStudio) -> Result<(), String> {
        let index = |rest: &str| {
            rest.parse::<usize>()
                .map_err(|_| format!("Unknown command: {command}"))
        };
        match command {
            "multicam.new" => self.open_multicam_dialog(ui),
            "multicam.create" => self.create_multicam(ui),
            "multicam.toggle_grid" => {
                let shown = !self.multicam.grid.shown.get();
                self.multicam.grid.shown.set(shown);
                ui.set_feedback(
                    if shown {
                        "Program shows every angle beside the picture over a multicam clip"
                    } else {
                        "Program shows the picture only"
                    }
                    .into(),
                );
                Ok(())
            }
            "multicam.close" => {
                self.multicam.draft.borrow_mut().take();
                Ok(())
            }
            "multicam.cancel" => {
                let job = self.multicam.sync.borrow_mut().take();
                let job = job.ok_or("No multicam angles are being lined up")?;
                job.cancelled.store(true, Ordering::Release);
                ui.set_feedback("Stopped lining up the multicam angles".into());
                Ok(())
            }
            _ => {
                if let Some(angle) = command.strip_prefix("multicam.angle.") {
                    let angle = index(angle)?
                        .checked_sub(1)
                        .ok_or_else(|| "Angles count from 1".to_owned())?;
                    self.switch_angle(ui, angle)
                } else if let Some(source) = command.strip_prefix("multicam.insert.") {
                    self.insert_multicam(ui, index(source)?)
                } else if let Some(rest) = command.strip_prefix("multicam.sound.") {
                    let (source, angle) = rest
                        .split_once('.')
                        .ok_or_else(|| format!("Unknown command: {command}"))?;
                    self.set_multicam_sound(ui, index(source)?, index(angle)?.checked_sub(1))
                } else if let Some(source) = command.strip_prefix("multicam.remove.") {
                    self.remove_multicam(ui, index(source)?)
                } else {
                    Err(format!("Unknown command: {command}"))
                }
            }
        }
    }

    /// Opens New Multicam Source with the selected media item as angle 1.
    fn open_multicam_dialog(&self, ui: &PrismStudio) -> Result<(), String> {
        let project = self.project.borrow();
        let project = project.as_ref().ok_or("Open a project first")?;
        let candidates = angle_candidates(project);
        if candidates.len() < 2 {
            return Err("Import at least two camera files first".to_owned());
        }
        let angles = self
            .selected_media_id(ui)
            .ok()
            .filter(|media| candidates.contains(media))
            .into_iter()
            .collect();
        *self.multicam.draft.borrow_mut() = Some(MulticamDraft {
            name: format!("Multicam {}", project.multicam_sources().count() + 1),
            angles,
            sync: MulticamSync::Timecode,
            error: String::new(),
        });
        Ok(())
    }

    /// Makes the source the dialog describes: at once by In points, in the
    /// background by timecode or sound. A problem stays in the dialog.
    fn create_multicam(&self, ui: &PrismStudio) -> Result<(), String> {
        let Some(draft) = self.multicam.draft.borrow().clone() else {
            return Err("New Multicam Source is not open".to_owned());
        };
        let started = self.start_multicam(ui, &draft);
        match started {
            Ok(()) => {
                self.multicam.draft.borrow_mut().take();
                Ok(())
            }
            Err(error) => {
                if let Some(open) = self.multicam.draft.borrow_mut().as_mut() {
                    open.error.clone_from(&error);
                }
                Err(error)
            }
        }
    }

    fn start_multicam(&self, ui: &PrismStudio, draft: &MulticamDraft) -> Result<(), String> {
        let name = draft.name.trim().to_owned();
        if name.is_empty() {
            return Err("Name the multicam source".to_owned());
        }
        if !(2..=MAX_ANGLES).contains(&draft.angles.len()) {
            return Err(format!("Choose 2 to {MAX_ANGLES} angles"));
        }
        let paths: Vec<PathBuf> = {
            let project = self.project.borrow();
            let project = project.as_ref().ok_or("Open a project first")?;
            draft
                .angles
                .iter()
                .enumerate()
                .map(|(index, media)| {
                    let path = project
                        .media
                        .get(media)
                        .map(|asset| PathBuf::from(&asset.source_path))
                        .ok_or_else(|| {
                            format!("Angle {} is no longer in the project", index + 1)
                        })?;
                    if path.is_file() {
                        Ok(path)
                    } else {
                        Err(format!("Angle {} is offline: relink it first", index + 1))
                    }
                })
                .collect::<Result<_, String>>()?
        };
        if draft.sync == MulticamSync::InPoints {
            let points = self.multicam.in_points.borrow();
            let in_points = draft
                .angles
                .iter()
                .enumerate()
                .map(|(index, media)| {
                    points.get(media).copied().ok_or_else(|| {
                        format!(
                            "Angle {} has no In point: open it in the Source monitor and mark In on the shared moment",
                            index + 1
                        )
                    })
                })
                .collect::<Result<Vec<_>, String>>()?;
            let delays = delays_from_in_points(&in_points).map_err(|error| error.to_string())?;
            return self.add_multicam(ui, &name, &draft.angles, &delays, draft.sync);
        }
        if self.multicam.sync.borrow().is_some() {
            return Err("Angles are already being lined up; wait or cancel it".to_owned());
        }
        let cancelled = Arc::new(AtomicBool::new(false));
        let worker_cancelled = Arc::clone(&cancelled);
        let (sender, receiver) = mpsc::channel();
        let sync = draft.sync;
        std::thread::spawn(move || {
            let result = if sync == MulticamSync::Timecode {
                let inspector = FfprobeInspector::new(media_tool("ffprobe"));
                paths
                    .iter()
                    .enumerate()
                    .map(|(index, path)| {
                        inspector.inspect(path).map_err(|error| {
                            format!("Angle {} could not be read: {error}", index + 1)
                        })
                    })
                    .collect::<Result<Vec<_>, String>>()
                    .and_then(|files| {
                        delays_from_timecode(&files).map_err(|error| error.to_string())
                    })
            } else {
                let files: Vec<&Path> = paths.iter().map(PathBuf::as_path).collect();
                delays_from_sound(
                    &FfmpegReferenceDecoder::new(media_tool("ffmpeg")),
                    &files,
                    MediaProcessControl {
                        timeout: SOUND_TIMEOUT,
                        cancelled: &worker_cancelled,
                    },
                )
                .map_err(|error| error.to_string())
            };
            let _ = sender.send(result);
        });
        let count = draft.angles.len();
        *self.multicam.sync.borrow_mut() = Some(MulticamSyncJob {
            receiver,
            cancelled,
            name,
            angles: draft.angles.clone(),
            sync,
        });
        ui.set_feedback(
            format!(
                "Lining up {count} angles by {}…",
                sync.label().to_lowercase()
            )
            .into(),
        );
        Ok(())
    }

    /// Adds a source of `angles` with `delays`, undoably.
    fn add_multicam(
        &self,
        ui: &PrismStudio,
        name: &str,
        angles: &[MediaAssetId],
        delays: &[RationalTime],
        sync: MulticamSync,
    ) -> Result<(), String> {
        let source = MulticamSource {
            id: MulticamId::new(),
            name: name.to_owned(),
            angles: angles
                .iter()
                .zip(delays)
                .map(|(media_id, delay)| MulticamAngle {
                    media_id: *media_id,
                    delay: *delay,
                })
                .collect(),
            sound_angle: None,
        };
        self.commit_commands(
            ui,
            vec![Command::CreateMulticamSource { source }],
            "New Multicam Source",
        )?;
        ui.set_feedback(
            format!(
                "Made {name}: {} angles lined up by {}. Drag it from the Project panel to the timeline",
                angles.len(),
                sync.label().to_lowercase()
            )
            .into(),
        );
        Ok(())
    }

    /// Finishes lining up angles; called from the poll loop.
    pub(super) fn poll_multicam_sync(&self, ui: &PrismStudio) {
        let result = match self.multicam.sync.borrow().as_ref() {
            Some(job) => match job.receiver.try_recv() {
                Ok(result) => result,
                Err(mpsc::TryRecvError::Empty) => return,
                Err(mpsc::TryRecvError::Disconnected) => {
                    Err("Lining up the angles stopped".to_owned())
                }
            },
            None => return,
        };
        let Some(job) = self.multicam.sync.borrow_mut().take() else {
            return;
        };
        let added = result
            .and_then(|delays| self.add_multicam(ui, &job.name, &job.angles, &delays, job.sync));
        if let Err(error) = added {
            ui.set_feedback(format!("Could not make {}: {error}", job.name).into());
        }
    }

    /// Places multicam source `index` where it was dropped: `ratio` is the
    /// share of the sequence under the pointer and `row` the track row.
    pub(super) fn drop_multicam(
        &self,
        ui: &PrismStudio,
        index: usize,
        ratio: f32,
        row: i32,
    ) -> Result<(), String> {
        let (start, targets) = {
            let project = self.project.borrow();
            let project = project.as_ref().ok_or("Open a project first")?;
            let sequence = project.active_sequence().ok_or("Open a sequence first")?;
            super::media_drop::drop_point(sequence, self.frame_duration(), ratio, row)?
        };
        self.place_multicam(ui, index, start, &targets)
    }

    /// Places multicam source `index` at the playhead.
    fn insert_multicam(&self, ui: &PrismStudio, index: usize) -> Result<(), String> {
        self.place_multicam(ui, index, self.playhead.get(), &[])
    }

    fn place_multicam(
        &self,
        ui: &PrismStudio,
        index: usize,
        start: RationalTime,
        targets: &[TrackId],
    ) -> Result<(), String> {
        let (commands, name, length) = {
            let project = self.project.borrow();
            let project = project.as_ref().ok_or("Open a project first")?;
            let source = source_at(project, index)?;
            let lengths = source
                .angles
                .iter()
                .map(|angle| {
                    let path = project
                        .media
                        .get(&angle.media_id)
                        .map(|asset| PathBuf::from(&asset.source_path))
                        .filter(|path| path.is_file());
                    path.map_or(Ok(None), |path| source_length(&path))
                })
                .collect::<Result<Vec<_>, String>>()?;
            let commands = place_commands(project, source, start, targets, &lengths)?;
            let length = commands.iter().find_map(|command| match command {
                Command::OverwriteEdit { placements, .. } => placements
                    .first()
                    .map(|placement| placement.source_duration),
                _ => None,
            });
            (commands, source.name.clone(), length)
        };
        self.commit_commands(ui, commands, "Place multicam source")?;
        ui.set_selected_clip_index(-1);
        self.update_inspector(ui);
        if let Some(end) = length.and_then(|length| start.checked_add(length).ok()) {
            self.seek_time(ui, end);
        }
        ui.set_feedback(
            format!(
                "Placed {name} at {}: press 1 to 9 to switch angle",
                self.display_timecode(start)
            )
            .into(),
        );
        Ok(())
    }

    /// The selected clip's ID, if one is selected.
    fn selected_clip_id(&self, ui: &PrismStudio) -> Option<ClipId> {
        let index = usize::try_from(ui.get_selected_clip_index()).ok()?;
        self.project
            .borrow()
            .as_ref()?
            .active_sequence()?
            .tracks
            .iter()
            .flat_map(|track| &track.clips)
            .nth(index)
            .map(|clip| clip.id)
    }

    /// For Clip › Switch Angle: the angle names of the clip under the
    /// playhead and its current angle.
    pub(crate) fn switch_angle_menu(&self, ui: &PrismStudio) -> Option<(Vec<String>, usize)> {
        let selected = self.selected_clip_id(ui);
        let project = self.project.borrow();
        let project = project.as_ref()?;
        let (_, _, source, angle) = clip_to_switch(project, self.playhead.get(), selected)?;
        let source = project.multicam_source(source)?;
        let names = source
            .angles
            .iter()
            .map(|angle| media_name(project, angle.media_id))
            .collect();
        Some((names, angle))
    }

    /// Switches the multicam clip under the playhead to `angle`, counted
    /// from 0. During playback it cuts instead: the clip splits at the
    /// playhead's frame and the part after it switches, in one undo step.
    pub(super) fn switch_angle(&self, ui: &PrismStudio, angle: usize) -> Result<(), String> {
        let selected = self.selected_clip_id(ui);
        let playing = self.playing.get();
        let cut_at = self
            .playhead
            .get()
            .snap_to_grid(self.frame_duration())
            .map_err(|error| error.to_string())?;
        let (commands, name) = {
            let project = self.project.borrow();
            let project = project.as_ref().ok_or("Open a project first")?;
            let sequence = project.active_sequence().ok_or("Open a sequence first")?;
            let (track_id, clip_id, source_id, current) =
                clip_to_switch(project, self.playhead.get(), selected)
                    .ok_or("No multicam clip is under the playhead")?;
            let source = project
                .multicam_source(source_id)
                .ok_or("The clip's multicam source is missing")?;
            let target = source.angles.get(angle).ok_or_else(|| {
                format!(
                    "{} has {} angles, not {}",
                    source.name,
                    source.angles.len(),
                    angle + 1
                )
            })?;
            if current == angle {
                ui.set_feedback(format!("Already on angle {}", angle + 1).into());
                return Ok(());
            }
            let mut commands = Vec::new();
            let mut switched = clip_id;
            let clip = sequence
                .tracks
                .iter()
                .filter(|track| track.id == track_id)
                .flat_map(|track| &track.clips)
                .find(|clip| clip.id == clip_id);
            if let Some(clip) = clip.filter(|clip| {
                playing
                    && clip.timeline_start < cut_at
                    && clip.timeline_end().is_ok_and(|end| cut_at < end)
            }) {
                let split = link_edits::split_command(project, sequence, track_id, clip, cut_at);
                if let Command::SplitClip { right_clip_id, .. } = &split {
                    switched = *right_clip_id;
                }
                commands.push(split);
            }
            commands.push(Command::SetClipAngle {
                sequence_id: sequence.id,
                track_id,
                clip_id: switched,
                multicam_id: source_id,
                angle,
            });
            (commands, media_name(project, target.media_id))
        };
        let cut = commands.len() > 1;
        self.commit_commands(
            ui,
            commands,
            if cut { "Multicam cut" } else { "Switch Angle" },
        )?;
        self.update_inspector(ui);
        ui.set_feedback(
            if cut {
                format!(
                    "Cut to angle {} · {name} at {}",
                    angle + 1,
                    self.display_timecode(cut_at)
                )
            } else {
                format!("Angle {} · {name}", angle + 1)
            }
            .into(),
        );
        Ok(())
    }

    /// Keeps source `index`'s sound on `angle` (from 0), or lets it follow
    /// the picture when `None`.
    fn set_multicam_sound(
        &self,
        ui: &PrismStudio,
        index: usize,
        angle: Option<usize>,
    ) -> Result<(), String> {
        let (id, name) = {
            let project = self.project.borrow();
            let project = project.as_ref().ok_or("Open a project first")?;
            let source = source_at(project, index)?;
            (source.id, source.name.clone())
        };
        self.commit_commands(
            ui,
            vec![Command::SetMulticamSound {
                id,
                sound_angle: angle,
            }],
            "Multicam sound",
        )?;
        ui.set_feedback(
            angle
                .map_or_else(
                    || format!("{name}'s sound follows the picture"),
                    |angle| format!("{name}'s sound stays on angle {}", angle + 1),
                )
                .into(),
        );
        Ok(())
    }

    /// Removes multicam source `index`; refused while clips use it.
    fn remove_multicam(&self, ui: &PrismStudio, index: usize) -> Result<(), String> {
        let (id, name) = {
            let project = self.project.borrow();
            let project = project.as_ref().ok_or("Open a project first")?;
            let source = source_at(project, index)?;
            (source.id, source.name.clone())
        };
        self.commit_commands(
            ui,
            vec![Command::RemoveMulticamSource { id }],
            "Remove multicam source",
        )?;
        ui.set_feedback(format!("Removed {name}").into());
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::{MULTICAM_DRAG, dragged_source};

    #[test]
    fn a_multicam_drag_is_told_apart_from_media() {
        assert_eq!(dragged_source(MULTICAM_DRAG + 2), Some(2));
        assert_eq!(dragged_source(5), None);
        assert_eq!(dragged_source(-1), None);
    }
}
