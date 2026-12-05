//! Project panel folders. Paths describe bins inside the project database.

use super::{Project, ProjectError, ProjectValidationError};
use prism_core::MediaAssetId;
use std::collections::{BTreeMap, BTreeSet};

/// Project bins and the media assigned to them.
#[derive(Clone, Debug, Default)]
pub struct MediaBins {
    /// Folder paths separated by forward slashes. Each ancestor has its own row.
    pub folders: BTreeSet<String>,
    /// Media assigned to a folder. Unassigned media are at the project root.
    pub members: BTreeMap<MediaAssetId, String>,
}

/// Whether a path is a canonical nonempty project bin name.
#[must_use]
pub fn valid_bin_path(path: &str) -> bool {
    path.len() <= 1024
        && path.split('/').all(|part| {
            !part.is_empty()
                && part.trim() == part
                && !matches!(part, "." | "..")
                && !part.chars().any(char::is_control)
        })
}

fn bin_suffix<'a>(path: &'a str, root: &str) -> Option<&'a str> {
    let suffix = path.strip_prefix(root)?;
    (suffix.is_empty() || suffix.starts_with('/')).then_some(suffix)
}

impl Project {
    /// Folder and membership records.
    #[must_use]
    pub const fn media_bins(&self) -> &MediaBins {
        &self.media_bins
    }

    /// The folder for a media asset, if assigned.
    #[must_use]
    pub fn media_bin(&self, media: MediaAssetId) -> Option<&str> {
        self.media_bins.members.get(&media).map(String::as_str)
    }

    /// Inserts a folder. Commands validate its path and ancestors.
    pub fn create_media_bin(&mut self, path: String) {
        self.media_bins.folders.insert(path);
    }

    /// Assigns media to a bin or returns it to the root.
    pub fn set_media_bin(&mut self, media: MediaAssetId, path: Option<String>) {
        if let Some(path) = path {
            self.media_bins.members.insert(media, path);
        } else {
            self.media_bins.members.remove(&media);
        }
    }

    /// Renames an entire subtree. Commands validate the destination before calling.
    pub fn rename_media_bin(&mut self, old: &str, new: &str) {
        let rewrite = |path: String| match bin_suffix(&path, old) {
            Some(suffix) => format!("{new}{suffix}"),
            None => path,
        };
        self.media_bins.folders = std::mem::take(&mut self.media_bins.folders)
            .into_iter()
            .map(rewrite)
            .collect();
        for path in self.media_bins.members.values_mut() {
            if let Some(suffix) = bin_suffix(path, old) {
                *path = format!("{new}{suffix}");
            }
        }
    }

    /// Removes a bin subtree and assigns its media to the removed bin's parent.
    pub fn remove_media_bin(&mut self, root: &str) {
        let parent = root.rsplit_once('/').map(|(parent, _)| parent);
        self.media_bins
            .folders
            .retain(|path| bin_suffix(path, root).is_none());
        self.media_bins.members.retain(|_, path| {
            if bin_suffix(path, root).is_none() {
                return true;
            }
            if let Some(parent) = parent {
                parent.clone_into(path);
                true
            } else {
                false
            }
        });
    }

    pub(super) fn validate_media_bins(&self) -> Result<(), ProjectError> {
        let bins = &self.media_bins;
        if bins.folders.iter().any(|path| {
            !valid_bin_path(path)
                || path
                    .rsplit_once('/')
                    .is_some_and(|(parent, _)| !bins.folders.contains(parent))
        }) || bins
            .members
            .iter()
            .any(|(media, path)| !self.media.contains_key(media) || !bins.folders.contains(path))
        {
            return Err(ProjectValidationError::InvalidMediaBins.into());
        }
        Ok(())
    }
}
