//! Clip blend modes (`docs/QUESTIONS.md`, "Blend modes"): how a video clip
//! combines with the tracks beneath it. Normal is the default and is not
//! stored. Modes live beside the clips, like effects, so edits carry them by
//! clip ID.

use super::{Project, ProjectError, ProjectValidationError, TrackKind};
use prism_core::ClipId;
use std::collections::BTreeSet;

/// How a clip combines with what is beneath it.
#[derive(Clone, Copy, Debug, Default, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub enum ClipBlendMode {
    /// The clip covers what is beneath it, by its opacity.
    #[default]
    Normal,
    /// Darkens: the colours multiply.
    Multiply,
    /// Lightens: the inverse colours multiply.
    Screen,
    /// Lightens: the colours add, clamped.
    Add,
    /// Increases contrast: multiply in the darks, screen in the lights.
    Overlay,
}

impl ClipBlendMode {
    /// Every mode, in menu order.
    pub const ALL: [Self; 5] = [
        Self::Normal,
        Self::Multiply,
        Self::Screen,
        Self::Add,
        Self::Overlay,
    ];

    /// The stored and protocol name.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Normal => "normal",
            Self::Multiply => "multiply",
            Self::Screen => "screen",
            Self::Add => "add",
            Self::Overlay => "overlay",
        }
    }

    /// The name shown in Studio.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Normal => "Normal",
            Self::Multiply => "Multiply",
            Self::Screen => "Screen",
            Self::Add => "Add",
            Self::Overlay => "Overlay",
        }
    }

    /// The mode stored or sent as `name`.
    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|mode| mode.name() == name)
    }
}

impl Project {
    /// A clip's blend mode; Normal when none is set.
    #[must_use]
    pub fn clip_blend_mode(&self, clip_id: ClipId) -> ClipBlendMode {
        self.clip_blend_modes
            .get(&clip_id)
            .copied()
            .unwrap_or_default()
    }

    /// Every clip with a mode other than Normal.
    #[must_use]
    pub const fn clip_blend_modes(&self) -> &std::collections::BTreeMap<ClipId, ClipBlendMode> {
        &self.clip_blend_modes
    }

    /// Sets a clip's blend mode; Normal removes it. Commands validate first.
    pub fn set_clip_blend_mode(&mut self, clip_id: ClipId, mode: ClipBlendMode) {
        if mode == ClipBlendMode::Normal {
            self.clip_blend_modes.remove(&clip_id);
        } else {
            self.clip_blend_modes.insert(clip_id, mode);
        }
    }

    /// Drops modes of clips no longer on any timeline.
    pub(super) fn retain_live_clip_blend_modes(&mut self, live: &BTreeSet<ClipId>) {
        self.clip_blend_modes
            .retain(|clip_id, _| live.contains(clip_id));
    }

    pub(super) fn validate_clip_blend_modes(&self) -> Result<(), ProjectError> {
        let video: BTreeSet<ClipId> = self
            .sequences
            .values()
            .flat_map(|sequence| &sequence.tracks)
            .filter(|track| track.kind == TrackKind::Video)
            .flat_map(|track| &track.clips)
            .map(|clip| clip.id)
            .collect();
        if self
            .clip_blend_modes
            .keys()
            .any(|clip_id| !video.contains(clip_id))
        {
            return Err(ProjectValidationError::InvalidClipEffects {
                reason: "a blend mode references a missing or non-video clip",
            }
            .into());
        }
        Ok(())
    }
}
