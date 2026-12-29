//! Protocol shapes for audio clip effects (`docs/QUESTIONS.md`, "Audio clip
//! effects"). An effect on the wire is `{"type": "highPass", "enabled": true,
//! "cutoffHz": 80}`; `enabled` defaults to true and equalizer gains to 0.

use super::{ClipId, Command, Deserialize, SequenceId, Serialize, TrackId, Uuid};
use prism_project::{AudioEffect, AudioEffectKind};

/// An audio effect and its settings.
#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq)]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum AudioEffectKindDto {
    /// High-pass filter, cutoff 20 to 1000 Hz.
    HighPass {
        /// Cutoff frequency in hertz.
        cutoff_hz: f32,
    },
    /// Low shelf 120 Hz, bell 1 kHz, high shelf 8 kHz; each -15 to 15 dB,
    /// default 0.
    Equalizer {
        /// Low shelf gain in dB.
        #[serde(default)]
        low_db: f32,
        /// Mid bell gain in dB.
        #[serde(default)]
        mid_db: f32,
        /// High shelf gain in dB.
        #[serde(default)]
        high_db: f32,
    },
    /// Compressor: threshold -60 to 0 dBFS, ratio 1 to 20, makeup 0 to 24 dB.
    Compressor {
        /// Threshold in dBFS.
        threshold_db: f32,
        /// Ratio.
        ratio: f32,
        /// Makeup gain in dB.
        #[serde(default)]
        makeup_db: f32,
    },
    /// Noise reduction: reduction 0 to 40 dB (default 12), sensitivity 0 to
    /// 20 dB (default 6).
    NoiseReduction {
        /// Most the noise is turned down, in dB.
        #[serde(default = "default_reduction")]
        reduction_db: f32,
        /// How far above the noise floor a band still counts as noise, in dB.
        #[serde(default = "default_sensitivity")]
        sensitivity_db: f32,
    },
    /// Hum removal: frequency 40 to 70 Hz (default 50), harmonics 1 to 8
    /// (default 4), reduction 0 to 60 dB (default 30).
    HumRemoval {
        /// Mains frequency in hertz.
        #[serde(default = "default_hum_frequency")]
        frequency_hz: f32,
        /// Notches at the frequency and its multiples.
        #[serde(default = "default_hum_harmonics")]
        harmonics: f32,
        /// Cut at the centre of each notch, in dB.
        #[serde(default = "default_hum_reduction")]
        reduction_db: f32,
    },
    /// De-esser: frequency 3000 to 10000 Hz (default 6000), threshold -60
    /// to 0 dBFS (default -30), reduction 0 to 24 dB (default 8).
    DeEsser {
        /// Where the sibilant band starts, in hertz.
        #[serde(default = "default_de_ess_frequency")]
        frequency_hz: f32,
        /// Band level above which it is turned down, in dBFS.
        #[serde(default = "default_de_ess_threshold")]
        threshold_db: f32,
        /// Most the band is turned down, in dB.
        #[serde(default = "default_de_ess_reduction")]
        reduction_db: f32,
    },
    /// Reverb: size 0 to 1 (default 0.5), damping 0 to 1 (default 0.5), mix
    /// 0 to 100 % (default 20).
    Reverb {
        /// Room size: how long the tail lasts.
        #[serde(default = "half")]
        size: f32,
        /// How quickly the tail loses its highs.
        #[serde(default = "half")]
        damping: f32,
        /// How much of the room is heard, in percent.
        #[serde(default = "default_reverb_mix")]
        mix: f32,
    },
    /// Enhance Speech: amount 0 to 100 % (default 70).
    EnhanceSpeech {
        /// How much is done, in percent.
        #[serde(default = "default_enhance_amount")]
        amount: f32,
    },
    /// The right channel on both sides.
    FillLeft,
    /// The left channel on both sides.
    FillRight,
    /// Left and right trade places.
    SwapChannels,
    /// A CLAP plugin: names the project's entry for its plugin and settings,
    /// which the effect added with it (Studio's Effects browser does both).
    Plugin {
        /// The project's plugin entry.
        plugin: Uuid,
    },
}

const fn half() -> f32 {
    0.5
}

const fn default_reverb_mix() -> f32 {
    20.0
}

const fn default_enhance_amount() -> f32 {
    70.0
}

