//! Clip Enable (`docs/QUESTIONS.md`, "Clip Enable (#682)"): a disabled clip
//! stays on the timeline with every setting but is left out of the picture
//! and the mix. Enabled is the default and is not stored; the set holds the
//! disabled clips, beside the clips, so edits carry it by clip ID.

use super::{Project, ProjectError, ProjectValidationError};
use prism_core::ClipId;
use std::collections::BTreeSet;

impl Project {
    /// Whether a clip is shown and heard.
    #[must_use]
    pub fn clip_enabled(&self, clip_id: ClipId) -> bool {
        !self.clip_disabled.contains(&clip_id)
    }

    /// Every disabled clip.
    #[must_use]
    pub const fn disabled_clips(&self) -> &BTreeSet<ClipId> {
        &self.clip_disabled
    }

    /// Enables or disables a clip. Commands validate first.
    pub fn set_clip_enabled(&mut self, clip_id: ClipId, enabled: bool) {
        if enabled {
            self.clip_disabled.remove(&clip_id);
        } else {
            self.clip_disabled.insert(clip_id);
        }
    }

    /// This project as output sees it: sources at their file rates
    /// ([`Project::at_file_rates`]) and disabled clips taken off their
    /// tracks with the transitions touching them, or `None` when that
    /// changes nothing.
    ///
    /// # Errors
    ///
    /// When a time cannot be represented.
    pub fn for_output(&self) -> Result<Option<Self>, prism_timeline::TimeError> {
        let conformed = self.at_file_rates()?;
        if self.clip_disabled.is_empty() {
            return Ok(conformed);
        }
        let mut output = conformed.unwrap_or_else(|| self.clone());
        let disabled = &self.clip_disabled;
        for sequence in output.sequences.values_mut() {
            for track in &mut sequence.tracks {
                track.clips.retain(|clip| !disabled.contains(&clip.id));
            }
            sequence.transitions.retain(|transition| {
                !disabled.contains(&transition.outgoing_clip)
                    && !disabled.contains(&transition.incoming_clip)
            });
        }
        Ok(Some(output))
    }

    /// Drops settings of clips no longer on any timeline.
    pub(super) fn retain_live_clip_enable(&mut self, live: &BTreeSet<ClipId>) {
        self.clip_disabled.retain(|clip_id| live.contains(clip_id));
    }

    pub(super) fn validate_clip_enable(&self) -> Result<(), ProjectError> {
        let clips: BTreeSet<ClipId> = self
            .sequences
            .values()
            .flat_map(|sequence| &sequence.tracks)
            .flat_map(|track| &track.clips)
            .map(|clip| clip.id)
            .collect();
        if !self.clip_disabled.is_subset(&clips) {
            return Err(ProjectValidationError::InvalidClipEffects {
                reason: "a disabled clip is missing",
            }
            .into());
        }
        Ok(())
    }
}
