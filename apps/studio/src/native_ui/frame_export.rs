//! Export Frame: the sequence frame at the playhead as a PNG, rendered in
//! the background with the same compositing as video export.

use super::{NativeExportRuntime, PrismStudio, media_tool};
use prism_export::BasicMp4Exporter;
use std::path::{Path, PathBuf};
use std::sync::mpsc;

impl NativeExportRuntime {
    /// Asks where to save, then exports the frame at the playhead.
    pub(super) fn export_frame(&self, ui: &PrismStudio) -> Result<(), String> {
        let name = format!(
            "{} {}.png",
            ui.get_sequence_name(),
            self.display_timecode(self.playhead.get()).replace(':', "-")
        );
        let Some(path) = rfd::FileDialog::new()
            .set_title("Export Frame")
            .set_file_name(name)
            .add_filter("PNG image", &["png"])
            .save_file()
        else {
            return Ok(());
        };
        self.export_frame_to(ui, &path)
    }

    /// Exports the frame at the playhead to `path` in the background.
    pub(super) fn export_frame_to(&self, ui: &PrismStudio, path: &Path) -> Result<(), String> {
        if self.frame_export.borrow().is_some() {
            return Err("A frame is already exporting".to_owned());
        }
        if path.exists() {
            return Err("Choose a new file name; Prism does not replace existing files".to_owned());
        }
        let project = self
            .project
            .borrow()
            .clone()
            .ok_or("Open a project first")?;
        let sequence_id = *project
            .sequences
            .keys()
            .next()
            .ok_or("Import media to create a sequence first")?;
        let (time, rate, output) = (self.playhead.get(), self.frame_rate(), path.to_path_buf());
        let (sender, receiver) = mpsc::channel();
        std::thread::spawn(move || {
            let result = BasicMp4Exporter::new(media_tool("ffmpeg"), media_tool("ffprobe"))
                .export_sequence_frame(&project, sequence_id, time, rate, &output)
                .map(|()| output)
                .map_err(|error| error.to_string());
            let _ = sender.send(result);
        });
        *self.frame_export.borrow_mut() = Some(receiver);
        ui.set_feedback("Exporting frame…".into());
        Ok(())
    }

    /// Reports a finished frame export; called from the poll loop.
    pub(super) fn poll_frame_export(&self, ui: &PrismStudio) {
        let result = self
            .frame_export
            .borrow()
            .as_ref()
            .and_then(|receiver| receiver.try_recv().ok());
        let Some(result) = result else {
            return;
        };
        self.frame_export.borrow_mut().take();
        ui.set_feedback(
            match result {
                Ok(path) => format!("Exported frame to {}", path.display()),
                Err(error) => format!("Could not export the frame: {error}"),
            }
            .into(),
        );
    }
}

/// A frame export in progress.
pub(super) type FrameExport = mpsc::Receiver<Result<PathBuf, String>>;