const fn default_de_ess_frequency() -> f32 {
    6000.0
}

const fn default_de_ess_threshold() -> f32 {
    -30.0
}

const fn default_de_ess_reduction() -> f32 {
    8.0
}

const fn default_hum_frequency() -> f32 {
    50.0
}

const fn default_hum_harmonics() -> f32 {
    4.0
}

const fn default_hum_reduction() -> f32 {
    30.0
}

const fn default_reduction() -> f32 {
    12.0
}

const fn default_sensitivity() -> f32 {
    6.0
}

const fn enabled() -> bool {
    true
}

/// One effect in an audio clip's stack.
#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct AudioEffectDto {
    /// Whether the effect applies; false bypasses it. Defaults to true.
    #[serde(default = "enabled")]
    pub enabled: bool,
    /// The effect and its settings.
    #[serde(flatten)]
    pub kind: AudioEffectKindDto,
}

impl From<AudioEffectDto> for AudioEffect {
    fn from(value: AudioEffectDto) -> Self {
        let kind = match value.kind {
            AudioEffectKindDto::HighPass { cutoff_hz } => AudioEffectKind::HighPass { cutoff_hz },
            AudioEffectKindDto::Equalizer {
                low_db,
                mid_db,
                high_db,
            } => AudioEffectKind::Equalizer {
                low_db,
                mid_db,
                high_db,
            },
            AudioEffectKindDto::Compressor {
                threshold_db,
                ratio,
                makeup_db,
            } => AudioEffectKind::Compressor {
                threshold_db,
                ratio,
                makeup_db,
            },
            AudioEffectKindDto::NoiseReduction {
                reduction_db,
                sensitivity_db,
            } => AudioEffectKind::NoiseReduction {
                reduction_db,
                sensitivity_db,
            },
            AudioEffectKindDto::HumRemoval {
                frequency_hz,
                harmonics,
                reduction_db,
            } => AudioEffectKind::HumRemoval {
                frequency_hz,
                harmonics,
                reduction_db,
            },
            AudioEffectKindDto::DeEsser {
                frequency_hz,
                threshold_db,
                reduction_db,
            } => AudioEffectKind::DeEsser {
                frequency_hz,
                threshold_db,
                reduction_db,
            },
            AudioEffectKindDto::Reverb { size, damping, mix } => {
                AudioEffectKind::Reverb { size, damping, mix }
            }
            AudioEffectKindDto::EnhanceSpeech { amount } => {
                AudioEffectKind::EnhanceSpeech { amount }
            }
            AudioEffectKindDto::FillLeft => AudioEffectKind::FillLeft,
            AudioEffectKindDto::FillRight => AudioEffectKind::FillRight,
            AudioEffectKindDto::SwapChannels => AudioEffectKind::SwapChannels,
            AudioEffectKindDto::Plugin { plugin } => AudioEffectKind::Plugin {
                plugin: prism_core::AudioPluginId::from_uuid(plugin),
            },
        };
        Self {
            enabled: value.enabled,
            kind,
        }
    }
}

impl From<AudioEffect> for AudioEffectDto {
    fn from(value: AudioEffect) -> Self {
        let kind = match value.kind {
            AudioEffectKind::HighPass { cutoff_hz } => AudioEffectKindDto::HighPass { cutoff_hz },
            AudioEffectKind::Equalizer {
                low_db,
                mid_db,
                high_db,
            } => AudioEffectKindDto::Equalizer {
                low_db,
                mid_db,
                high_db,
            },
            AudioEffectKind::Compressor {
                threshold_db,
                ratio,
                makeup_db,
            } => AudioEffectKindDto::Compressor {
                threshold_db,
                ratio,
                makeup_db,
            },
            AudioEffectKind::NoiseReduction {
                reduction_db,
                sensitivity_db,
            } => AudioEffectKindDto::NoiseReduction {
                reduction_db,
                sensitivity_db,
            },
            AudioEffectKind::HumRemoval {
                frequency_hz,
                harmonics,
                reduction_db,
            } => AudioEffectKindDto::HumRemoval {
                frequency_hz,
                harmonics,
                reduction_db,
            },
            AudioEffectKind::DeEsser {
                frequency_hz,
                threshold_db,
                reduction_db,
            } => AudioEffectKindDto::DeEsser {
                frequency_hz,
                threshold_db,
                reduction_db,
            },
            AudioEffectKind::Reverb { size, damping, mix } => {
                AudioEffectKindDto::Reverb { size, damping, mix }
            }
            AudioEffectKind::EnhanceSpeech { amount } => {
                AudioEffectKindDto::EnhanceSpeech { amount }
            }
            AudioEffectKind::FillLeft => AudioEffectKindDto::FillLeft,
            AudioEffectKind::FillRight => AudioEffectKindDto::FillRight,
            AudioEffectKind::SwapChannels => AudioEffectKindDto::SwapChannels,
            AudioEffectKind::Plugin { plugin } => AudioEffectKindDto::Plugin {
                plugin: plugin.as_uuid(),
            },
        };
        Self {
            enabled: value.enabled,
            kind,
        }
    }
}

