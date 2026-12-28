//! Interpret Footage frame rates in export (#668). A source read at an
//! assumed rate plays like a clip at speed `assumed / native`: export reads
//! a copy of the project scaled to file time ([`Project::at_file_rates`]),
//! so the clip speed path (picture timestamps, frame sampling, `atempo` or
//! tape pitch) plays it, on the GPU too, and its length on the timeline is
//! unchanged.

use super::ExportError;
use prism_project::Project;

/// `project` with every clip of an interpreted source scaled to file
/// time and disabled clips left out (#682), or `None` when neither
/// applies ([`Project::for_output`]).
pub(super) fn conform(project: &Project) -> Result<Option<Project>, ExportError> {
    Ok(project.for_output()?)
}
