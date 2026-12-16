//! The Sound panel's runtime side (`docs/QUESTIONS.md`, "Sound panel"): the
//! selected audio clip's type, and plain-language controls for that type.
//! Each control edits the clip's first audio effect of one kind (Enhance
//! Speech, high-pass, equalizer, compressor, noise reduction or de-esser),
//! adding it at the end of the stack when the clip has none, through one
//! Amount from 0 to 10. Every change is one undoable
//! step and shows in Effect Controls.

pub(super) mod auto_tag;
pub(super) mod find_hum;
pub(super) mod match_loudness;

use super::effects_ui::first_sequence;
use super::{NativeExportRuntime, PrismStudio, selection};
use prism_commands::{ClipRef, Command};
use prism_core::ClipId;
use prism_project::{AudioClipType, AudioEffect, AudioEffectKind, MAX_CLIP_AUDIO_EFFECTS, Project};

/// A Sound panel control.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Control {
    /// High-pass filter: removes rumble and hum.
    Rumble,
    /// Equalizer: less mud, more presence and air.
    Clarity,
    /// Compressor: evens out loud and quiet passages.
    Dynamics,
    /// Noise reduction: turns down hiss and room noise.
    Noise,
    /// De-esser: softens harsh s and sh sounds.
    Sibilance,
    /// Enhance Speech: less noise, room and rumble, and a speech tone.
    Enhance,
}

/// Every control, in the order of the panel's values.
pub(super) const CONTROLS: [Control; 6] = [
    Control::Rumble,
    Control::Clarity,
    Control::Dynamics,
    Control::Noise,
    Control::Sibilance,
    Control::Enhance,
];

/// Dialogue's controls, in panel order: Enhance Speech first, as the one
/// to try before the others.
const DIALOGUE: [Control; 6] = [
    Control::Enhance,
    Control::Rumble,
    Control::Clarity,
    Control::Dynamics,
    Control::Noise,
    Control::Sibilance,
];

/// The Amount a control starts at when turned on.
pub(super) const DEFAULT_AMOUNT: f32 = 5.0;

impl Control {
    /// The command name.
    pub(super) const fn name(self) -> &'static str {
        match self {
            Self::Rumble => "rumble",
            Self::Clarity => "clarity",
            Self::Dynamics => "dynamics",
            Self::Noise => "noise",
            Self::Sibilance => "sibilance",
            Self::Enhance => "enhance",
        }
    }

    /// The panel label.
    pub(super) const fn label(self) -> &'static str {
        match self {
            Self::Rumble => "Reduce Rumble",
            Self::Clarity => "Clarity",
            Self::Dynamics => "Even Out Levels",
            Self::Noise => "Reduce Noise",
            Self::Sibilance => "Reduce Sibilance",
            Self::Enhance => "Enhance Speech",
        }
    }

    fn from_name(name: &str) -> Option<Self> {
        CONTROLS.into_iter().find(|control| control.name() == name)
    }

    /// The effect at `amount` (0 to 10).
    pub(super) fn effect(self, amount: f32) -> AudioEffectKind {
        let amount = amount.clamp(0.0, 10.0);
        match self {
            // 60 Hz to 200 Hz.
            Self::Rumble => AudioEffectKind::HighPass {
                cutoff_hz: 60.0 + amount * 14.0,
            },
            // Up to 5 dB less low end, 3 dB more presence and 5 dB more air.
            Self::Clarity => AudioEffectKind::Equalizer {
                low_db: -0.5 * amount,
                mid_db: 0.3 * amount,
                high_db: 0.5 * amount,
            },
            // From a light touch to firm levelling, with matching makeup gain.
            Self::Dynamics => AudioEffectKind::Compressor {
                threshold_db: -10.0 - 2.0 * amount,
                ratio: 1.5 + 0.35 * amount,
                makeup_db: 0.6 * amount,
            },
            // Up to 30 dB less noise, at the usual sensitivity.
            Self::Noise => AudioEffectKind::NoiseReduction {
                reduction_db: 3.0 * amount,
                sensitivity_db: 6.0,
            },
            // Acts on quieter sibilance and cuts deeper as it rises: from a
            // -20 dBFS threshold and no cut to -50 dBFS and 12 dB.
            Self::Sibilance => AudioEffectKind::DeEsser {
                frequency_hz: 6000.0,
                threshold_db: -20.0 - 3.0 * amount,
                reduction_db: 1.2 * amount,
            },
            // 0 to 100 %.
            Self::Enhance => AudioEffectKind::EnhanceSpeech {
                amount: 10.0 * amount,
            },
        }
    }

    /// The Amount `kind` corresponds to, when it is this control's kind,
    /// read from its main setting (settings changed in Effect Controls are
    /// kept until the Amount is moved).
    pub(super) fn amount(self, kind: &AudioEffectKind) -> Option<f32> {
        let amount = match (self, kind) {
            (Self::Rumble, AudioEffectKind::HighPass { cutoff_hz }) => (cutoff_hz - 60.0) / 14.0,
            (Self::Clarity, AudioEffectKind::Equalizer { high_db, .. }) => high_db / 0.5,
            (Self::Dynamics, AudioEffectKind::Compressor { threshold_db, .. }) => {
                (-10.0 - threshold_db) / 2.0
            }
            (Self::Noise, AudioEffectKind::NoiseReduction { reduction_db, .. }) => {
                reduction_db / 3.0
            }
            (Self::Sibilance, AudioEffectKind::DeEsser { reduction_db, .. }) => reduction_db / 1.2,
            (Self::Enhance, AudioEffectKind::EnhanceSpeech { amount }) => amount / 10.0,
            _ => return None,
        };
        Some(amount.clamp(0.0, 10.0))
    }

    fn matches(self, kind: &AudioEffectKind) -> bool {
        self.amount(kind).is_some()
    }
}

