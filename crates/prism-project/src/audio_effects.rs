//! Audio clip effects (`docs/QUESTIONS.md`, "Audio clip effects"): each audio
//! clip may carry an ordered stack of effects, applied to its source samples
//! before clip gain and fades. The stack lives beside the clip, like video
//! effects, so edits carry it by clip ID.

use super::{Project, ProjectError, ProjectValidationError, TrackKind};
use prism_core::ClipId;
use std::collections::{BTreeMap, BTreeSet};

/// Most audio effects one clip may carry.
pub const MAX_CLIP_AUDIO_EFFECTS: usize = 8;

/// One audio effect and its parameters.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum AudioEffectKind {
    /// Removes rumble and low hum below a cutoff (12 dB per octave).
    HighPass {
        /// Cutoff frequency in hertz, 20 to 1000.
        cutoff_hz: f32,
    },
    /// Three bands: a low shelf at 120 Hz, a bell at 1 kHz and a high shelf
    /// at 8 kHz.
    Equalizer {
        /// Low shelf gain in dB, -15 to 15.
        low_db: f32,
        /// Mid bell gain in dB, -15 to 15.
        mid_db: f32,
        /// High shelf gain in dB, -15 to 15.
        high_db: f32,
    },
    /// Evens out loud and quiet passages (10 ms attack, 120 ms release).
    Compressor {
        /// Level above which gain is reduced, -60 to 0 dBFS.
        threshold_db: f32,
        /// Input dB above the threshold per output dB, 1 to 20.
        ratio: f32,
        /// Gain added afterwards, 0 to 24 dB.
        makeup_db: f32,
    },
    /// Turns down steady background noise (hiss, hum, room tone) where it
    /// is not covered by the sound (`docs/QUESTIONS.md`, "Noise reduction").
    NoiseReduction {
        /// Most the noise is turned down, 0 to 40 dB.
        reduction_db: f32,
        /// How far above the noise floor a band still counts as noise, 0 to
        /// 20 dB.
        sensitivity_db: f32,
    },
    /// Cuts mains hum: narrow notches at a frequency and its harmonics
    /// (`docs/QUESTIONS.md`, "Hum removal").
    HumRemoval {
        /// Mains frequency, 40 to 70 Hz (50 or 60 in practice).
        frequency_hz: f32,
        /// Notches at the frequency and its multiples, 1 to 8 (rounded).
        harmonics: f32,
        /// Cut at the centre of each notch, 0 to 60 dB.
        reduction_db: f32,
    },
    /// Softens harsh "s" and "sh" sounds: turns down the band above a
    /// frequency while it is loud (`docs/QUESTIONS.md`, "De-esser").
    DeEsser {
        /// Where the sibilant band starts, 3000 to 10000 Hz.
        frequency_hz: f32,
        /// Band level above which it is turned down, -60 to 0 dBFS.
        threshold_db: f32,
        /// Most the band is turned down, 0 to 24 dB.
        reduction_db: f32,
    },
    /// Puts the sound in a small to medium room (`docs/QUESTIONS.md`,
    /// "Reverb"): a tail of up to about 0.9 s mixed under the dry sound.
    Reverb {
        /// Room size, 0 to 1: how long the tail lasts.
        size: f32,
        /// How quickly the tail loses its highs, 0 to 1.
        damping: f32,
        /// How much of the room is heard, 0 to 100 %.
        mix: f32,
    },
    /// Makes a voice recorded in an ordinary room sound closer and cleaner
    /// (`docs/QUESTIONS.md`, "Enhance Speech"): less rumble, noise and room,
    /// and a speech tone.
    EnhanceSpeech {
        /// How much is done, 0 to 100 %.
        amount: f32,
    },
    /// The right channel on both sides (`docs/QUESTIONS.md`, "Channel
    /// effects (#706)"), as for a microphone recorded on the right only.
    FillLeft,
    /// The left channel on both sides.
    FillRight,
    /// Left and right trade places.
    SwapChannels,
    /// A CLAP plugin (`docs/QUESTIONS.md`, "CLAP audio plugins"): which
    /// plugin and its settings are the project's entry `plugin`
    /// (`Project::audio_plugin`), one entry per effect. Its parameters are
    /// the plugin's own, so it has none of the fixed kind here.
    Plugin {
        /// The project's entry for this effect's plugin.
        plugin: prism_core::AudioPluginId,
    },
}

