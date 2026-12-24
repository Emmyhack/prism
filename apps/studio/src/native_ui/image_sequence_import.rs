//! File › Import Image Sequence (`docs/QUESTIONS.md`, "Image sequences").
//! One picked frame names its whole numbered run, which is rendered once at
//! the chosen rate (the sequence's own, or one of the common rates) into the
//! project cache as `sequences/<run name> <rate>.mov` and imported as one
//! media item in one undoable step. The render runs in the background and
//! can be cancelled; a run already rendered at that rate is reused.

use super::{NativeExportRuntime, PrismStudio, media_tool};
use prism_commands::Command;
use prism_core::MediaAssetId;
use prism_media::{FfmpegImageSequenceRenderer, ImageSequenceRequest, find_image_sequence};
use prism_timeline::RationalTime;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;

/// An image sequence render in progress.
pub(super) struct SequenceImportJob {
    receiver: mpsc::Receiver<Result<PathBuf, String>>,
    cancelled: Arc<AtomicBool>,
}

/// Frame rates offered for image sequences: menu label and command.
pub(super) const SEQUENCE_RATES: [(&str, &str); 8] = [
    ("23.976 fps", "media.import_sequence@24000/1001"),
    ("24 fps", "media.import_sequence@24/1"),
    ("25 fps", "media.import_sequence@25/1"),
    ("29.97 fps", "media.import_sequence@30000/1001"),
    ("30 fps", "media.import_sequence@30/1"),
    ("50 fps", "media.import_sequence@50/1"),
    ("59.94 fps", "media.import_sequence@60000/1001"),
    ("60 fps", "media.import_sequence@60/1"),
];

/// `rate` as text for names and feedback, e.g. "29.97fps".
fn rate_text(rate: RationalTime) -> String {
    let text = format!("{:.3}", rate.as_seconds_f64());
    format!("{}fps", text.trim_end_matches('0').trim_end_matches('.'))
}

/// The rate a `media.import_sequence[@count/scale]` command asks for, given
/// the active sequence's frame duration.
fn requested_rate(command: &str, frame: RationalTime) -> Result<RationalTime, String> {
    let rate = command
        .strip_prefix("media.import_sequence@")
        .map_or_else(
            || {
                u32::try_from(frame.value())
                    .ok()
                    .map(|scale| (i64::from(frame.timescale()), scale))
            },
            |rate| {
                let (count, scale) = rate.split_once('/')?;
                Some((count.parse().ok()?, scale.parse().ok()?))
            },
        )
        .ok_or("Unknown frame rate")?;
    RationalTime::new(rate.0, rate.1)
        .ok()
        .filter(|rate| rate.is_positive())
        .ok_or_else(|| "Unknown frame rate".to_owned())
}

impl NativeExportRuntime {
    /// `media.import_sequence` picks a frame and imports its run at the
    /// sequence's rate, `media.import_sequence@count/scale` at that rate, and
    /// `media.import_sequence_cancel` stops a render in progress.
    pub(super) fn sequence_import_command(
        &self,
        command: &str,
        ui: &PrismStudio,
    ) -> Result<(), String> {
        if command == "media.import_sequence_cancel" {
            let job = self.sequence_import.borrow_mut().take();
            let job = job.ok_or("No image sequence is importing")?;
            job.cancelled.store(true, Ordering::Release);
            ui.set_feedback("Cancelled the image sequence import".into());
            return Ok(());
        }
        let rate = requested_rate(command, self.frame_duration())?;
        let Some(picked) = rfd::FileDialog::new()
            .set_title("Import Image Sequence: pick any frame")
            .add_filter(
                "Picture frames",
                &["png", "jpg", "jpeg", "tif", "tiff", "exr"],
            )
            .pick_file()
        else {
            return Ok(());
        };
        self.import_image_sequence(ui, &picked, rate)
    }

