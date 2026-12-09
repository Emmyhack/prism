//! Audio clip types (`docs/QUESTIONS.md`, "Sound panel"): what an audio clip
//! holds, so the Sound panel can offer the right controls and later mixing
//! features (such as lowering music under dialogue) know which clips are
//! which. Untyped is the default and is not stored. Types live beside the
//! clips, like effects, so edits carry them by clip ID.

use super::{Project, ProjectError, ProjectValidationError, TrackKind};
use prism_core::ClipId;
use std::collections::{BTreeMap, BTreeSet};

/// What an audio clip holds.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub enum AudioClipType {
    /// Speech: interviews, voice-over, presenters.
    Dialogue,
    /// Music beds and songs.
    Music,
    /// Sound effects: hits, whooshes, Foley.
    Sfx,
    /// Room tone and background atmosphere.
    Ambience,
}

impl AudioClipType {
    /// Every type, in panel order.
    pub const ALL: [Self; 4] = [Self::Dialogue, Self::Music, Self::Sfx, Self::Ambience];

    /// The stored and protocol name.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Dialogue => "dialogue",
            Self::Music => "music",
            Self::Sfx => "sfx",
            Self::Ambience => "ambience",
        }
    }

    /// The name shown in Studio.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Dialogue => "Dialogue",
            Self::Music => "Music",
            Self::Sfx => "SFX",
            Self::Ambience => "Ambience",
        }
    }

    /// The type stored or sent as `name`.
    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|kind| kind.name() == name)
    }
}

impl Project {
    /// An audio clip's type, if one is set.
    #[must_use]
    pub fn clip_audio_type(&self, clip_id: ClipId) -> Option<AudioClipType> {
        self.clip_audio_types.get(&clip_id).copied()
    }

    /// Every typed audio clip.
    #[must_use]
    pub const fn clip_audio_types(&self) -> &BTreeMap<ClipId, AudioClipType> {
        &self.clip_audio_types
    }

    /// Sets or clears a clip's type. Commands validate first.
    pub fn set_clip_audio_type(&mut self, clip_id: ClipId, kind: Option<AudioClipType>) {
        match kind {
            Some(kind) => {
                self.clip_audio_types.insert(clip_id, kind);
            }
            None => {
                self.clip_audio_types.remove(&clip_id);
            }
        }
    }

    /// Drops types of clips no longer on any timeline.
    pub(super) fn retain_live_clip_audio_types(&mut self, live: &BTreeSet<ClipId>) {
        self.clip_audio_types
            .retain(|clip_id, _| live.contains(clip_id));
    }

    pub(super) fn validate_clip_audio_types(&self) -> Result<(), ProjectError> {
        let audio: BTreeSet<ClipId> = self
            .sequences
            .values()
            .flat_map(|sequence| &sequence.tracks)
            .filter(|track| track.kind == TrackKind::Audio)
            .flat_map(|track| &track.clips)
            .map(|clip| clip.id)
            .collect();
        if self
            .clip_audio_types
            .keys()
            .any(|clip_id| !audio.contains(clip_id))
        {
            return Err(ProjectValidationError::InvalidClipEffects {
                reason: "an audio type references a missing or non-audio clip",
            }
            .into());
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::AudioClipType;

    #[test]
    fn names_round_trip() {
        for kind in AudioClipType::ALL {
            assert_eq!(AudioClipType::from_name(kind.name()), Some(kind));
        }
        assert_eq!(AudioClipType::from_name("speech"), None);
    }
}
