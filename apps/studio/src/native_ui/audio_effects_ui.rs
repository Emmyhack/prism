//! Audio clip effects in Studio (`docs/QUESTIONS.md`, "Audio clip effects"):
//! the Effects browser lists them after the video effects (catalog indexes
//! from [`AUDIO_CATALOG_OFFSET`]), and Effect Controls shows an audio clip's
//! stack with the same bypass, order, reset, remove and value editing as a
//! video clip's. Every change is one `SetClipAudioEffects`.

use super::effects_ui::first_sequence;
use super::{
    EffectCatalogItem, EffectItem, EffectParam, NativeExportRuntime, PrismStudio, selection,
};
use prism_commands::{ClipRef, Command};
use prism_core::{AudioPluginId, SequenceId};
use prism_project::{
    AUDIO_EFFECTS, AudioEffect, AudioEffectKind, AudioPlugin, Project, TrackKind, copied_plugin_id,
};

/// Catalog indexes at and above this are audio effects.
pub(super) const AUDIO_CATALOG_OFFSET: usize = 100;

pub(super) fn detail(kind: &AudioEffectKind) -> &'static str {
    match kind {
        AudioEffectKind::HighPass { .. } => "Audio · removes rumble and hum below a cutoff",
        AudioEffectKind::Equalizer { .. } => "Audio · low, mid and high tone",
        AudioEffectKind::Compressor { .. } => "Audio · evens out loud and quiet passages",
        AudioEffectKind::NoiseReduction { .. } => {
            "Audio · turns down hiss and room noise between the sound"
        }
        AudioEffectKind::HumRemoval { .. } => {
            "Audio · notches out 50 or 60 Hz mains hum and its harmonics"
        }
        AudioEffectKind::Reverb { .. } => "Audio · puts the sound in a small to medium room",
        AudioEffectKind::DeEsser { .. } => {
            "Audio · softens sibilance, the harsh s and sh in speech"
        }
        AudioEffectKind::EnhanceSpeech { .. } => {
            "Audio · less noise, room and rumble on a voice, and a clearer speech tone"
        }
        AudioEffectKind::FillLeft => "Audio · the right channel on both sides",
        AudioEffectKind::FillRight => "Audio · the left channel on both sides",
        AudioEffectKind::SwapChannels => "Audio · left and right trade places",
        AudioEffectKind::Plugin { .. } => "Audio · a CLAP plugin",
    }
}

/// The browser's audio effects whose name or description contains `query`
/// (already lower-cased and trimmed).
pub(super) fn catalog_items(query: &str) -> Vec<EffectCatalogItem> {
    AUDIO_EFFECTS
        .iter()
        .enumerate()
        .filter(|(_, kind)| {
            super::effects_ui::effect_search_matches(
                query,
                "Audio Effects",
                kind.name(),
                detail(kind),
            )
        })
        .map(|(index, kind)| EffectCatalogItem {
            index: i32::try_from(AUDIO_CATALOG_OFFSET + index).unwrap_or(-1),
            name: kind.name().into(),
            detail: detail(kind).into(),
        })
        .collect()
}

/// Effect Controls rows for an audio clip's stack: a plugin effect shows
/// its plugin's name and parameters.
pub(super) fn effect_items(project: &Project, effects: &[AudioEffect]) -> Vec<EffectItem> {
    effects
        .iter()
        .map(|effect| match effect.kind {
            AudioEffectKind::Plugin { plugin } => EffectItem {
                name: super::plugins_ui::effect_name(project, plugin).into(),
                enabled: effect.enabled,
                params: super::toolkit::list(super::plugins_ui::effect_params(project, plugin)),
                ..Default::default()
            },
            _ => built_in_item(effect),
        })
        .collect()
}

fn built_in_item(effect: &AudioEffect) -> EffectItem {
    EffectItem {
        name: effect.kind.name().into(),
        enabled: effect.enabled,
        params: super::toolkit::list(
            effect
                .kind
                .ranges()
                .iter()
                .zip(effect.kind.values())
                .map(|((label, _, _), value)| EffectParam {
                    label: (*label).into(),
                    value: format!("{value}").into(),
                })
                .collect::<Vec<_>>(),
        ),
        ..Default::default()
    }
}

/// Whether `clip` is on an audio track of `sequence_id`.
pub(super) fn is_audio(project: &Project, sequence_id: SequenceId, clip: ClipRef) -> bool {
    project.sequences.get(&sequence_id).is_some_and(|sequence| {
        sequence
            .tracks
            .iter()
            .any(|track| track.id == clip.track_id && track.kind == TrackKind::Audio)
    })
}

fn set(sequence_id: SequenceId, clip: ClipRef, effects: Vec<AudioEffect>) -> Command {
    Command::SetClipAudioEffects {
        sequence_id,
        track_id: clip.track_id,
        clip_id: clip.clip_id,
        effects,
    }
}

