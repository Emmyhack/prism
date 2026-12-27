//! Protocol shapes for CLAP plugin effects' plugins and settings
//! (`docs/QUESTIONS.md`, "CLAP audio plugins"). A `plugin` audio effect
//! names an entry the project lists; `setAudioPlugin` lists or changes one.

use super::{Command, Deserialize, Serialize, Uuid};
use prism_core::AudioPluginId;
use prism_project::{AudioPlugin, PluginParam};

/// One parameter value, by the plugin's id for the parameter.
#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct PluginParamDto {
    /// The plugin's parameter id.
    pub id: u32,
    /// Its value, in the plugin's own units.
    pub value: f64,
}

/// The `setAudioPlugin` operation, and an entry in snapshots and clipboard
/// payloads: a plugin effect's plugin and the parameters set away from
/// their defaults. An entry no effect uses is dropped when the transaction
/// commits, so set it with the effect stack that uses it.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct AudioPluginDto {
    /// The entry's ID, which a `plugin` effect names.
    pub id: Uuid,
    /// The `.clap` file or bundle.
    pub path: String,
    /// The plugin's id within it, such as `com.vendor.reverb`.
    pub plugin_id: String,
    /// The plugin's name, for display.
    #[serde(default)]
    pub name: String,
    /// Parameters set away from their defaults.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub params: Vec<PluginParamDto>,
}

impl AudioPluginDto {
    /// The entry under `id`.
    #[must_use]
    pub fn new(id: AudioPluginId, plugin: &AudioPlugin) -> Self {
        Self {
            id: id.as_uuid(),
            path: plugin.path.clone(),
            plugin_id: plugin.plugin_id.clone(),
            name: plugin.name.clone(),
            params: plugin
                .params
                .iter()
                .map(|param| PluginParamDto {
                    id: param.id,
                    value: param.value,
                })
                .collect(),
        }
    }

    /// The entry's ID and plugin.
    #[must_use]
    pub fn into_entry(self) -> (AudioPluginId, AudioPlugin) {
        (
            AudioPluginId::from_uuid(self.id),
            AudioPlugin {
                path: self.path,
                plugin_id: self.plugin_id,
                name: self.name,
                params: self
                    .params
                    .into_iter()
                    .map(|param| PluginParam {
                        id: param.id,
                        value: param.value,
                    })
                    .collect(),
            },
        )
    }

    pub(super) fn into_command(self) -> Command {
        let (id, plugin) = self.into_entry();
        Command::SetAudioPlugin {
            id,
            plugin: Some(plugin),
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::{API_VERSION, Request};
    use prism_commands::{Command, CommandEngine};
    use prism_core::{SequenceId, TrackId};
    use prism_project::{AudioEffectKind, Project, TrackKind};

    fn request(operation: &serde_json::Value) -> Result<Command, Box<dyn std::error::Error>> {
        let request: Request = serde_json::from_value(serde_json::json!({
            "requestId": "plugin", "apiVersion": API_VERSION, "operation": operation
        }))?;
        Ok(request.into_command()?)
    }

    #[test]
    fn scripts_list_plugins_and_snapshots_report_them() -> Result<(), Box<dyn std::error::Error>> {
        let (sequence_id, track_id) = (SequenceId::new(), TrackId::new());
        let plugin = "00000000-0000-4000-8000-00000000000a";
        let mut project = Project::new("Plugins");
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
                    kind: TrackKind::Audio,
                },
            ],
        )?;
        let set = request(&serde_json::json!({
            "type": "setAudioPlugin", "id": plugin, "path": "/plugins/Gain.clap",
            "pluginId": "dev.prism.test-gain", "params": [{"id": 0, "value": -6.0}]
        }))?;
        let inserts = request(&serde_json::json!({
            "type": "setTrackAudioEffects", "sequenceId": sequence_id.as_uuid(),
            "trackId": track_id.as_uuid(), "effects": [{"type": "plugin", "plugin": plugin}]
        }))?;
        let Command::SetTrackAudioEffects { effects, .. } = &inserts else {
            return Err("not setTrackAudioEffects".into());
        };
        assert!(matches!(effects[0].kind, AudioEffectKind::Plugin { .. }));
        CommandEngine::execute_transaction(&mut project, "Plugin", vec![set, inserts])?;
        let snapshot = serde_json::to_value(crate::ProjectSnapshotDto::from(&project))?;
        assert_eq!(
            snapshot["audioPlugins"],
            serde_json::json!([{"id": plugin, "path": "/plugins/Gain.clap",
                "pluginId": "dev.prism.test-gain", "name": "", "params": [{"id": 0, "value": -6.0}]}])
        );
        assert_eq!(
            snapshot["sequences"][0]["tracks"][0]["audioEffects"][0],
            serde_json::json!({"enabled": true, "type": "plugin", "plugin": plugin})
        );
        Ok(())
    }
}
