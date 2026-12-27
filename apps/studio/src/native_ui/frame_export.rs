//! Export Frame: Source and Program PNGs rendered in the background.

use super::{NativeExportRuntime, PrismStudio, media_tool};
use crate::native_ui::active_sequence::ActiveSequence as _;
use prism_export::{BasicMp4Exporter, ExportError};
use std::path::{Path, PathBuf};
use std::sync::mpsc;

impl NativeExportRuntime {
    /// Asks where to save, then exports the frame at the playhead.
    pub(super) fn export_frame(&self, ui: &PrismStudio) -> Result<(), String> {
        let name = format!(
            "{} {}.png",
            ui.get_sequence_name(),
            self.display_timecode(self.playhead.get())
                .replace([':', ';'], "-")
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
        let project = self
            .project
            .borrow()
            .clone()
            .ok_or("Open a project first")?;
        let sequence_id = *project
            .active_sequence_key()
            .ok_or("Import media to create a sequence first")?;
        let (time, rate) = (self.playhead.get(), self.frame_rate());
        self.enqueue_frame_export(ui, path, move |exporter, output| {
            exporter.export_sequence_frame(&project, sequence_id, time, rate, output)
        })
    }

    pub(super) fn export_source_frame(&self, ui: &PrismStudio) -> Result<(), String> {
        let name = format!(
            "{} {}.png",
            ui.get_selected_media(),
            ui.get_source_timecode().replace(':', "-"),
        );
        let Some(path) = rfd::FileDialog::new()
            .set_title("Export Source Frame")
            .set_file_name(name)
            .add_filter("PNG image", &["png"])
            .save_file()
        else {
            return Ok(());
        };
        self.export_source_frame_to(ui, &path)
    }

    pub(super) fn export_source_frame_to(
        &self,
        ui: &PrismStudio,
        path: &Path,
    ) -> Result<(), String> {
        let id = self.selected_media_id(ui)?;
        let source = self
            .project
            .borrow()
            .as_ref()
            .and_then(|project| project.media.get(&id))
            .map(|asset| PathBuf::from(&asset.source_path))
            .ok_or("Selected source is unavailable")?;
        let time = self.source_position.get();
        self.enqueue_frame_export(ui, path, move |exporter, output| {
            exporter.export_source_frame(&source, time, output)
        })
    }

    fn enqueue_frame_export(
        &self,
        ui: &PrismStudio,
        path: &Path,
        export: impl FnOnce(&BasicMp4Exporter, &Path) -> Result<(), ExportError> + Send + 'static,
    ) -> Result<(), String> {
        if self.frame_export.borrow().is_some() {
            return Err("A frame is already exporting".to_owned());
        }
        if path.exists() {
            return Err("Choose a new file name; Prism does not replace existing files".to_owned());
        }
        let output = path.to_path_buf();
        let (sender, receiver) = mpsc::channel();
        std::thread::spawn(move || {
            let exporter = BasicMp4Exporter::new(media_tool("ffmpeg"), media_tool("ffprobe"));
            let result = export(&exporter, &output)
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
