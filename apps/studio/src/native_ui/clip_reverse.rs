//! Clip › Reverse (`docs/QUESTIONS.md`, "Reverse clips"). A reversed clip
//! points at a reversed render of its source, kept in the project cache as
//! `reversed/<original media ID>.mov` and added to the project as its own
//! media item. Reverse points the clip and its linked partners at it with a
//! mirrored source range; Reverse on a reversed clip points them back. The
//! render runs once per source, in the background, and can be cancelled.

use super::{NativeExportRuntime, PrismStudio, link_edits, media_tool};
use crate::native_ui::active_sequence::ActiveSequence as _;
use prism_commands::{ClipRef, Command};
use prism_core::{MediaAssetId, SequenceId};
use prism_media::{FfmpegReverseRenderer, FfprobeInspector, ReverseRequest, StreamKind};
use prism_project::Project;
use prism_timeline::RationalTime;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;

/// A reversed render in progress.
pub(super) struct ReverseJob {
    receiver: mpsc::Receiver<ReverseUpdate>,
    cancelled: Arc<AtomicBool>,
    original: MediaAssetId,
    clips: Vec<ClipRef>,
}

enum ReverseUpdate {
    Progress(f32),
    Done(Result<PathBuf, String>),
}

/// The selected clip and its linked partners, with their sequence and media.
struct Group {
    sequence_id: SequenceId,
    media_id: MediaAssetId,
    clips: Vec<ClipRef>,
}

fn group(project: &Project, index: i32) -> Result<Group, String> {
    let sequence = project.active_sequence().ok_or("Open a sequence first")?;
    let (track, clip) = sequence
        .tracks
        .iter()
        .flat_map(|track| track.clips.iter().map(move |clip| (track, clip)))
        .nth(usize::try_from(index).map_err(|_| "Select a clip first")?)
        .ok_or("Select a clip first")?;
    let mut clips = vec![ClipRef {
        track_id: track.id,
        clip_id: clip.id,
    }];
    clips.extend(
        link_edits::linked_peers(project, sequence, clip.id)
            .into_iter()
            .filter(|(_, peer)| peer.media_id == clip.media_id)
            .map(|(track_id, peer)| ClipRef {
                track_id,
                clip_id: peer.id,
            }),
    );
    Ok(Group {
        sequence_id: sequence.id,
        media_id: clip.media_id,
        clips,
    })
}

/// The file's exact length and whether it has picture and sound.
fn probe(path: &Path) -> Result<(RationalTime, bool, bool), String> {
    if prism_media::is_still_image(path) {
        return Err("A still image has nothing to reverse".to_owned());
    }
    let metadata = FfprobeInspector::new(media_tool("ffprobe"))
        .inspect(path)
        .map_err(|error| format!("Could not read the source: {error}"))?;
    let video = metadata
        .streams
        .iter()
        .any(|stream| matches!(stream.kind, StreamKind::Video(_)));
    let audio = metadata
        .streams
        .iter()
        .any(|stream| matches!(stream.kind, StreamKind::Audio(_)));
    let length = metadata
        .duration
        .filter(|length| length.is_positive())
        .ok_or("The source has no length to reverse")?;
    Ok((length, video, audio))
}

/// The original media a reversed render was made from, read from its name.
fn original_of(
    project: &Project,
    media_id: MediaAssetId,
    reversed_dir: &Path,
) -> Option<MediaAssetId> {
    let asset = project.media.get(&media_id)?;
    let path = Path::new(&asset.source_path);
    if path.parent()? != reversed_dir {
        return None;
    }
    let stem = path.file_stem()?.to_str()?;
    project
        .media
        .keys()
        .find(|id| id.as_uuid().to_string() == stem)
        .copied()
}

/// Commands that point `clips` at `media_id` with each source range mirrored
/// in a file of `length` (`start' = length - start - duration`); a held
/// frame is mirrored the same way, one frame earlier.
fn mirror_commands(
    project: &Project,
    sequence_id: SequenceId,
    clips: &[ClipRef],
    media_id: MediaAssetId,
    length: RationalTime,
    frame: RationalTime,
) -> Result<Vec<Command>, String> {
    let sequence = project
        .sequences
        .get(&sequence_id)
        .ok_or("Open a sequence first")?;
    let mut commands = Vec::new();
    for target in clips {
        let clip = sequence
            .tracks
            .iter()
            .flat_map(|track| &track.clips)
            .find(|clip| clip.id == target.clip_id)
            .ok_or("A clip to reverse is no longer on the timeline")?;
        let mirrored = length
            .checked_sub(clip.source_start)
            .and_then(|rest| rest.checked_sub(clip.source_duration))
            .map_err(|error| error.to_string())?;
        if mirrored.is_negative() {
            return Err("The clip reaches past the end of its source".to_owned());
        }
        commands.push(Command::SetClipSource {
            sequence_id,
            track_id: target.track_id,
            clip_id: target.clip_id,
            media_id,
            source_start: mirrored,
        });
        if let Some(hold) = project.clip_hold(target.clip_id) {
            let held = length
                .checked_sub(hold)
                .and_then(|rest| rest.checked_sub(frame))
                .map_err(|error| error.to_string())?
                .max(RationalTime::ZERO);
            commands.push(Command::SetClipHold {
                sequence_id,
                track_id: target.track_id,
                clip_id: target.clip_id,
                hold: Some(held),
            });
        }
    }
    Ok(commands)
}

impl NativeExportRuntime {
    fn reversed_dir(&self) -> Result<PathBuf, String> {
        self.cache_root()
            .map(|root| root.join("reversed"))
            .ok_or_else(|| "Save the project first".to_owned())
    }