/// The controls the panel offers for `kind`.
pub(super) const fn controls_for(kind: AudioClipType) -> &'static [Control] {
    match kind {
        AudioClipType::Dialogue => &DIALOGUE,
        AudioClipType::Music => &[Control::Dynamics],
        AudioClipType::Sfx | AudioClipType::Ambience => &[Control::Rumble],
    }
}

/// Each control's Amount on `effects`, or -1 when it is off (no such effect,
/// or bypassed).
pub(super) fn shown(effects: &[AudioEffect]) -> Vec<f32> {
    CONTROLS
        .iter()
        .map(|control| {
            effects
                .iter()
                .find(|effect| control.matches(&effect.kind))
                .filter(|effect| effect.enabled)
                .and_then(|effect| control.amount(&effect.kind))
                .unwrap_or(-1.0)
        })
        .collect()
}

/// `effects` with `control` at `amount`, or bypassed when `amount` is
/// `None`. Turning a control on adds its effect at the end of the stack when
/// the clip has none.
pub(super) fn with_control(
    mut effects: Vec<AudioEffect>,
    control: Control,
    amount: Option<f32>,
) -> Result<Vec<AudioEffect>, String> {
    let position = effects
        .iter()
        .position(|effect| control.matches(&effect.kind));
    match (position, amount) {
        (Some(index), Some(amount)) => {
            effects[index].enabled = true;
            effects[index].kind = control.effect(amount);
        }
        (Some(index), None) => effects[index].enabled = false,
        (None, Some(amount)) => {
            if effects.len() >= MAX_CLIP_AUDIO_EFFECTS {
                return Err(format!(
                    "A clip holds at most {MAX_CLIP_AUDIO_EFFECTS} audio effects; remove one in \
                     Effect Controls first"
                ));
            }
            effects.push(AudioEffect::new(control.effect(amount)));
        }
        (None, None) => {}
    }
    Ok(effects)
}

/// Updates the Sound panel for the selected audio clip, if any.
pub(super) fn show_sound(ui: &PrismStudio, clip: Option<(&Project, ClipId)>) {
    ui.set_sound_clip(clip.is_some());
    ui.set_sound_type(
        clip.and_then(|(project, id)| project.clip_audio_type(id))
            .map_or("", AudioClipType::name)
            .into(),
    );
    ui.set_sound_controls(super::toolkit::list(
        clip.map_or_else(Vec::new, |(project, id)| {
            shown(project.clip_audio_effects(id))
        }),
    ));
}

impl NativeExportRuntime {
    /// `sound.type.<type|none>` types the selected audio clips;
    /// `sound.on.<control>`, `sound.off.<control>` and
    /// `sound.set.<control>.<amount>` change a control on the selected one.
    pub(super) fn sound_command(&self, command: &str, ui: &PrismStudio) -> Result<(), String> {
        let rest = command
            .strip_prefix("sound.")
            .ok_or("Unknown sound action")?;
        if rest == "auto_tag" {
            return self.auto_tag_command(ui);
        }
        if rest == "find_hum" {
            return self.find_hum_command(ui);
        }
        if rest == "match" || rest.starts_with("match_lufs.") || rest.starts_with("match_preset.") {
            return self.match_command(command, ui);
        }
        let (action, rest) = rest.split_once('.').ok_or("Unknown sound action")?;
        if action == "type" {
            return self.set_sound_type(ui, rest);
        }
        let (name, value) = match action {
            "set" => rest.split_once('.').ok_or("Unknown sound action")?,
            _ => (rest, ""),
        };
        let control = Control::from_name(name).ok_or("Unknown sound control")?;
        let (command, label) = {
            let project = self.project.borrow();
            let project = project.as_ref().ok_or("Open a project first")?;
            let (sequence_id, clip) = self
                .selected_audio_clip(ui)
                .ok_or("Select an audio clip first")?;
            let effects = project.clip_audio_effects(clip.clip_id).to_vec();
            let current = shown(&effects)
                .get(
                    CONTROLS
                        .iter()
                        .position(|item| *item == control)
                        .unwrap_or(0),
                )
                .copied()
                .unwrap_or(-1.0);
            let amount = match action {
                "on" if current >= 0.0 => return Ok(()),
                "on" => Some(DEFAULT_AMOUNT),
                "off" if current < 0.0 => return Ok(()),
                "off" => None,
                "set" => {
                    let amount = value
                        .parse::<f32>()
                        .ok()
                        .filter(|amount| (0.0..=10.0).contains(amount))
                        .ok_or("Amount must be from 0 to 10")?;
                    Some(amount)
                }
                _ => return Err("Unknown sound action".to_owned()),
            };
            let label = match amount {
                Some(_) => control.label().to_owned(),
                None => format!("Turn off {}", control.label()),
            };
            let effects = with_control(effects, control, amount)?;
            (
                Command::SetClipAudioEffects {
                    sequence_id,
                    track_id: clip.track_id,
                    clip_id: clip.clip_id,
                    effects,
                },
                label,
            )
        };
        let result = self.commit(ui, command, &label);
        self.update_inspector(ui);
        result
    }

