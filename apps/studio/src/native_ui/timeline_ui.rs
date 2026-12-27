//! File › Export Timeline and Import Timeline (`docs/QUESTIONS.md`,
//! "Timeline interchange (#506)"): the open sequence as `OpenTimelineIO`,
//! FCPXML, Premiere and Resolve XML (`xmeml`, #583) or an EDL, and an
//! `.otio`, `.fcpxml` or `.xml` file as a new sequence in one undoable step. What a format leaves out is said on the feedback line.

use super::active_sequence::{self, ActiveSequence as _};
use super::{NativeExportRuntime, PrismStudio};
use prism_interchange::Report;
use std::path::Path;

/// `lead`, then what was left out, if anything.
fn summary(lead: &str, report: &Report) -> String {
    if report.is_empty() {
        lead.to_owned()
    } else {
        format!("{lead}. {}", report.lines().join("; "))
    }
}

impl NativeExportRuntime {
    /// Asks where to write the open sequence; the extension chosen picks
    /// the format.
    pub(super) fn export_timeline(&self, ui: &PrismStudio) -> Result<(), String> {
        let Some(path) = rfd::FileDialog::new()
            .set_title("Export Timeline")
            .set_file_name(format!("{}.otio", ui.get_sequence_name()))
            .add_filter("OpenTimelineIO", &["otio"])
            .add_filter("Final Cut Pro XML", &["fcpxml"])
            .add_filter("Premiere Pro and Resolve XML (Final Cut Pro 7)", &["xml"])
            .add_filter("CMX 3600 EDL (one video track)", &["edl"])
            .save_file()
        else {
            return Ok(());
        };
        self.export_timeline_to(ui, &path)
    }

    /// Writes the open sequence to `path`; never replaces a file. The
    /// dialog is separate so tests can call this.
    pub(super) fn export_timeline_to(&self, ui: &PrismStudio, path: &Path) -> Result<(), String> {
        let report = {
            let project = self.project.borrow();
            let project = project.as_ref().ok_or("Open a project first")?;
            let sequence_id = *project
                .active_sequence_key()
                .ok_or("Open a sequence first")?;
            prism_interchange::export_timeline(project, sequence_id, path)
                .map_err(|error| error.to_string())?
        };
        let lead = format!("Exported the timeline to {}", path.display());
        ui.set_feedback(summary(&lead, &report).into());
        Ok(())
    }

    /// Asks for an `.otio`, `.fcpxml` or `.xml` file to import.
    pub(super) fn import_timeline(&self, ui: &PrismStudio) -> Result<(), String> {
        let Some(path) = rfd::FileDialog::new()
            .set_title("Import Timeline")
            .add_filter("Timelines", &["otio", "fcpxml", "xml"])
            .pick_file()
        else {
            return Ok(());
        };
        self.import_timeline_from(ui, &path)
    }

    /// Adds `path`'s timeline as a new sequence and opens it; undo removes
    /// it, with any media it added.
    pub(super) fn import_timeline_from(&self, ui: &PrismStudio, path: &Path) -> Result<(), String> {
        let plan = {
            let project = self.project.borrow();
            let project = project.as_ref().ok_or("Open a project first")?;
            prism_interchange::import_timeline(project, path).map_err(|error| error.to_string())?
        };
        let name = path
            .file_name()
            .map_or_else(String::new, |name| name.to_string_lossy().into_owned());
        let previous = active_sequence::active();
        active_sequence::set_active(Some(plan.sequence_id));
        if let Err(error) =
            self.commit_commands(ui, plan.commands, &format!("Import Timeline {name}"))
        {
            active_sequence::set_active(previous);
            return Err(error);
        }
        self.show_open_sequence(ui);
        let lead = format!("Imported {name}");
        ui.set_feedback(summary(&lead, &plan.report).into());
        Ok(())
    }
}

#[cfg(test)]
#[path = "timeline_ui_tests.rs"]
mod tests;