/// The audio effects the browser offers, with their default parameters.
pub const AUDIO_EFFECTS: [AudioEffectKind; 11] = [
    AudioEffectKind::HighPass { cutoff_hz: 80.0 },
    AudioEffectKind::Equalizer {
        low_db: 0.0,
        mid_db: 0.0,
        high_db: 0.0,
    },
    AudioEffectKind::Compressor {
        threshold_db: -18.0,
        ratio: 3.0,
        makeup_db: 0.0,
    },
    AudioEffectKind::NoiseReduction {
        reduction_db: 12.0,
        sensitivity_db: 6.0,
    },
    AudioEffectKind::HumRemoval {
        frequency_hz: 50.0,
        harmonics: 4.0,
        reduction_db: 30.0,
    },
    AudioEffectKind::DeEsser {
        frequency_hz: 6000.0,
        threshold_db: -30.0,
        reduction_db: 8.0,
    },
    AudioEffectKind::Reverb {
        size: 0.5,
        damping: 0.5,
        mix: 20.0,
    },
    AudioEffectKind::EnhanceSpeech { amount: 70.0 },
    AudioEffectKind::FillLeft,
    AudioEffectKind::FillRight,
    AudioEffectKind::SwapChannels,
];

impl AudioEffectKind {
    /// The effect's display name.
    #[must_use]
    pub const fn name(&self) -> &'static str {
        match self {
            Self::HighPass { .. } => "High-Pass Filter",
            Self::Equalizer { .. } => "Equalizer",
            Self::Compressor { .. } => "Compressor",
            Self::NoiseReduction { .. } => "Noise Reduction",
            Self::HumRemoval { .. } => "Hum Removal",
            Self::DeEsser { .. } => "De-esser",
            Self::Reverb { .. } => "Reverb",
            Self::EnhanceSpeech { .. } => "Enhance Speech",
            Self::FillLeft => "Fill Left with Right",
            Self::FillRight => "Fill Right with Left",
            Self::SwapChannels => "Swap Channels",
            Self::Plugin { .. } => "Plugin",
        }
    }

    /// The same effect with its default parameters.
    #[must_use]
    pub fn reset(&self) -> Self {
        AUDIO_EFFECTS
            .iter()
            .copied()
            .find(|effect| effect.name() == self.name())
            .unwrap_or(*self)
    }

    /// Each parameter's label and allowed range, in `values` order.
    #[must_use]
    pub const fn ranges(&self) -> &'static [(&'static str, f32, f32)] {
        match self {
            Self::HighPass { .. } => &[("Cutoff (Hz)", 20.0, 1000.0)],
            Self::Equalizer { .. } => &[
                ("Low (dB)", -15.0, 15.0),
                ("Mid (dB)", -15.0, 15.0),
                ("High (dB)", -15.0, 15.0),
            ],
            Self::Compressor { .. } => &[
                ("Threshold (dB)", -60.0, 0.0),
                ("Ratio", 1.0, 20.0),
                ("Makeup (dB)", 0.0, 24.0),
            ],
            Self::NoiseReduction { .. } => &[
                ("Reduction (dB)", 0.0, 40.0),
                ("Sensitivity (dB)", 0.0, 20.0),
            ],
            Self::HumRemoval { .. } => &[
                ("Frequency (Hz)", 40.0, 70.0),
                ("Harmonics", 1.0, 8.0),
                ("Reduction (dB)", 0.0, 60.0),
            ],
            Self::DeEsser { .. } => &[
                ("Frequency (Hz)", 3000.0, 10000.0),
                ("Threshold (dB)", -60.0, 0.0),
                ("Reduction (dB)", 0.0, 24.0),
            ],
            Self::Reverb { .. } => &[
                ("Size", 0.0, 1.0),
                ("Damping", 0.0, 1.0),
                ("Mix (%)", 0.0, 100.0),
            ],
            Self::EnhanceSpeech { .. } => &[("Amount (%)", 0.0, 100.0)],
            Self::FillLeft | Self::FillRight | Self::SwapChannels | Self::Plugin { .. } => &[],
        }
    }

    /// Every parameter as a flat list, in `ranges` order.
    #[must_use]
    pub fn values(&self) -> Vec<f32> {
        match *self {
            Self::HighPass { cutoff_hz } => vec![cutoff_hz],
            Self::Equalizer {
                low_db,
                mid_db,
                high_db,
            } => vec![low_db, mid_db, high_db],
            Self::Compressor {
                threshold_db,
                ratio,
                makeup_db,
            } => vec![threshold_db, ratio, makeup_db],
            Self::NoiseReduction {
                reduction_db,
                sensitivity_db,
            } => vec![reduction_db, sensitivity_db],
            Self::HumRemoval {
                frequency_hz,
                harmonics,
                reduction_db,
            } => vec![frequency_hz, harmonics, reduction_db],
            Self::DeEsser {
                frequency_hz,
                threshold_db,
                reduction_db,
            } => vec![frequency_hz, threshold_db, reduction_db],
            Self::Reverb { size, damping, mix } => vec![size, damping, mix],
            Self::EnhanceSpeech { amount } => vec![amount],
            Self::FillLeft | Self::FillRight | Self::SwapChannels | Self::Plugin { .. } => {
                Vec::new()
            }
        }
    }

    /// The same kind with parameters from `values`; `None` for a wrong count.
    #[must_use]
    pub fn with_values(&self, values: &[f32]) -> Option<Self> {
        Some(match (*self, values) {
            (Self::HighPass { .. }, &[cutoff_hz]) => Self::HighPass { cutoff_hz },
            (Self::Equalizer { .. }, &[low_db, mid_db, high_db]) => Self::Equalizer {
                low_db,
                mid_db,
                high_db,
            },
            (Self::Compressor { .. }, &[threshold_db, ratio, makeup_db]) => Self::Compressor {
                threshold_db,
                ratio,
                makeup_db,
            },
            (Self::NoiseReduction { .. }, &[reduction_db, sensitivity_db]) => {
                Self::NoiseReduction {
                    reduction_db,
                    sensitivity_db,
                }
            }
            (Self::HumRemoval { .. }, &[frequency_hz, harmonics, reduction_db]) => {
                Self::HumRemoval {
                    frequency_hz,
                    harmonics,
                    reduction_db,
                }
            }
            (Self::DeEsser { .. }, &[frequency_hz, threshold_db, reduction_db]) => Self::DeEsser {
                frequency_hz,
                threshold_db,
                reduction_db,
            },
            (Self::Reverb { .. }, &[size, damping, mix]) => Self::Reverb { size, damping, mix },
            (Self::EnhanceSpeech { .. }, &[amount]) => Self::EnhanceSpeech { amount },
            (
                fixed @ (Self::FillLeft
                | Self::FillRight
                | Self::SwapChannels
                | Self::Plugin { .. }),
                &[],
            ) => fixed,
            _ => return None,
        })
    }

    /// Whether every parameter is finite and in range.
    #[must_use]
    pub fn is_valid(&self) -> bool {
        self.values()
            .iter()
            .zip(self.ranges())
            .all(|(value, (_, low, high))| value.is_finite() && (*low..=*high).contains(value))
    }
}