    /// Types every selected audio clip (`none` clears) in one step.
    fn set_sound_type(&self, ui: &PrismStudio, name: &str) -> Result<(), String> {
        let kind = match name {
            "none" => None,
            name => Some(AudioClipType::from_name(name).ok_or("Unknown audio type")?),
        };
        let commands = {
            let project = self.project.borrow();
            let project = project.as_ref().ok_or("Open a project first")?;
            let sequence_id = first_sequence(project)?;
            let targets: Vec<ClipRef> = selection::group_or_clip(
                project,
                &ui.get_selected_clips(),
                ui.get_selected_clip_index(),
            )?
            .into_iter()
            .filter(|clip| super::audio_effects_ui::is_audio(project, sequence_id, *clip))
            .filter(|clip| project.clip_audio_type(clip.clip_id) != kind)
            .collect();
            if targets.is_empty() {
                return if self.selected_audio_clip(ui).is_some() {
                    Ok(())
                } else {
                    Err("Audio types apply to audio clips; select one first".to_owned())
                };
            }
            targets
                .into_iter()
                .map(|clip| Command::SetClipAudioType {
                    sequence_id,
                    track_id: clip.track_id,
                    clip_id: clip.clip_id,
                    kind,
                })
                .collect::<Vec<_>>()
        };
        let label = kind.map_or("Clear audio type", |kind| match kind {
            AudioClipType::Dialogue => "Audio type Dialogue",
            AudioClipType::Music => "Audio type Music",
            AudioClipType::Sfx => "Audio type SFX",
            AudioClipType::Ambience => "Audio type Ambience",
        });
        let result = self.commit_commands(ui, commands, label);
        self.update_inspector(ui);
        result
    }
}

#[cfg(test)]
mod tests {
    use super::{CONTROLS, Control, shown, with_control};
    use prism_project::{AudioEffect, AudioEffectKind};

    #[test]
    fn amounts_round_trip_and_stay_in_effect_ranges() {
        for control in CONTROLS {
            for amount in [0.0, 2.5, 5.0, 10.0] {
                let kind = control.effect(amount);
                let back = control.amount(&kind).unwrap_or(-1.0);
                assert!(
                    (back - amount).abs() < 1e-4,
                    "{control:?} {amount} -> {back}"
                );
                for ((label, low, high), value) in kind.ranges().iter().zip(kind.values()) {
                    assert!((*low..=*high).contains(&value), "{label} {value}");
                }
            }
        }
        assert_eq!(
            Control::Rumble.effect(5.0),
            AudioEffectKind::HighPass { cutoff_hz: 130.0 }
        );
    }

    #[test]
    fn controls_add_edit_and_bypass_their_own_effect() -> Result<(), String> {
        let effects = vec![AudioEffect::new(AudioEffectKind::Compressor {
            threshold_db: -20.0,
            ratio: 4.0,
            makeup_db: 2.0,
        })];
        assert_eq!(shown(&effects), [-1.0, -1.0, 5.0, -1.0, -1.0, -1.0]);
        // Rumble is added at the end; the compressor is edited in place.
        let effects = with_control(effects, Control::Rumble, Some(10.0))?;
        let effects = with_control(effects, Control::Dynamics, Some(0.0))?;
        assert_eq!(effects.len(), 2);
        assert_eq!(effects[0].kind, Control::Dynamics.effect(0.0));
        assert_eq!(shown(&effects), [10.0, -1.0, 0.0, -1.0, -1.0, -1.0]);
        // Off bypasses, and on again keeps its place.
        let effects = with_control(effects, Control::Rumble, None)?;
        assert!(!effects[1].enabled);
        assert_eq!(shown(&effects), [-1.0, -1.0, 0.0, -1.0, -1.0, -1.0]);
        let effects = with_control(effects, Control::Rumble, Some(1.0))?;
        assert!(effects[1].enabled);
        assert_eq!(effects.len(), 2);
        Ok(())
    }
}

#[cfg(test)]
#[path = "sound_ui_tests.rs"]
pub(super) mod runtime_tests;