/// `kind` with setting `setting` changed to `value`, if it is in range.
pub(super) fn with_setting(
    kind: AudioEffectKind,
    setting: usize,
    value: f32,
) -> Result<AudioEffectKind, String> {
    let (label, low, high) = *kind
        .ranges()
        .get(setting)
        .ok_or("That effect has no such setting")?;
    if !value.is_finite() || !(low..=high).contains(&value) {
        return Err(format!("{label} must be from {low} to {high}"));
    }
    let mut values = kind.values();
    values[setting] = value;
    kind.with_values(&values)
        .ok_or_else(|| "That effect has no such setting".to_owned())
}

impl NativeExportRuntime {
    /// The selected clip, when it is an audio clip.
    pub(super) fn selected_audio_clip(&self, ui: &PrismStudio) -> Option<(SequenceId, ClipRef)> {
        let project = self.project.borrow();
        let project = project.as_ref()?;
        let sequence_id = first_sequence(project).ok()?;
        selection::clip_at(project, ui.get_selected_clip_index())
            .filter(|clip| is_audio(project, sequence_id, *clip))
            .map(|clip| (sequence_id, clip))
    }

    /// Adds audio effect `index` (from the catalog, less the offset) to each
    /// selected audio clip, or to the clip it was dropped on, in one step.
    pub(super) fn apply_audio_effect(
        &self,
        ui: &PrismStudio,
        index: usize,
        drop_target: Option<i32>,
    ) -> Result<(), String> {
        let kind = *AUDIO_EFFECTS.get(index).ok_or("Unknown effect")?;
        self.apply_audio_stack(ui, kind.name(), &[AudioEffect::new(kind)], drop_target)
    }

    pub(super) fn apply_audio_stack(
        &self,
        ui: &PrismStudio,
        name: &str,
        stack: &[AudioEffect],
        drop_target: Option<i32>,
    ) -> Result<(), String> {
        self.apply_audio_stack_with(ui, name, stack, &[], drop_target)
    }

    /// Adds `stack` to each target audio clip in one step. A plugin effect
    /// in it names an entry in `entries` (or else the project's), and each
    /// clip gets a copy of that entry of its own.
    pub(super) fn apply_audio_stack_with(
        &self,
        ui: &PrismStudio,
        name: &str,
        stack: &[AudioEffect],
        entries: &[(AudioPluginId, AudioPlugin)],
        drop_target: Option<i32>,
    ) -> Result<(), String> {
        let (commands, count) = {
            let project = self.project.borrow();
            let project = project.as_ref().ok_or("Open a project first")?;
            let sequence_id = first_sequence(project)?;
            let targets = super::plugins_ui::audio_targets(project, sequence_id, ui, drop_target)?;
            if targets.is_empty() {
                return Err("Audio effects apply to audio clips; select one first".to_owned());
            }
            let entry = |id: AudioPluginId| {
                entries
                    .iter()
                    .find(|(listed, _)| *listed == id)
                    .map(|(_, plugin)| plugin)
                    .or_else(|| project.audio_plugin(id))
                    .cloned()
                    .ok_or_else(|| format!("{name} names a plugin this project does not have"))
            };
            let mut commands = Vec::new();
            for clip in &targets {
                let mut effects = project.clip_audio_effects(clip.clip_id).to_vec();
                for effect in stack {
                    let mut effect = *effect;
                    if let AudioEffectKind::Plugin { plugin } = effect.kind {
                        let own = copied_plugin_id(clip.clip_id.as_uuid(), plugin);
                        commands.push(Command::SetAudioPlugin {
                            id: own,
                            plugin: Some(entry(plugin)?),
                        });
                        effect.kind = AudioEffectKind::Plugin { plugin: own };
                    }
                    effects.push(effect);
                }
                commands.push(set(sequence_id, *clip, effects));
            }
            (commands, targets.len())
        };
        self.commit_commands(ui, commands, &format!("Apply {name}"))?;
        self.update_inspector(ui);
        ui.set_feedback(
            if count == 1 {
                format!("Applied {name}")
            } else {
                format!("Applied {name} to {count} clips")
            }
            .into(),
        );
        Ok(())
    }