    /// Imports the numbered run that `picked` belongs to at `rate`.
    pub(super) fn import_image_sequence(
        &self,
        ui: &PrismStudio,
        picked: &Path,
        rate: RationalTime,
    ) -> Result<(), String> {
        if self.sequence_import.borrow().is_some() {
            return Err("An image sequence is already importing; wait or cancel it".to_owned());
        }
        if self.project.borrow().is_none() {
            return Err("Open or create a project first".to_owned());
        }
        let folder = self
            .cache_root()
            .map(|root| root.join("sequences"))
            .ok_or("Save the project first")?;
        let sequence = find_image_sequence(picked).map_err(|error| error.to_string())?;
        let name = sequence.display_name();
        let stem = name
            .rsplit_once('.')
            .map_or(name.as_str(), |(stem, _)| stem)
            .to_owned();
        let output = folder.join(format!("{stem} {}.mov", rate_text(rate)));
        if output.is_file() {
            return self.add_sequence_media(ui, &output);
        }
        std::fs::create_dir_all(&folder).map_err(|error| error.to_string())?;
        let count = sequence.count;
        let request = ImageSequenceRequest {
            sequence,
            rate,
            output,
        };
        let cancelled = Arc::new(AtomicBool::new(false));
        let worker_cancelled = Arc::clone(&cancelled);
        let (sender, receiver) = mpsc::channel();
        std::thread::spawn(move || {
            let result = FfmpegImageSequenceRenderer::new(media_tool("ffmpeg"))
                .render(&request, &worker_cancelled)
                .map_err(|error| error.to_string());
            let _ = sender.send(result);
        });
        *self.sequence_import.borrow_mut() = Some(SequenceImportJob {
            receiver,
            cancelled,
        });
        ui.set_feedback(
            format!("Importing {count} frames of {name} at {}…", rate_text(rate)).into(),
        );
        Ok(())
    }

    /// Adds the rendered movie `output` to the project, undoably.
    fn add_sequence_media(&self, ui: &PrismStudio, output: &Path) -> Result<(), String> {
        let path = output.display().to_string();
        let present = self.project.borrow().as_ref().is_some_and(|project| {
            project
                .media
                .values()
                .any(|asset| asset.source_path == path)
        });
        if present {
            return Err("That image sequence is already in the project at this rate".to_owned());
        }
        self.commit_commands(
            ui,
            vec![Command::ImportMedia {
                id: MediaAssetId::new(),
                source_path: path,
            }],
            "Import image sequence",
        )?;
        ui.set_feedback("Imported the image sequence".into());
        Ok(())
    }

    /// Finishes an image sequence import; called from the poll loop.
    pub(super) fn poll_sequence_import(&self, ui: &PrismStudio) {
        let result = match self.sequence_import.borrow().as_ref() {
            Some(job) => match job.receiver.try_recv() {
                Ok(result) => result,
                Err(mpsc::TryRecvError::Empty) => return,
                Err(mpsc::TryRecvError::Disconnected) => {
                    Err("The image sequence import stopped".to_owned())
                }
            },
            None => return,
        };
        self.sequence_import.borrow_mut().take();
        if let Err(error) = result.and_then(|output| self.add_sequence_media(ui, &output)) {
            ui.set_feedback(format!("Could not import the image sequence: {error}").into());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::requested_rate;
    use prism_timeline::RationalTime;

    #[test]
    fn the_rate_comes_from_the_command_or_the_sequence() -> Result<(), Box<dyn std::error::Error>> {
        let frame = RationalTime::new(1001, 30_000)?;
        assert_eq!(
            requested_rate("media.import_sequence", frame)?,
            RationalTime::new(30_000, 1001)?
        );
        assert_eq!(
            requested_rate("media.import_sequence@25/1", frame)?,
            RationalTime::from_integer(25)
        );
        assert!(requested_rate("media.import_sequence@0/1", frame).is_err());
        assert!(requested_rate("media.import_sequence@fast", frame).is_err());
        Ok(())
    }
}
