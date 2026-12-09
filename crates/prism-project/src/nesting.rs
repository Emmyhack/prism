//! Nested sequences (`docs/QUESTIONS.md`, "Nested sequences"): a sequence
//! used as a clip's source inside another sequence. The nest is a media
//! asset whose source path names the sequence, so clips, edits, storage and
//! scripting treat it like any other media.

use super::{MediaAsset, Project, ProjectValidationError};
use prism_core::{MediaAssetId, SequenceId};
use std::collections::BTreeSet;
use uuid::Uuid;

/// Source-path prefix of a media asset that is a nested sequence.
pub const NESTED_SEQUENCE_SCHEME: &str = "prism-sequence:";

/// The source path of the media asset nesting `sequence_id`.
#[must_use]
pub fn nested_sequence_path(sequence_id: SequenceId) -> String {
    format!("{NESTED_SEQUENCE_SCHEME}{}", sequence_id.as_uuid())
}

impl MediaAsset {
    /// The sequence this asset nests, or `None` for ordinary media (and for a
    /// malformed nest path, which validation refuses).
    #[must_use]
    pub fn nested_sequence(&self) -> Option<SequenceId> {
        let value = self.source_path.strip_prefix(NESTED_SEQUENCE_SCHEME)?;
        Uuid::parse_str(value).ok().map(SequenceId::from_uuid)
    }

    /// Whether this asset is a nested sequence.
    #[must_use]
    pub fn is_nested_sequence(&self) -> bool {
        self.source_path.starts_with(NESTED_SEQUENCE_SCHEME)
    }
}

impl Project {
    /// The media asset nesting `sequence_id`, if one exists.
    #[must_use]
    pub fn nest_of_sequence(&self, sequence_id: SequenceId) -> Option<MediaAssetId> {
        self.media
            .values()
            .find(|asset| asset.nested_sequence() == Some(sequence_id))
            .map(|asset| asset.id)
    }

    /// The sequences that clips in `sequence_id` nest directly.
    #[must_use]
    pub fn sequences_nested_in(&self, sequence_id: SequenceId) -> BTreeSet<SequenceId> {
        self.sequences
            .get(&sequence_id)
            .into_iter()
            .flat_map(|sequence| &sequence.tracks)
            .flat_map(|track| &track.clips)
            .filter_map(|clip| self.media.get(&clip.media_id)?.nested_sequence())
            .collect()
    }

    /// Whether `outer` shows `inner` anywhere, directly or through other
    /// nests.
    #[must_use]
    pub fn sequence_contains(&self, outer: SequenceId, inner: SequenceId) -> bool {
        let mut seen = BTreeSet::new();
        let mut pending = vec![outer];
        while let Some(next) = pending.pop() {
            for nested in self.sequences_nested_in(next) {
                if nested == inner {
                    return true;
                }
                if seen.insert(nested) {
                    pending.push(nested);
                }
            }
        }
        false
    }

    /// Whether any clip in any sequence uses `media_id`.
    #[must_use]
    pub fn media_in_use(&self, media_id: MediaAssetId) -> bool {
        self.sequences
            .values()
            .flat_map(|sequence| &sequence.tracks)
            .flat_map(|track| &track.clips)
            .any(|clip| clip.media_id == media_id)
    }

    pub(super) fn validate_nests(&self) -> Result<(), ProjectValidationError> {
        let invalid = |reason| Err(ProjectValidationError::InvalidNest { reason });
        for asset in self
            .media
            .values()
            .filter(|asset| asset.is_nested_sequence())
        {
            let Some(sequence_id) = asset.nested_sequence() else {
                return invalid("a nested sequence's source names no sequence");
            };
            if !self.sequences.contains_key(&sequence_id) {
                return invalid("a nested sequence no longer exists");
            }
            if asset.proxy_path.is_some() {
                return invalid("a nested sequence has no proxy");
            }
        }
        if self
            .sequences
            .keys()
            .any(|&sequence_id| self.sequence_contains(sequence_id, sequence_id))
        {
            return invalid("a sequence cannot contain itself");
        }
        Ok(())
    }
}
