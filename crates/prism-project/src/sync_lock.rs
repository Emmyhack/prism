//! Track sync-lock: whether a track stays in sync when an edit on another
//! track shifts later material (Insert, Ripple Edit, Extract, ripple
//! delete). Tracks are sync-locked by default; only the tracks with it
//! turned off are stored, so older projects open with every track locked.

use super::{Project, ProjectError, ProjectValidationError};
use prism_core::TrackId;
use std::collections::BTreeSet;

impl Project {
    /// Whether `track_id` stays in sync with edits on other tracks.
    #[must_use]
    pub fn is_sync_locked(&self, track_id: TrackId) -> bool {
        !self.sync_off_tracks.contains(&track_id)
    }

    /// Turns a track's sync-lock on or off. Commands validate before commit.
    pub fn set_sync_locked(&mut self, track_id: TrackId, locked: bool) {
        if locked {
            self.sync_off_tracks.remove(&track_id);
        } else {
            self.sync_off_tracks.insert(track_id);
        }
    }

    /// Tracks with sync-lock turned off, for persistence and inspection.
    #[must_use]
    pub const fn sync_off_tracks(&self) -> &BTreeSet<TrackId> {
        &self.sync_off_tracks
    }

    pub(super) fn validate_sync_lock(&self) -> Result<(), ProjectError> {
        let tracks: BTreeSet<TrackId> = self
            .sequences
            .values()
            .flat_map(|sequence| &sequence.tracks)
            .map(|track| track.id)
            .collect();
        if self.sync_off_tracks.is_subset(&tracks) {
            Ok(())
        } else {
            Err(ProjectValidationError::SyncLockOrphan.into())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Sequence, Track, TrackKind};
    use prism_core::SequenceId;

    #[test]
    fn tracks_are_sync_locked_unless_turned_off() {
        let mut project = Project::new("Sync");
        let track_id = TrackId::new();
        let sequence_id = SequenceId::new();
        project.sequences.insert(
            sequence_id,
            Sequence {
                id: sequence_id,
                name: "Main".to_owned(),
                tracks: vec![Track {
                    id: track_id,
                    kind: TrackKind::Video,
                    clips: Vec::new(),
                    locked: false,
                    visible: true,
                    muted: false,
                }],
                markers: Vec::new(),
                titles: Vec::new(),
                transitions: Vec::new(),
            },
        );
        assert!(project.is_sync_locked(track_id));
        project.set_sync_locked(track_id, false);
        assert!(!project.is_sync_locked(track_id));
        assert!(project.validate().is_ok());
        project.set_sync_locked(TrackId::new(), false);
        assert!(matches!(
            project.validate(),
            Err(ProjectError::InvalidState(
                ProjectValidationError::SyncLockOrphan
            ))
        ));
    }
}
