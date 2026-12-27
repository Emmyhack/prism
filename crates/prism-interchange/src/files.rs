//! Timeline files: the format from the file's extension, written without
//! replacing anything, or read into an import.

use crate::{
    ImportPlan, InterchangeError, Report, import_commands, read_fcpxml, read_otio, read_xmeml,
    timeline_from_project, write_edl, write_fcpxml, write_otio, write_xmeml,
};
use prism_core::SequenceId;
use prism_project::Project;
use std::io::Write as _;
use std::path::Path;

/// An interchange format.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Format {
    /// `OpenTimelineIO` (`.otio`).
    Otio,
    /// Final Cut Pro XML (`.fcpxml`).
    Fcpxml,
    /// Final Cut Pro 7 XML (`.xml`), as Premiere Pro and Resolve exchange.
    Xmeml,
    /// CMX 3600 (`.edl`), export only.
    Edl,
}

impl Format {
    /// The format a file's extension names, case ignored.
    #[must_use]
    pub fn of(path: &Path) -> Option<Self> {
        let extension = path.extension()?.to_str()?.to_ascii_lowercase();
        match extension.as_str() {
            "otio" => Some(Self::Otio),
            "fcpxml" => Some(Self::Fcpxml),
            "xml" => Some(Self::Xmeml),
            "edl" => Some(Self::Edl),
            _ => None,
        }
    }

    /// The format's name, for messages.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Otio => "OpenTimelineIO",
            Self::Fcpxml => "FCPXML",
            Self::Xmeml => "Final Cut Pro 7 XML",
            Self::Edl => "EDL",
        }
    }
}

/// Writes `sequence_id` of `project` to `path` in the format its extension
/// names (`.otio`, `.fcpxml`, `.xml` or `.edl`), and returns what was left out. An
/// existing file is never replaced.
///
/// # Errors
///
/// Returns [`InterchangeError::UnknownFormat`] for another extension,
/// [`InterchangeError::Exists`] when the file exists,
/// [`InterchangeError::SequenceNotFound`] for a missing sequence and
/// [`InterchangeError::Io`] when it cannot be written.
pub fn export_timeline(
    project: &Project,
    sequence_id: SequenceId,
    path: &Path,
) -> Result<Report, InterchangeError> {
    let format = Format::of(path).ok_or_else(|| unknown(path))?;
    let (timeline, mut report) = timeline_from_project(project, sequence_id)?;
    let (text, written) = match format {
        Format::Otio => (write_otio(&timeline), Report::default()),
        Format::Fcpxml => write_fcpxml(&timeline),
        Format::Xmeml => write_xmeml(&timeline),
        Format::Edl => write_edl(&timeline)?,
    };
    report.extend(written);
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
        .map_err(|error| match error.kind() {
            std::io::ErrorKind::AlreadyExists => InterchangeError::Exists(path.to_path_buf()),
            _ => InterchangeError::Io(error.to_string()),
        })?;
    if let Err(error) = file
        .write_all(text.as_bytes())
        .and_then(|()| file.sync_all())
    {
        drop(file);
        // Leave no half-written file behind.
        let _ = std::fs::remove_file(path);
        return Err(InterchangeError::Io(error.to_string()));
    }
    Ok(report)
}

/// Reads the `.otio`, `.fcpxml` or `.xml` file at `path` into the commands that
/// build it as a new sequence of `project`, with relative media paths
/// resolved against the file's folder. The plan's report lists what the
/// file held that was left out or changed.
///
/// # Errors
///
/// Returns [`InterchangeError::UnknownFormat`] for another extension,
/// [`InterchangeError::ExportOnly`] for an EDL, [`InterchangeError::Io`] when the file cannot
/// be read and [`InterchangeError::Malformed`] when it is not valid.
pub fn import_timeline(project: &Project, path: &Path) -> Result<ImportPlan, InterchangeError> {
    let format = Format::of(path).ok_or_else(|| unknown(path))?;
    if format == Format::Edl {
        return Err(InterchangeError::ExportOnly);
    }
    let text =
        std::fs::read_to_string(path).map_err(|error| InterchangeError::Io(error.to_string()))?;
    let (timeline, read) = match format {
        Format::Fcpxml => read_fcpxml(&text)?,
        Format::Xmeml => read_xmeml(&text)?,
        _ => read_otio(&text)?,
    };
    let mut plan = import_commands(project, &timeline, path.parent())?;
    let mut report = read;
    report.extend(std::mem::take(&mut plan.report));
    plan.report = report;
    Ok(plan)
}

fn unknown(path: &Path) -> InterchangeError {
    InterchangeError::UnknownFormat(path.extension().map_or_else(String::new, |extension| {
        extension.to_string_lossy().into_owned()
    }))
}
