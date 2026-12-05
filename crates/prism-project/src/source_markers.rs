//! Clip markers, stored on the source media at a source time (as in other
//! editors). A marker shows on every timeline clip whose source range covers
//! it and in the Source monitor, and stays on its frame through splits,
//! trims, slips and speed changes because those never move source time.

use super::{Project, ProjectError, ProjectValidationError};
use prism_core::{MarkerId, MediaAssetId};
use prism_timeline::RationalTime;

/// A named marker on a source media file.
#[derive(Clone, Debug, PartialEq)]
pub struct SourceMarker {
    /// Stable marker identifier, distinct from every sequence marker's.
    pub id: MarkerId,
    /// Marked media.
    pub media_id: MediaAssetId,
    /// Exact source time.
    pub time: RationalTime,
    /// User-visible label.
    pub label: String,
}

impl Project {
    /// Every source marker, ordered by media then time.
    #[must_use]
    pub fn source_markers(&self) -> Vec<&SourceMarker> {
        let mut markers: Vec<&SourceMarker> = self.source_markers.values().collect();
        markers.sort_by(|a, b| (a.media_id, a.time, a.id).cmp(&(b.media_id, b.time, b.id)));
        markers
    }

    /// The markers on one media file, in time order.
    #[must_use]
    pub fn media_markers(&self, media_id: MediaAssetId) -> Vec<&SourceMarker> {
        let mut markers: Vec<&SourceMarker> = self
            .source_markers
            .values()
            .filter(|marker| marker.media_id == media_id)
            .collect();
        markers.sort_by(|a, b| (a.time, a.id).cmp(&(b.time, b.id)));
        markers
    }

    /// One source marker.
    #[must_use]
    pub fn source_marker(&self, id: MarkerId) -> Option<&SourceMarker> {
        self.source_markers.get(&id)
    }

    /// Adds or replaces a source marker. Commands validate before commit.
    pub fn insert_source_marker(&mut self, marker: SourceMarker) {
        self.source_markers.insert(marker.id, marker);
    }

    /// Removes a source marker, returning it.
    pub fn remove_source_marker(&mut self, id: MarkerId) -> Option<SourceMarker> {
        let removed = self.source_markers.remove(&id)?;
        self.set_marker_comment(id, String::new());
        Some(removed)
    }

    pub(super) fn validate_source_markers(&self) -> Result<(), ProjectError> {
        let fail = |reason| -> ProjectError {
            ProjectValidationError::InvalidSourceMarker { reason }.into()
        };
        for (key, marker) in &self.source_markers {
            if *key != marker.id {
                return Err(fail("key does not match the marker"));
            }
            if !self.media.contains_key(&marker.media_id) {
                return Err(fail("marker references missing media"));
            }
            if !marker.time.is_non_negative() {
                return Err(fail("marker time is negative"));
            }
            if marker.label.trim().is_empty() {
                return Err(fail("marker label is empty"));
            }
            if self
                .sequences
                .values()
                .any(|sequence| sequence.markers.iter().any(|other| other.id == marker.id))
            {
                return Err(fail("marker ID is also a sequence marker's"));
            }
        }
        Ok(())
    }
}