/// The `setClipAudioEffects` operation: replaces an audio clip's effect stack
/// (an empty list removes it).
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ClipAudioEffectsDto {
    /// Owning sequence.
    pub sequence_id: Uuid,
    /// Owning audio track.
    pub track_id: Uuid,
    /// Clip to update.
    pub clip_id: Uuid,
    /// Effects in the order they apply.
    pub effects: Vec<AudioEffectDto>,
}

impl ClipAudioEffectsDto {
    pub(super) fn into_command(self) -> Command {
        Command::SetClipAudioEffects {
            sequence_id: SequenceId::from_uuid(self.sequence_id),
            track_id: TrackId::from_uuid(self.track_id),
            clip_id: ClipId::from_uuid(self.clip_id),
            effects: self.effects.into_iter().map(Into::into).collect(),
        }
    }
}

/// The `setTrackAudioEffects` operation: replaces an audio track's inserts
/// (an empty list removes them).
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TrackAudioEffectsDto {
    /// Owning sequence.
    pub sequence_id: Uuid,
    /// Audio track to update.
    pub track_id: Uuid,
    /// Effects in the order they apply, at most five.
    pub effects: Vec<AudioEffectDto>,
}

impl TrackAudioEffectsDto {
    pub(super) fn into_command(self) -> Command {
        Command::SetTrackAudioEffects {
            sequence_id: SequenceId::from_uuid(self.sequence_id),
            track_id: TrackId::from_uuid(self.track_id),
            effects: self.effects.into_iter().map(Into::into).collect(),
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::{API_VERSION, Request};
    use prism_commands::Command;
    use prism_project::{AudioEffect, AudioEffectKind};

    #[test]
    fn set_clip_audio_effects_reads_defaults_and_round_trips()
    -> Result<(), Box<dyn std::error::Error>> {
        let id = "00000000-0000-0000-0000-000000000001";
        let request: Request = serde_json::from_value(serde_json::json!({
            "requestId": "fx", "apiVersion": API_VERSION,
            "operation": {"type": "setClipAudioEffects", "sequenceId": id, "trackId": id, "clipId": id,
                "effects": [
                    {"type": "highPass", "cutoffHz": 90},
                    {"type": "equalizer", "lowDb": 3, "enabled": false},
                    {"type": "compressor", "thresholdDb": -20, "ratio": 4},
                    {"type": "noiseReduction", "sensitivityDb": 3},
                    {"type": "humRemoval", "frequencyHz": 60},
                    {"type": "deEsser", "thresholdDb": -24},
                    {"type": "reverb", "size": 0.8},
                    {"type": "enhanceSpeech"}
                ]}
        }))?;
        let Command::SetClipAudioEffects { effects, .. } = request.into_command()? else {
            return Err("not setClipAudioEffects".into());
        };
        assert_eq!(
            effects,
            [
                AudioEffect::new(AudioEffectKind::HighPass { cutoff_hz: 90.0 }),
                AudioEffect {
                    enabled: false,
                    kind: AudioEffectKind::Equalizer {
                        low_db: 3.0,
                        mid_db: 0.0,
                        high_db: 0.0
                    }
                },
                AudioEffect::new(AudioEffectKind::Compressor {
                    threshold_db: -20.0,
                    ratio: 4.0,
                    makeup_db: 0.0
                }),
                AudioEffect::new(AudioEffectKind::NoiseReduction {
                    reduction_db: 12.0,
                    sensitivity_db: 3.0
                }),
                AudioEffect::new(AudioEffectKind::HumRemoval {
                    frequency_hz: 60.0,
                    harmonics: 4.0,
                    reduction_db: 30.0
                }),
                AudioEffect::new(AudioEffectKind::DeEsser {
                    frequency_hz: 6000.0,
                    threshold_db: -24.0,
                    reduction_db: 8.0
                }),
                AudioEffect::new(AudioEffectKind::Reverb {
                    size: 0.8,
                    damping: 0.5,
                    mix: 20.0
                }),
                AudioEffect::new(AudioEffectKind::EnhanceSpeech { amount: 70.0 }),
            ]
        );
        let wire = serde_json::to_value(super::AudioEffectDto::from(effects[2]))?;
        assert_eq!(
            wire,
            serde_json::json!({"enabled": true, "type": "compressor", "thresholdDb": -20.0, "ratio": 4.0, "makeupDb": 0.0})
        );
        let wire = serde_json::to_value(super::AudioEffectDto::from(effects[3]))?;
        assert_eq!(
            wire,
            serde_json::json!({"enabled": true, "type": "noiseReduction", "reductionDb": 12.0, "sensitivityDb": 3.0})
        );
        let wire = serde_json::to_value(super::AudioEffectDto::from(effects[4]))?;
        assert_eq!(
            wire,
            serde_json::json!({"enabled": true, "type": "humRemoval", "frequencyHz": 60.0, "harmonics": 4.0, "reductionDb": 30.0})
        );
        let wire = serde_json::to_value(super::AudioEffectDto::from(effects[5]))?;
        assert_eq!(
            wire,
            serde_json::json!({"enabled": true, "type": "deEsser", "frequencyHz": 6000.0, "thresholdDb": -24.0, "reductionDb": 8.0})
        );
        let wire = serde_json::to_value(super::AudioEffectDto::from(effects[6]))?;
        assert_eq!(
            wire,
            serde_json::json!({"enabled": true, "type": "reverb", "size": 0.8_f32, "damping": 0.5, "mix": 20.0})
        );
        let wire = serde_json::to_value(super::AudioEffectDto::from(effects[7]))?;
        assert_eq!(
            wire,
            serde_json::json!({"enabled": true, "type": "enhanceSpeech", "amount": 70.0})
        );
        Ok(())
    }

    #[test]
    fn set_track_audio_effects_reads_defaults_and_snapshots_report_them()
    -> Result<(), Box<dyn std::error::Error>> {
        use prism_commands::CommandEngine;
        use prism_core::{SequenceId, TrackId};
        let (sequence_id, track_id) = (SequenceId::new(), TrackId::new());
        let mut project = prism_project::Project::new("Inserts");
        CommandEngine::execute_transaction(
            &mut project,
            "Setup",
            vec![
                Command::CreateSequence {
                    id: sequence_id,
                    name: "Main".to_owned(),
                },
                Command::CreateTrack {
                    sequence_id,
                    id: track_id,
                    kind: prism_project::TrackKind::Audio,
                },
            ],
        )?;
        let request: Request = serde_json::from_value(serde_json::json!({
            "requestId": "inserts", "apiVersion": API_VERSION,
            "operation": {"type": "setTrackAudioEffects",
                "sequenceId": sequence_id.as_uuid(), "trackId": track_id.as_uuid(),
                "effects": [{"type": "reverb", "mix": 30}, {"type": "enhanceSpeech", "enabled": false}]}
        }))?;
        let command = request.into_command()?;
        let Command::SetTrackAudioEffects { effects, .. } = &command else {
            return Err("not setTrackAudioEffects".into());
        };
        assert_eq!(
            effects,
            &[
                AudioEffect::new(AudioEffectKind::Reverb {
                    size: 0.5,
                    damping: 0.5,
                    mix: 30.0
                }),
                AudioEffect {
                    enabled: false,
                    kind: AudioEffectKind::EnhanceSpeech { amount: 70.0 }
                },
            ]
        );
        CommandEngine::execute(&mut project, command)?;
        let snapshot = serde_json::to_value(crate::ProjectSnapshotDto::from(&project))?;
        assert_eq!(
            snapshot["sequences"][0]["tracks"][0]["audioEffects"][1],
            serde_json::json!({"enabled": false, "type": "enhanceSpeech", "amount": 70.0})
        );
        Ok(())
    }
}
