//! Persisted linked-clip groups, such as synchronized picture and sound.
//!
//! A link group holds two or more clips on distinct tracks of one sequence.
//! Each clip belongs to at most one group. Groups are project state: they are
//! saved, restored, undone and redone like any other edit.

use super::{Project, ProjectError, ProjectValidationError};
use prism_core::{ClipId, LinkId, SequenceId, TrackId};
use std::collections::{BTreeMap, BTreeSet};
use thiserror::Error;

/// A persisted group of clips that edit together.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ClipLink {
    /// Stable group identifier.
    pub id: LinkId,
    /// Sequence that owns every member clip.
    pub sequence_id: SequenceId,
    /// Member clips; at least two, each on a distinct track.
    pub clips: BTreeSet<ClipId>,
}

/// Why a link group violates the domain contract.
#[derive(Clone, Copy, Debug, Eq, Error, PartialEq)]
pub enum ClipLinkViolation {
    /// The group has fewer than two member clips.
    #[error("a link needs at least two clips")]
    TooFewClips,
    /// The owning sequence does not exist.
    #[error("the linked sequence does not exist")]
    MissingSequence,
    /// A member clip is not in the owning sequence.
    #[error("a linked clip is not in the linked sequence")]
    MissingClip,
    /// Two member clips share a track.
    #[error("linked clips must be on distinct tracks")]
    SharedTrack,
    /// A clip belongs to more than one group.
    #[error("a clip belongs to more than one link")]
    ClipInMultipleLinks,
}

impl Project {
    /// Iterates persisted link groups in identifier order.
    pub fn clip_links(&self) -> impl Iterator<Item = &ClipLink> {
        self.clip_links.values()
    }

    /// Returns one link group by identifier.
    #[must_use]
    pub fn clip_link(&self, link_id: LinkId) -> Option<&ClipLink> {
        self.clip_links.get(&link_id)
    }

    /// Returns the link group containing `clip_id`, if any.
    #[must_use]
    pub fn link_of_clip(&self, clip_id: ClipId) -> Option<&ClipLink> {
        self.clip_links
            .values()
            .find(|link| link.clips.contains(&clip_id))
    }

    /// Inserts or replaces a link group. Commands validate the staged project
    /// before commit, so callers need not pre-validate.
    pub fn insert_clip_link(&mut self, link: ClipLink) {
        self.clip_links.insert(link.id, link);
    }

    /// Removes a link group, returning it if it existed.
    pub fn remove_clip_link(&mut self, link_id: LinkId) -> Option<ClipLink> {
        self.clip_links.remove(&link_id)
    }

    /// Removes `clip_id` from its group, dissolving the group when fewer than
    /// two members remain. Used when a clip leaves the timeline.
    pub fn detach_clip_from_link(&mut self, clip_id: ClipId) {
        let Some(link_id) = self.link_of_clip(clip_id).map(|link| link.id) else {
            return;
        };
        if let Some(link) = self.clip_links.get_mut(&link_id) {
            link.clips.remove(&clip_id);
            if link.clips.len() < 2 {
                self.clip_links.remove(&link_id);
            }
        }
    }

    pub(super) fn validate_clip_links(&self) -> Result<(), ProjectError> {
        let mut seen = BTreeSet::new();
        for (key, link) in &self.clip_links {
            let fail = |reason| -> ProjectError {
                ProjectValidationError::InvalidClipLink {
                    link_id: link.id.as_uuid().to_string(),
                    reason,
                }
                .into()
            };
            if *key != link.id {
                return Err(ProjectValidationError::KeyMismatch { object: "link" }.into());
            }
            if link.clips.len() < 2 {
                return Err(fail(ClipLinkViolation::TooFewClips));
            }
            let sequence = self
                .sequences
                .get(&link.sequence_id)
                .ok_or_else(|| fail(ClipLinkViolation::MissingSequence))?;
            let clip_tracks: BTreeMap<ClipId, TrackId> = sequence
                .tracks
                .iter()
                .flat_map(|track| track.clips.iter().map(|clip| (clip.id, track.id)))
                .collect();
            let mut tracks = BTreeSet::new();
            for clip_id in &link.clips {
                let track_id = clip_tracks
                    .get(clip_id)
                    .ok_or_else(|| fail(ClipLinkViolation::MissingClip))?;
                if !tracks.insert(*track_id) {
                    return Err(fail(ClipLinkViolation::SharedTrack));
                }
                if !seen.insert(*clip_id) {
                    return Err(fail(ClipLinkViolation::ClipInMultipleLinks));
                }
            }
        }
        // Clip groups sit beside links (`clip_groups.rs`).
        self.validate_clip_groups()
    }
}
