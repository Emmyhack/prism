//! Track names (`docs/QUESTIONS.md`, "Track names (#629)"): a name a track
//! is given, shown beside its V1/A1 code. Unnamed tracks are not stored.

use super::{Project, ProjectError, ProjectValidationError};
use prism_core::TrackId;
use std::collections::{BTreeMap, BTreeSet};

/// The longest name a track keeps, in characters.
pub const TRACK_NAME_LIMIT: usize = 64;

impl Project {
    /// The name `track_id` was given, if any.
    #[must_use]
    pub fn track_name(&self, track_id: TrackId) -> Option<&str> {
        self.track_names.get(&track_id).map(String::as_str)
    }

    /// Every named track's name.
    #[must_use]
    pub const fn track_names(&self) -> &BTreeMap<TrackId, String> {
        &self.track_names
    }

    /// Names `track_id`, or clears its name when `name` is blank. The name
    /// is trimmed. Commands validate first.
    pub fn set_track_name(&mut self, track_id: TrackId, name: &str) {
        let name = name.trim();
        if name.is_empty() {
            self.track_names.remove(&track_id);
        } else {
            self.track_names.insert(track_id, name.to_owned());
        }
    }

    /// Drops names of tracks that no longer exist.
    pub(super) fn retain_live_track_names(&mut self) {
        let live: BTreeSet<TrackId> = self
            .sequences
            .values()
            .flat_map(|sequence| &sequence.tracks)
            .map(|track| track.id)
            .collect();
        self.track_names
            .retain(|track_id, _| live.contains(track_id));
    }

    pub(super) fn validate_track_names(&self) -> Result<(), ProjectError> {
        let live: BTreeSet<TrackId> = self
            .sequences
            .values()
            .flat_map(|sequence| &sequence.tracks)
            .map(|track| track.id)
            .collect();
        for (track_id, name) in &self.track_names {
            let reason = if !live.contains(track_id) {
                "a name belongs to a missing track"
            } else if name.trim() != name || name.is_empty() {
                "a track name is blank or has spaces around it"
            } else if name.chars().count() > TRACK_NAME_LIMIT {
                "a track name is longer than 64 characters"
            } else if name.chars().any(char::is_control) {
                "a track name has a control character"
            } else {
                continue;
            };
            return Err(ProjectValidationError::InvalidTrackName { reason }.into());
        }
        Ok(())
    }
}
