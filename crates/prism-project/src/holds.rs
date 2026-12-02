//! Frame hold (`docs/QUESTIONS.md`, "Frame hold"): a video clip may show one
//! source frame for its whole length. The held source time lives beside the
//! clip, like keyframes and fades, so edits carry it by clip ID.

use super::{Project, ProjectError, ProjectValidationError, TrackKind};
use prism_core::ClipId;
use prism_timeline::RationalTime;
use std::collections::BTreeSet;

impl Project {
    /// The source time a clip holds, if it holds a frame.
    #[must_use]
    pub fn clip_hold(&self, clip_id: ClipId) -> Option<RationalTime> {
        self.clip_holds.get(&clip_id).copied()
    }

    /// Every held clip, for persistence and inspection.
    #[must_use]
    pub const fn clip_holds(&self) -> &std::collections::BTreeMap<ClipId, RationalTime> {
        &self.clip_holds
    }

    /// Holds a clip on the frame at source time `hold`, or releases it.
    /// Commands validate before commit.
    pub fn set_clip_hold(&mut self, clip_id: ClipId, hold: Option<RationalTime>) {
        match hold {
            Some(time) => self.clip_holds.insert(clip_id, time),
            None => self.clip_holds.remove(&clip_id),
        };
    }

    /// Gives `to` the same hold as `from` (a split's other half, a copy).
    pub fn copy_clip_hold(&mut self, from: ClipId, to: ClipId) {
        let hold = self.clip_hold(from);
        self.set_clip_hold(to, hold);
    }

    /// Drops holds of clips no longer on any timeline. The command engine
    /// calls this before validating each transaction.
    pub fn retain_live_clip_holds(&mut self) {
        let live: BTreeSet<ClipId> = self
            .sequences
            .values()
            .flat_map(|sequence| &sequence.tracks)
            .flat_map(|track| &track.clips)
            .map(|clip| clip.id)
            .collect();
        self.clip_holds.retain(|clip_id, _| live.contains(clip_id));
    }

    pub(super) fn validate_clip_holds(&self) -> Result<(), ProjectError> {
        let video: BTreeSet<ClipId> = self
            .sequences
            .values()
            .flat_map(|sequence| &sequence.tracks)
            .filter(|track| track.kind == TrackKind::Video)
            .flat_map(|track| &track.clips)
            .map(|clip| clip.id)
            .collect();
        for (clip_id, time) in &self.clip_holds {
            if !video.contains(clip_id) {
                return Err(ProjectValidationError::InvalidClipHold {
                    reason: "a hold references a missing or non-video clip",
                }
                .into());
            }
            if !time.is_non_negative() {
                return Err(ProjectValidationError::InvalidClipHold {
                    reason: "a held frame time is negative",
                }
                .into());
            }
        }
        Ok(())
    }
}
