//! Editorial logging fields attached to source media within a project.

use crate::Project;
use prism_core::MediaAssetId;
use std::collections::BTreeMap;

/// Project-local metadata shared by all clips from the same source asset.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct MediaLog {
    /// Short description of the footage.
    pub description: String,
    /// Scene identifier.
    pub scene: String,
    /// Take identifier.
    pub take: String,
    /// Editorial notes.
    pub notes: String,
    /// User-defined metadata fields, keyed by schema field name.
    pub custom_fields: BTreeMap<String, String>,
    /// Colour label shown beside the asset in the Project panel, if any.
    pub label: Option<crate::MarkerColor>,
}

impl Project {
    /// Returns all stored media logs.
    #[must_use]
    pub const fn media_logs(&self) -> &BTreeMap<MediaAssetId, MediaLog> {
        &self.media_logs
    }

    /// Returns the logging fields for this asset, if any are set.
    #[must_use]
    pub fn media_log(&self, id: MediaAssetId) -> Option<&MediaLog> {
        self.media_logs.get(&id)
    }

    /// Replaces the logging fields for an asset. Empty logs are removed.
    pub fn set_media_log(&mut self, id: MediaAssetId, log: MediaLog) {
        if log == MediaLog::default() {
            self.media_logs.remove(&id);
        } else {
            self.media_logs.insert(id, log);
        }
    }
}
