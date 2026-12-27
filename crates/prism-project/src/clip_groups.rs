//! Clip groups (`docs/QUESTIONS.md`, "Clip groups"): clips that select,
//! move and delete together, on any tracks including the same one. A group
//! is separate from a link, which keeps one take's picture and sound in
//! sync; a clip may be in a link and a group at once, and in at most one
//! group.

use super::{Project, ProjectError, ProjectValidationError};
use prism_core::{ClipId, GroupId, SequenceId};
use std::collections::{BTreeMap, BTreeSet};

/// Clips that select and edit together.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ClipGroup {
    /// Stable group identifier.
    pub id: GroupId,
    /// Sequence that owns every member clip.
    pub sequence_id: SequenceId,
    /// Member clips; at least two.
    pub clips: BTreeSet<ClipId>,
}

impl Project {
    /// Every clip group, in identifier order.
    pub fn clip_groups(&self) -> impl Iterator<Item = &ClipGroup> {
        self.clip_groups.values()
    }

    /// The group holding `clip_id`, if any.
    #[must_use]
    pub fn group_of_clip(&self, clip_id: ClipId) -> Option<&ClipGroup> {
        self.clip_groups
            .values()
            .find(|group| group.clips.contains(&clip_id))
    }

    /// Inserts or replaces a group. Commands validate before committing.
    pub fn insert_clip_group(&mut self, group: ClipGroup) {
        self.clip_groups.insert(group.id, group);
    }

    /// Removes a group, returning it if it existed.
    pub fn remove_clip_group(&mut self, group_id: GroupId) -> Option<ClipGroup> {
        self.clip_groups.remove(&group_id)
    }

    /// Every group, for persistence.
    #[must_use]
    pub const fn all_clip_groups(&self) -> &BTreeMap<GroupId, ClipGroup> {
        &self.clip_groups
    }

    /// Drops clips no longer on any timeline from their groups, and groups
    /// left with fewer than two clips.
    pub(super) fn retain_live_clip_groups(&mut self, live: &BTreeSet<ClipId>) {
        for group in self.clip_groups.values_mut() {
            group.clips.retain(|clip_id| live.contains(clip_id));
        }
        self.clip_groups.retain(|_, group| group.clips.len() >= 2);
    }

    pub(super) fn validate_clip_groups(&self) -> Result<(), ProjectError> {
        let invalid = |reason| Err(ProjectValidationError::InvalidClipGroup { reason }.into());
        let mut seen = BTreeSet::new();
        for (id, group) in &self.clip_groups {
            if *id != group.id {
                return invalid("a group is stored under another ID");
            }
            if group.clips.len() < 2 {
                return invalid("a group has fewer than two clips");
            }
            let Some(sequence) = self.sequences.get(&group.sequence_id) else {
                return invalid("a group names a missing sequence");
            };
            let members: BTreeSet<ClipId> = sequence
                .tracks
                .iter()
                .flat_map(|track| &track.clips)
                .map(|clip| clip.id)
                .collect();
            for clip in &group.clips {
                if !members.contains(clip) {
                    return invalid("a group names a clip outside its sequence");
                }
                if !seen.insert(*clip) {
                    return invalid("a clip is in more than one group");
                }
            }
        }
        Ok(())
    }
}