    /// `clip.reverse` toggles the selected clip's direction;
    /// `clip.reverse_cancel` stops a render in progress.
    pub(super) fn reverse_command(&self, command: &str, ui: &PrismStudio) -> Result<(), String> {
        if command == "clip.reverse_cancel" {
            let job = self.clip_reverse.borrow_mut().take();
            let job = job.ok_or("No reverse is rendering")?;
            job.cancelled.store(true, Ordering::Release);
            ui.set_feedback("Cancelled the reverse".into());
            return Ok(());
        }
        if self.clip_reverse.borrow().is_some() {
            return Err("A reverse is already rendering; wait or cancel it".to_owned());
        }
        let reversed_dir = self.reversed_dir()?;
        let (target, original, source) = {
            let project = self.project.borrow();
            let project = project.as_ref().ok_or("Open a project first")?;
            let target = group(project, ui.get_selected_clip_index())?;
            let original = original_of(project, target.media_id, &reversed_dir);
            let source = project
                .media
                .get(&original.unwrap_or(target.media_id))
                .map(|asset| PathBuf::from(&asset.source_path))
                .ok_or("The clip's media is unavailable")?;
            (target, original, source)
        };
        let (length, video, audio) = probe(&source)?;
        if let Some(original) = original {
            // Already reversed: point it back at the original.
            return self.point_at(
                ui,
                &target.clips,
                target.sequence_id,
                (original, None),
                length,
                "Clip plays forwards again",
            );
        }
        let output = reversed_dir.join(format!("{}.mov", target.media_id.as_uuid()));
        if output.is_file() {
            let reversed = self.reversed_media(&output);
            return self.point_at(
                ui,
                &target.clips,
                target.sequence_id,
                reversed,
                length,
                "Clip plays in reverse",
            );
        }
        std::fs::create_dir_all(&reversed_dir).map_err(|error| error.to_string())?;
        let request = ReverseRequest {
            source,
            output,
            duration: length,
            video,
            audio,
        };
        let cancelled = Arc::new(AtomicBool::new(false));
        let worker_cancelled = Arc::clone(&cancelled);
        let (sender, receiver) = mpsc::channel();
        std::thread::spawn(move || {
            let progress = sender.clone();
            let result = FfmpegReverseRenderer::new(media_tool("ffmpeg"))
                .render(&request, &worker_cancelled, |done| {
                    let _ = progress.send(ReverseUpdate::Progress(done));
                })
                .map_err(|error| error.to_string());
            let _ = sender.send(ReverseUpdate::Done(result));
        });
        *self.clip_reverse.borrow_mut() = Some(ReverseJob {
            receiver,
            cancelled,
            original: target.media_id,
            clips: target.clips,
        });
        ui.set_feedback("Rendering the reversed clip… 0%".into());
        Ok(())
    }

    /// The project media item for a reversed render, with the command that
    /// adds it when it is not in the project yet.
    fn reversed_media(&self, output: &Path) -> (MediaAssetId, Option<Command>) {
        let path = output.display().to_string();
        let existing = self.project.borrow().as_ref().and_then(|project| {
            project
                .media
                .values()
                .find(|asset| asset.source_path == path)
                .map(|asset| asset.id)
        });
        if let Some(media_id) = existing {
            return (media_id, None);
        }
        let media_id = MediaAssetId::new();
        (
            media_id,
            Some(Command::ImportMedia {
                id: media_id,
                source_path: path,
            }),
        )
    }

    /// Points `clips` at `media_id` (adding it first with `import`), mirrored,
    /// in one undoable step.
    #[allow(clippy::too_many_arguments)]
    fn point_at(
        &self,
        ui: &PrismStudio,
        clips: &[ClipRef],
        sequence_id: SequenceId,
        (media_id, import): (MediaAssetId, Option<Command>),
        length: RationalTime,
        feedback: &str,
    ) -> Result<(), String> {
        let mut commands: Vec<Command> = import.into_iter().collect();
        {
            let project = self.project.borrow();
            let project = project.as_ref().ok_or("Open a project first")?;
            commands.extend(mirror_commands(
                project,
                sequence_id,
                clips,
                media_id,
                length,
                self.frame_duration(),
            )?);
        }
        self.commit_commands(ui, commands, "Reverse clip")?;
        ui.set_feedback(feedback.into());
        Ok(())
    }

    /// Reports render progress and finishes a reverse; called from the poll
    /// loop.
    pub(super) fn poll_clip_reverse(&self, ui: &PrismStudio) {
        let mut finished = None;
        if let Some(job) = self.clip_reverse.borrow().as_ref() {
            while let Ok(update) = job.receiver.try_recv() {
                match update {
                    ReverseUpdate::Progress(done) => {
                        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
                        let percent = (done * 100.0).round() as u32;
                        ui.set_feedback(format!("Rendering the reversed clip… {percent}%").into());
                    }
                    ReverseUpdate::Done(result) => finished = Some(result),
                }
            }
        }
        let Some(result) = finished else {
            return;
        };
        let Some(job) = self.clip_reverse.borrow_mut().take() else {
            return;
        };
        let outcome = result.and_then(|output| {
            let source = self
                .project
                .borrow()
                .as_ref()
                .and_then(|project| project.media.get(&job.original))
                .map(|asset| PathBuf::from(&asset.source_path))
                .ok_or("The original media is gone")?;
            let (length, ..) = probe(&source)?;
            let reversed = self.reversed_media(&output);
            let sequence_id = self
                .project
                .borrow()
                .as_ref()
                .and_then(|project| project.active_sequence_key().copied())
                .ok_or("Open a sequence first")?;
            self.point_at(
                ui,
                &job.clips,
                sequence_id,
                reversed,
                length,
                "Clip plays in reverse",
            )
        });
        if let Err(error) = outcome {
            ui.set_feedback(format!("Could not reverse the clip: {error}").into());
        }
    }
}