/// One effect in an audio clip's stack.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AudioEffect {
    /// Whether the effect is applied; a bypassed effect keeps its settings.
    pub enabled: bool,
    /// The effect and its parameters.
    pub kind: AudioEffectKind,
}

impl AudioEffect {
    /// An enabled effect.
    #[must_use]
    pub const fn new(kind: AudioEffectKind) -> Self {
        Self {
            enabled: true,
            kind,
        }
    }
}

impl Project {
    /// An audio clip's effects in the order they apply; empty when none.
    #[must_use]
    pub fn clip_audio_effects(&self, clip_id: ClipId) -> &[AudioEffect] {
        self.clip_audio_effects
            .get(&clip_id)
            .map_or(&[], Vec::as_slice)
    }

    /// Every clip's audio effects, for persistence and inspection.
    #[must_use]
    pub const fn all_clip_audio_effects(&self) -> &BTreeMap<ClipId, Vec<AudioEffect>> {
        &self.clip_audio_effects
    }

    /// Replaces a clip's audio effects; an empty list removes them.
    pub fn set_clip_audio_effects(&mut self, clip_id: ClipId, effects: Vec<AudioEffect>) {
        if effects.is_empty() {
            self.clip_audio_effects.remove(&clip_id);
        } else {
            self.clip_audio_effects.insert(clip_id, effects);
        }
    }

    /// Drops audio effects of clips no longer on any timeline.
    pub(super) fn retain_live_clip_audio_effects(&mut self, live: &BTreeSet<ClipId>) {
        self.clip_audio_effects
            .retain(|clip_id, _| live.contains(clip_id));
    }

    pub(super) fn validate_clip_audio_effects(&self) -> Result<(), ProjectError> {
        let audio: BTreeSet<ClipId> = self
            .sequences
            .values()
            .flat_map(|sequence| &sequence.tracks)
            .filter(|track| track.kind == TrackKind::Audio)
            .flat_map(|track| &track.clips)
            .map(|clip| clip.id)
            .collect();
        for (clip_id, effects) in &self.clip_audio_effects {
            let reason = if !audio.contains(clip_id) {
                Some("audio effects reference a missing or non-audio clip")
            } else if effects.is_empty() || effects.len() > MAX_CLIP_AUDIO_EFFECTS {
                Some("a clip has no audio effects or too many")
            } else if effects.iter().any(|effect| !effect.kind.is_valid()) {
                Some("an audio effect parameter is out of range")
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

#[cfg(test)]
mod tests {
    use super::{AUDIO_EFFECTS, AudioEffectKind};

    #[test]
    fn defaults_are_valid_and_values_round_trip() {
        for kind in AUDIO_EFFECTS {
            assert!(kind.is_valid(), "{}", kind.name());
            assert_eq!(kind.with_values(&kind.values()), Some(kind));
            assert_eq!(kind.values().len(), kind.ranges().len());
        }
        assert!(!AudioEffectKind::HighPass { cutoff_hz: 5.0 }.is_valid());
        assert!(
            !AudioEffectKind::Compressor {
                threshold_db: -10.0,
                ratio: 0.5,
                makeup_db: 0.0
            }
            .is_valid()
        );
        assert_eq!(AUDIO_EFFECTS[0].with_values(&[1.0, 2.0]), None);
    }
}
