//! Audio plugin effects' plugins and settings (`docs/QUESTIONS.md`, "CLAP
//! audio plugins"; #585).
//!
//! An [`AudioEffectKind::Plugin`] effect names an entry here: the plugin's
//! file and id as the scan found them, its name for display, and the value
//! of each parameter the user set, by the plugin's own parameter ids.
//! Parameters not listed are at the plugin's defaults. Each effect has an
//! entry of its own, so changing one clip's plugin never changes another's;
//! copying a clip copies its entries. An entry no effect uses is dropped
//! when edits are committed. A plugin whose file is missing stays in the
//! project and is bypassed when the sound is mixed.

use super::{AudioEffect, AudioEffectKind, Project, ProjectError, ProjectValidationError};
use prism_core::AudioPluginId;
use std::collections::{BTreeMap, BTreeSet};

/// One parameter value, by the plugin's id for the parameter.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PluginParam {
    /// The plugin's parameter id.
    pub id: u32,
    /// Its value, in the plugin's own units.
    pub value: f64,
}

/// A plugin effect's plugin and settings.
#[derive(Clone, Debug, PartialEq)]
pub struct AudioPlugin {
    /// The `.clap` file or bundle.
    pub path: String,
    /// The plugin's id within it, such as `com.vendor.reverb`.
    pub plugin_id: String,
    /// The plugin's name, for display while the file is missing.
    pub name: String,
    /// Parameters set away from their defaults, each once.
    pub params: Vec<PluginParam>,
}

impl AudioPlugin {
    /// The plugin's parameters as the mix wants them: `(id, value)`.
    #[must_use]
    pub fn param_values(&self) -> Vec<(u32, f64)> {
        self.params
            .iter()
            .map(|param| (param.id, param.value))
            .collect()
    }

    fn problem(&self) -> Option<&'static str> {
        let mut ids = BTreeSet::new();
        if self.path.trim().is_empty() || self.path.contains('\0') {
            Some("an audio plugin has no file")
        } else if self.plugin_id.trim().is_empty() || self.plugin_id.contains('\0') {
            Some("an audio plugin has no id")
        } else if self.params.iter().any(|param| !param.value.is_finite()) {
            Some("an audio plugin parameter is not a number")
        } else if !self.params.iter().all(|param| ids.insert(param.id)) {
            Some("an audio plugin parameter is set twice")
        } else {
            None
        }
    }
}

/// The plugin entry a copy of `original` on `owner` (the clip or track the
/// copy is on) gets: derived from both, so copying is repeatable and two
/// copies never share one.
#[must_use]
pub fn copied_plugin_id(owner: uuid::Uuid, original: AudioPluginId) -> AudioPluginId {
    let (owner, original) = (owner.into_bytes(), original.as_uuid().into_bytes());
    let mut bytes = [0_u8; 16];
    for (index, byte) in bytes.iter_mut().enumerate() {
        *byte = owner[index] ^ original[index].rotate_left(3);
    }
    // A version 4, variant 1 UUID, like the rest.
    bytes[6] = (bytes[6] & 0x0f) | 0x40;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;
    AudioPluginId::from_uuid(uuid::Uuid::from_bytes(bytes))
}

impl Project {
    /// Every plugin effect's plugin, by entry.
    #[must_use]
    pub const fn audio_plugins(&self) -> &BTreeMap<AudioPluginId, AudioPlugin> {
        &self.audio_plugins
    }

    /// The plugin of entry `id`, if the project has it.
    #[must_use]
    pub fn audio_plugin(&self, id: AudioPluginId) -> Option<&AudioPlugin> {
        self.audio_plugins.get(&id)
    }

    /// Sets (or with `None` removes) entry `id`. Commands validate first.
    pub fn set_audio_plugin(&mut self, id: AudioPluginId, plugin: Option<AudioPlugin>) {
        match plugin {
            Some(plugin) => {
                self.audio_plugins.insert(id, plugin);
            }
            None => {
                self.audio_plugins.remove(&id);
            }
        }
    }

    /// Gives `effects`, copied onto `owner` (a clip or track), plugin
    /// entries of their own: copies of the originals' under
    /// [`copied_plugin_id`].
    pub fn copy_audio_plugins(&mut self, owner: uuid::Uuid, effects: &mut [AudioEffect]) {
        for effect in effects {
            if let AudioEffectKind::Plugin { plugin } = effect.kind {
                let copy = copied_plugin_id(owner, plugin);
                if let Some(entry) = self.audio_plugins.get(&plugin).cloned() {
                    self.audio_plugins.insert(copy, entry);
                }
                effect.kind = AudioEffectKind::Plugin { plugin: copy };
            }
        }
    }

    /// Every use of a plugin entry, clip stacks then track inserts.
    fn plugin_uses(&self) -> Vec<AudioPluginId> {
        self.all_clip_audio_effects()
            .values()
            .chain(self.audio().track_effects.values())
            .flatten()
            .filter_map(|effect| match effect.kind {
                AudioEffectKind::Plugin { plugin } => Some(plugin),
                _ => None,
            })
            .collect()
    }

    /// Drops entries no effect uses; runs with the effect clean-up before
    /// each transaction is validated.
    pub(super) fn retain_used_audio_plugins(&mut self) {
        let used: BTreeSet<AudioPluginId> = self.plugin_uses().into_iter().collect();
        self.audio_plugins.retain(|id, _| used.contains(id));
    }

    pub(super) fn validate_audio_plugins(&self) -> Result<(), ProjectError> {
        let uses = self.plugin_uses();
        let mut seen = BTreeSet::new();
        let reason = if uses.iter().any(|id| !self.audio_plugins.contains_key(id)) {
            Some("a plugin effect has no plugin")
        } else if !uses.iter().all(|id| seen.insert(*id)) {
            Some("two plugin effects share one plugin's settings")
        } else {
            self.audio_plugins.values().find_map(AudioPlugin::problem)
        };
        match reason {
            Some(reason) => Err(ProjectValidationError::InvalidClipEffects { reason }.into()),
            None => Ok(()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use prism_core::ClipId;

    fn plugin() -> AudioPlugin {
        AudioPlugin {
            path: "/Library/Audio/Plug-Ins/CLAP/Gain.clap".to_owned(),
            plugin_id: "dev.prism.test-gain".to_owned(),
            name: "Prism Test Gain".to_owned(),
            params: vec![PluginParam { id: 0, value: -6.0 }],
        }
    }

    #[test]
    fn copies_get_their_own_entry_every_time_the_same() {
        let (first, second) = (ClipId::new().as_uuid(), ClipId::new().as_uuid());
        let original = AudioPluginId::new();
        let copy = copied_plugin_id(first, original);
        assert_eq!(copy, copied_plugin_id(first, original), "repeatable");
        assert_ne!(copy, original);
        assert_ne!(copy, copied_plugin_id(second, original));
        assert_eq!(copy.as_uuid().get_version_num(), 4);
    }

    #[test]
    fn entries_are_checked() {
        assert_eq!(plugin().problem(), None);
        assert_eq!(plugin().param_values(), vec![(0, -6.0)]);
        let mut bad = plugin();
        bad.path = " ".to_owned();
        assert!(bad.problem().is_some());
        let mut bad = plugin();
        bad.params.push(PluginParam { id: 0, value: 1.0 });
        assert!(bad.problem().is_some());
        let mut bad = plugin();
        bad.params[0].value = f64::NAN;
        assert!(bad.problem().is_some());
        let mut bad = plugin();
        bad.plugin_id.clear();
        assert!(bad.problem().is_some());
    }
}
