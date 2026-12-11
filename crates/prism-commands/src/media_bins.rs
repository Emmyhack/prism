//! Renaming a Project panel bin.

use super::{CommandError, Event, Project};

pub(super) fn rename_media_bin(
    project: &mut Project,
    path: &str,
    name: &str,
) -> Result<Event, CommandError> {
    if !project.media_bins().folders.contains(path) {
        return Err(CommandError::MediaBinNotFound);
    }
    if name.contains('/') || !prism_project::valid_bin_path(name) {
        return Err(CommandError::InvalidMediaBinName);
    }
    let destination = path
        .rsplit_once('/')
        .map_or_else(|| name.to_owned(), |(parent, _)| format!("{parent}/{name}"));
    if destination != path {
        if project.media_bins().folders.contains(&destination) {
            return Err(CommandError::DuplicateMediaBin);
        }
        project.rename_media_bin(path, &destination);
    }
    Ok(Event::MediaBinsChanged)
}
