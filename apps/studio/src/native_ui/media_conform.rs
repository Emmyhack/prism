//! File › Conform Frame Rate (`docs/QUESTIONS.md`, "Variable frame rate").
//! A variable-frame-rate recording is copied at a constant rate, kept in the
//! project cache as `conformed/<media ID>-<count>_<scale>.mov`, and the media
//! item is relinked to the copy in one undoable step, so every clip of it
//! uses the copy in preview, playback and export. Conform to Sequence Rate
//! does the same at the active sequence's rate, for any video. The copy is
//! made once per source and rate, in the background, and can be cancelled.

use super::{NativeExportRuntime, PrismStudio, media_tool};
use prism_commands::Command;
use prism_core::MediaAssetId;
use prism_media::{
    ConformRequest, FfmpegConformer, FfprobeInspector, FrameRateEvidence, StreamKind, conform_rate,
};
use prism_timeline::RationalTime;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;

/// A conform in progress.
pub(super) struct ConformJob {
    receiver: mpsc::Receiver<Result<PathBuf, String>>,
    cancelled: Arc<AtomicBool>,
    media_id: MediaAssetId,
}

/// What a source's picture needs to be conformed: its own rate and whether
/// it is variable, and whether it has sound.
struct Source {
    rate: Option<RationalTime>,
    variable: bool,
    audio: bool,
}

fn probe(path: &Path) -> Result<Source, String> {
    if prism_media::is_still_image(path) {
        return Err("A still image has no frame rate to conform".to_owned());
    }
    let metadata = FfprobeInspector::new(media_tool("ffprobe"))
        .inspect(path)
        .map_err(|error| format!("Could not read the source: {error}"))?;
    let video = metadata
        .streams
        .iter()
        .find_map(|stream| match &stream.kind {
            StreamKind::Video(video) => Some(video),
            _ => None,
        })
        .ok_or("The media has no picture to conform")?;
    Ok(Source {
        rate: conform_rate(video.nominal_frame_rate, video.average_frame_rate),
        variable: video.frame_rate_evidence == FrameRateEvidence::VariableLikely,
        audio: metadata
            .streams
            .iter()
            .any(|stream| matches!(stream.kind, StreamKind::Audio(_))),
    })
}

/// `rate` as text for feedback, e.g. "29.97 fps".
fn rate_text(rate: RationalTime) -> String {
    let text = format!("{:.3}", rate.as_seconds_f64());
    format!("{} fps", text.trim_end_matches('0').trim_end_matches('.'))
}

impl NativeExportRuntime {
    /// `media.conform` copies the selected variable-frame-rate media at its
    /// own standard rate; `media.conform_sequence` at the active sequence's
    /// rate; `media.conform_cancel` stops a conform in progress.
    pub(super) fn conform_command(&self, command: &str, ui: &PrismStudio) -> Result<(), String> {
        if command == "media.conform_cancel" {
            let job = self.media_conform.borrow_mut().take();
            let job = job.ok_or("No conform is running")?;
            job.cancelled.store(true, Ordering::Release);
            ui.set_feedback("Cancelled the conform".into());
            return Ok(());
        }
        if self.media_conform.borrow().is_some() {
            return Err("A conform is already running; wait or cancel it".to_owned());
        }
        let folder = self
            .cache_root()
            .map(|root| root.join("conformed"))
            .ok_or("Save the project first")?;
        let media_id = self.selected_media_id(ui)?;
        let source_path = self
            .project
            .borrow()
            .as_ref()
            .and_then(|project| project.media.get(&media_id))
            .map(|asset| PathBuf::from(&asset.source_path))
            .ok_or("The selected media is unavailable")?;
        if source_path.parent() == Some(folder.as_path()) {
            return Err("This media is already a conformed copy".to_owned());
        }
        let source = probe(&source_path)?;
        let rate = if command == "media.conform_sequence" {
            let frame = self.frame_duration();
            RationalTime::new(
                i64::from(frame.timescale()),
                u32::try_from(frame.value()).map_err(|_| "The sequence has no frame rate")?,
            )
            .map_err(|error| error.to_string())?
        } else {
            if !source.variable {
                return Err(
                    "This media already has a constant frame rate; Conform to Sequence Rate changes it"
                        .to_owned(),
                );
            }
            source
                .rate
                .ok_or("The media has no frame rate to conform to")?
        };
        let output = folder.join(format!(
            "{}-{}_{}.mov",
            media_id.as_uuid(),
            rate.value(),
            rate.timescale()
        ));
        if output.is_file() {
            // Made before: relink to it at once.
            return self.relink_conformed(ui, media_id, &output);
        }
        std::fs::create_dir_all(&folder).map_err(|error| error.to_string())?;
        let request = ConformRequest {
            source: source_path,
            output,
            rate,
            audio: source.audio,
        };
        let cancelled = Arc::new(AtomicBool::new(false));
        let worker_cancelled = Arc::clone(&cancelled);
        let (sender, receiver) = mpsc::channel();
        std::thread::spawn(move || {
            let result = FfmpegConformer::new(media_tool("ffmpeg"))
                .render(&request, &worker_cancelled)
                .map_err(|error| error.to_string());
            let _ = sender.send(result);
        });
        *self.media_conform.borrow_mut() = Some(ConformJob {
            receiver,
            cancelled,
            media_id,
        });
        ui.set_feedback(format!("Conforming to {}…", rate_text(rate)).into());
        Ok(())
    }

    /// Points `media_id` at the conformed copy `output`, undoably.
    fn relink_conformed(
        &self,
        ui: &PrismStudio,
        media_id: MediaAssetId,
        output: &Path,
    ) -> Result<(), String> {
        self.commit_commands(
            ui,
            vec![Command::RelinkMedia {
                media_id,
                source_path: output.display().to_string(),
            }],
            "Conform frame rate",
        )?;
        ui.set_feedback("The media now has a constant frame rate".into());
        Ok(())
    }

    /// Finishes a conform; called from the poll loop.
    pub(super) fn poll_media_conform(&self, ui: &PrismStudio) {
        let result = match self.media_conform.borrow().as_ref() {
            Some(job) => match job.receiver.try_recv() {
                Ok(result) => result,
                Err(mpsc::TryRecvError::Empty) => return,
                Err(mpsc::TryRecvError::Disconnected) => Err("The conform stopped".to_owned()),
            },
            None => return,
        };
        let Some(job) = self.media_conform.borrow_mut().take() else {
            return;
        };
        let outcome = result.and_then(|output| self.relink_conformed(ui, job.media_id, &output));
        if let Err(error) = outcome {
            ui.set_feedback(format!("Could not conform the media: {error}").into());
        }
    }
}
