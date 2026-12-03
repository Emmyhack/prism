//! Video clip effects (`docs/QUESTIONS.md`, "Video effects"): each video clip
//! may carry an ordered stack of effects, applied to the source picture
//! before the clip's motion transform. The stack lives beside the clip, like
//! keyframes and holds, so edits carry it by clip ID.

use super::{Project, ProjectError, ProjectValidationError, TrackKind};
use prism_core::ClipId;
use std::collections::{BTreeMap, BTreeSet};

/// Most effects one clip may carry.
pub const MAX_CLIP_EFFECTS: usize = 16;

/// One effect and its parameters. Parameters are static for the clip.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum VideoEffectKind {
    /// Exposure, contrast, saturation and white balance.
    BasicColor {
        /// Exposure change in stops, -4 to 4.
        exposure: f32,
        /// Contrast change, -1 to 1; 0 is unchanged.
        contrast: f32,
        /// Saturation change, -1 (greyscale) to 1 (double); 0 is unchanged.
        saturation: f32,
        /// White balance, -1 (cooler) to 1 (warmer).
        temperature: f32,
        /// Green (-1) to magenta (1).
        tint: f32,
    },
    /// A Gaussian blur.
    GaussianBlur {
        /// Blur radius in sequence-frame pixels, 0 to 100.
        radius: f32,
    },
    /// An unsharp-mask sharpen.
    Sharpen {
        /// Sharpening strength, 0 to 3.
        amount: f32,
    },
    /// Removes all colour.
    BlackAndWhite,
    /// Darkens the corners.
    Vignette {
        /// Strength, 0 (none) to 1 (strongest).
        amount: f32,
    },
}

/// The effects the browser offers, with their default parameters.
pub const VIDEO_EFFECTS: [VideoEffectKind; 5] = [
    VideoEffectKind::BasicColor {
        exposure: 0.0,
        contrast: 0.0,
        saturation: 0.0,
        temperature: 0.0,
        tint: 0.0,
    },
    VideoEffectKind::GaussianBlur { radius: 10.0 },
    VideoEffectKind::Sharpen { amount: 1.0 },
    VideoEffectKind::BlackAndWhite,
    VideoEffectKind::Vignette { amount: 0.5 },
];

impl VideoEffectKind {
    /// The effect's display name.
    #[must_use]
    pub const fn name(&self) -> &'static str {
        match self {
            Self::BasicColor { .. } => "Basic Colour",
            Self::GaussianBlur { .. } => "Gaussian Blur",
            Self::Sharpen { .. } => "Sharpen",
            Self::BlackAndWhite => "Black & White",
            Self::Vignette { .. } => "Vignette",
        }
    }

    /// The same effect with its default parameters.
    #[must_use]
    pub fn reset(&self) -> Self {
        VIDEO_EFFECTS
            .iter()
            .copied()
            .find(|effect| effect.name() == self.name())
            .unwrap_or(*self)
    }

    /// Whether every parameter is finite and in range.
    #[must_use]
    pub fn is_valid(&self) -> bool {
        let within =
            |value: f32, low: f32, high: f32| value.is_finite() && (low..=high).contains(&value);
        match *self {
            Self::BasicColor {
                exposure,
                contrast,
                saturation,
                temperature,
                tint,
            } => {
                within(exposure, -4.0, 4.0)
                    && within(contrast, -1.0, 1.0)
                    && within(saturation, -1.0, 1.0)
                    && within(temperature, -1.0, 1.0)
                    && within(tint, -1.0, 1.0)
            }
            Self::GaussianBlur { radius } => within(radius, 0.0, 100.0),
            Self::Sharpen { amount } => within(amount, 0.0, 3.0),
            Self::BlackAndWhite => true,
            Self::Vignette { amount } => within(amount, 0.0, 1.0),
        }
    }
}

/// One effect in a clip's stack.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct VideoEffect {
    /// Whether the effect is applied; a bypassed effect keeps its settings.
    pub enabled: bool,
    /// The effect and its parameters.
    pub kind: VideoEffectKind,
}

impl VideoEffect {
    /// An enabled effect.
    #[must_use]
    pub const fn new(kind: VideoEffectKind) -> Self {
        Self {
            enabled: true,
            kind,
        }
    }
}

impl Project {
    /// A clip's effects in the order they apply; empty when it has none.
    #[must_use]
    pub fn clip_effects(&self, clip_id: ClipId) -> &[VideoEffect] {
        self.clip_effects.get(&clip_id).map_or(&[], Vec::as_slice)
    }

    /// Every clip's effects, for persistence and inspection.
    #[must_use]
    pub const fn all_clip_effects(&self) -> &BTreeMap<ClipId, Vec<VideoEffect>> {
        &self.clip_effects
    }

    /// Replaces a clip's effects; an empty list removes them. Commands
    /// validate before commit.
    pub fn set_clip_effects(&mut self, clip_id: ClipId, effects: Vec<VideoEffect>) {
        if effects.is_empty() {
            self.clip_effects.remove(&clip_id);
        } else {
            self.clip_effects.insert(clip_id, effects);
        }
    }

    /// Gives `to` the same effects as `from` (a split's other half, a copy).
    pub fn copy_clip_effects(&mut self, from: ClipId, to: ClipId) {
        let effects = self.clip_effects(from).to_vec();
        self.set_clip_effects(to, effects);
    }

    /// Drops effects of clips no longer on any timeline. The command engine
    /// calls this before validating each transaction.
    pub fn retain_live_clip_effects(&mut self) {
        let live: BTreeSet<ClipId> = self
            .sequences
            .values()
            .flat_map(|sequence| &sequence.tracks)
            .flat_map(|track| &track.clips)
            .map(|clip| clip.id)
            .collect();
        self.clip_effects
            .retain(|clip_id, _| live.contains(clip_id));
    }

    pub(super) fn validate_clip_effects(&self) -> Result<(), ProjectError> {
        let video: BTreeSet<ClipId> = self
            .sequences
            .values()
            .flat_map(|sequence| &sequence.tracks)
            .filter(|track| track.kind == TrackKind::Video)
            .flat_map(|track| &track.clips)
            .map(|clip| clip.id)
            .collect();
        for (clip_id, effects) in &self.clip_effects {
            let reason = if !video.contains(clip_id) {
                Some("effects reference a missing or non-video clip")
            } else if effects.is_empty() || effects.len() > MAX_CLIP_EFFECTS {
                Some("a clip has no effects or too many")
            } else if effects.iter().any(|effect| !effect.kind.is_valid()) {
                Some("an effect parameter is out of range")
            } else {
                None
            };
            if let Some(reason) = reason {
                return Err(ProjectValidationError::InvalidClipEffects { reason }.into());
            }
        }
        Ok(())
    }
}
