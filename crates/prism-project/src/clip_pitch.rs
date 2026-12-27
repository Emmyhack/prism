//! Whether a re-timed audio clip keeps its pitch (`docs/QUESTIONS.md`,
//! "Maintain Audio Pitch (#572)"). Keeping it is the default and is not
//! stored; the set holds the clips whose pitch follows their speed, like
//! tape. Settings live beside the clips, so edits carry them by clip ID.

use super::{Project, ProjectError, ProjectValidationError, TrackKind};
use prism_core::ClipId;
use std::collections::BTreeSet;

impl Project {
    /// Whether a clip played at a speed other than 100% keeps its pitch.
    #[must_use]
    pub fn clip_maintains_pitch(&self, clip_id: ClipId) -> bool {
        !self.clip_pitch_follows_speed.contains(&clip_id)
    }

    /// Every audio clip whose pitch follows its speed.
    #[must_use]
    pub const fn clips_with_pitch_following_speed(&self) -> &BTreeSet<ClipId> {
        &self.clip_pitch_follows_speed
    }

    /// Sets whether a clip keeps its pitch. Commands validate first.
    pub fn set_clip_maintain_pitch(&mut self, clip_id: ClipId, maintain: bool) {
        if maintain {
            self.clip_pitch_follows_speed.remove(&clip_id);
        } else {
            self.clip_pitch_follows_speed.insert(clip_id);
        }
    }

    /// Drops settings of clips no longer on any timeline.
    pub(super) fn retain_live_clip_pitch(&mut self, live: &BTreeSet<ClipId>) {
        self.clip_pitch_follows_speed
            .retain(|clip_id| live.contains(clip_id));
    }

    pub(super) fn validate_clip_pitch(&self) -> Result<(), ProjectError> {
        let audio: BTreeSet<ClipId> = self
            .sequences
            .values()
            .flat_map(|sequence| &sequence.tracks)
            .filter(|track| track.kind == TrackKind::Audio)
            .flat_map(|track| &track.clips)
            .map(|clip| clip.id)
            .collect();
        if !self.clip_pitch_follows_speed.is_subset(&audio) {
            return Err(ProjectValidationError::InvalidClipEffects {
                reason: "a pitch setting references a missing or non-audio clip",
            }
            .into());
        }
        self.validate_track_names()?;
        Ok(())
    }
}
