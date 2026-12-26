//! How a retimed clip's frames are made (`docs/QUESTIONS.md`, "Smooth slow
//! motion (#565)"). Nearest is the default and is not stored. Settings live
//! beside the clips, like blend modes, so edits carry them by clip ID.

use super::{Project, ProjectError, ProjectValidationError, TrackKind};
use prism_core::ClipId;
use std::collections::{BTreeMap, BTreeSet};

/// How a clip played at a speed other than 100% fills the frames between
/// its source frames.
#[derive(Clone, Copy, Debug, Default, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub enum FrameSampling {
    /// The nearest source frame: frames repeat when slowed.
    #[default]
    Nearest,
    /// The two neighbouring source frames mixed by their distance.
    Blend,
    /// New frames drawn along the motion between source frames.
    OpticalFlow,
}

impl FrameSampling {
    /// Every setting, in menu order.
    pub const ALL: [Self; 3] = [Self::Nearest, Self::Blend, Self::OpticalFlow];

    /// The stored and protocol name.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Nearest => "nearest",
            Self::Blend => "blend",
            Self::OpticalFlow => "opticalFlow",
        }
    }

    /// The setting stored or sent as `name`.
    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|setting| setting.name() == name)
    }
}

impl Project {
    /// A clip's frame sampling; Nearest when none is set.
    #[must_use]
    pub fn clip_frame_sampling(&self, clip_id: ClipId) -> FrameSampling {
        self.clip_frame_sampling
            .get(&clip_id)
            .copied()
            .unwrap_or_default()
    }

    /// Every clip with a setting other than Nearest.
    #[must_use]
    pub const fn clip_frame_samplings(&self) -> &BTreeMap<ClipId, FrameSampling> {
        &self.clip_frame_sampling
    }

    /// Sets a clip's frame sampling; Nearest removes it. Commands validate
    /// first.
    pub fn set_clip_frame_sampling(&mut self, clip_id: ClipId, sampling: FrameSampling) {
        if sampling == FrameSampling::Nearest {
            self.clip_frame_sampling.remove(&clip_id);
        } else {
            self.clip_frame_sampling.insert(clip_id, sampling);
        }
    }

    /// Drops settings of clips no longer on any timeline.
    pub(super) fn retain_live_clip_frame_sampling(&mut self, live: &BTreeSet<ClipId>) {
        self.clip_frame_sampling
            .retain(|clip_id, _| live.contains(clip_id));
    }

    pub(super) fn validate_clip_frame_sampling(&self) -> Result<(), ProjectError> {
        let video: BTreeSet<ClipId> = self
            .sequences
            .values()
            .flat_map(|sequence| &sequence.tracks)
            .filter(|track| track.kind == TrackKind::Video)
            .flat_map(|track| &track.clips)
            .map(|clip| clip.id)
            .collect();
        if self
            .clip_frame_sampling
            .keys()
            .any(|clip_id| !video.contains(clip_id))
        {
            return Err(ProjectValidationError::InvalidClipEffects {
                reason: "a frame sampling setting references a missing or non-video clip",
            }
            .into());
        }
        Ok(())
    }
}