    /// Bypass, reset, remove or move effect `index` of the selected audio clip.
    pub(super) fn audio_stack_command(
        &self,
        ui: &PrismStudio,
        (sequence_id, clip): (SequenceId, ClipRef),
        action: &str,
        index: usize,
    ) -> Result<(), String> {
        let (commands, label, feedback) = {
            let project = self.project.borrow();
            let project = project.as_ref().ok_or("Open a project first")?;
            let mut effects = project.clip_audio_effects(clip.clip_id).to_vec();
            let name = match effects.get(index).map(|effect| effect.kind) {
                Some(AudioEffectKind::Plugin { plugin }) => {
                    super::plugins_ui::effect_name(project, plugin)
                }
                Some(kind) => kind.name().to_owned(),
                None => return Err("That effect is no longer on the clip".to_owned()),
            };
            // A plugin keeps its settings in its entry: reset clears them.
            if let (Some(AudioEffectKind::Plugin { plugin }), "reset") =
                (effects.get(index).map(|effect| effect.kind), action)
            {
                let reset = NativeExportRuntime::reset_plugin(plugin, project)
                    .ok_or("That effect is no longer on the clip")?;
                (vec![reset], "Reset effect", format!("{name} reset"))
            } else {
                let (label, feedback) = match action {
                    "toggle" => {
                        effects[index].enabled = !effects[index].enabled;
                        let state = if effects[index].enabled { "on" } else { "off" };
                        ("Turn effect on or off", format!("{name} turned {state}"))
                    }
                    "reset" => {
                        effects[index].kind = effects[index].kind.reset();
                        ("Reset effect", format!("{name} reset"))
                    }
                    "remove" => {
                        effects.remove(index);
                        ("Remove effect", format!("Removed {name}"))
                    }
                    "up" if index > 0 => {
                        effects.swap(index, index - 1);
                        ("Reorder effects", format!("Moved {name} up"))
                    }
                    "down" if index + 1 < effects.len() => {
                        effects.swap(index, index + 1);
                        ("Reorder effects", format!("Moved {name} down"))
                    }
                    "up" | "down" => return Ok(()),
                    _ => return Err("Unknown effect action".to_owned()),
                };
                let commands = super::effects_ui::remap_effect_keyframes(
                    project,
                    sequence_id,
                    clip,
                    action,
                    index,
                    set(sequence_id, clip, effects),
                );
                (commands, label, feedback)
            }
        };
        self.commit_commands(ui, commands, label)?;
        self.update_inspector(ui);
        ui.set_feedback(feedback.into());
        Ok(())
    }

    /// Changes setting `setting` of effect `index` on the selected audio clip.
    pub(super) fn edit_audio_effect(
        &self,
        ui: &PrismStudio,
        (sequence_id, clip): (SequenceId, ClipRef),
        index: usize,
        setting: usize,
        value: f32,
    ) -> Result<(), String> {
        let plugin = self
            .project
            .borrow()
            .as_ref()
            .and_then(|project| super::plugins_ui::plugin_effect(project, clip, index));
        if let Some(plugin) = plugin {
            return self.edit_plugin_param(ui, plugin, setting, f64::from(value));
        }
        let command = {
            let project = self.project.borrow();
            let project = project.as_ref().ok_or("Open a project first")?;
            let mut effects = project.clip_audio_effects(clip.clip_id).to_vec();
            let effect = effects
                .get_mut(index)
                .ok_or("That effect is no longer on the clip")?;
            effect.kind = with_setting(effect.kind, setting, value)?;
            set(sequence_id, clip, effects)
        };
        let result = self.commit(ui, command, "Change effect setting");
        self.update_inspector(ui);
        result
    }
}

#[cfg(test)]
mod tests {
    use super::{catalog_items, with_setting};
    use prism_project::AUDIO_EFFECTS;

    #[test]
    fn audio_effects_are_searchable_and_range_checked() {
        let names = |query| {
            catalog_items(query)
                .into_iter()
                .map(|item| item.name.to_string())
                .collect::<Vec<_>>()
        };
        assert_eq!(
            names(""),
            [
                "High-Pass Filter",
                "Equalizer",
                "Compressor",
                "Noise Reduction",
                "Hum Removal",
                "De-esser",
                "Reverb",
                "Enhance Speech",
                "Fill Left with Right",
                "Fill Right with Left",
                "Swap Channels"
            ]
        );
        assert_eq!(
            names("channel"),
            [
                "Fill Left with Right",
                "Fill Right with Left",
                "Swap Channels"
            ]
        );
        assert_eq!(
            names("room"),
            ["Noise Reduction", "Reverb", "Enhance Speech"]
        );
        assert_eq!(names("enhance"), ["Enhance Speech"]);
        assert_eq!(names("hum"), ["High-Pass Filter", "Hum Removal"]);
        assert_eq!(names("mains"), ["Hum Removal"]);
        assert_eq!(names("sibil"), ["De-esser"]);
        assert_eq!(catalog_items("")[0].index, 100);
        assert!(with_setting(AUDIO_EFFECTS[0], 0, 5.0).is_err());
        assert_eq!(
            with_setting(AUDIO_EFFECTS[2], 1, 30.0),
            Err("Ratio must be from 1 to 20".to_owned())
        );
        assert!(with_setting(AUDIO_EFFECTS[1], 0, -6.0).is_ok());
    }
}
