//! Track inserts in the Mixer (`docs/QUESTIONS.md`, "Track inserts"): each
//! strip's slots add an audio effect to the track's own chain, bypass,
//! reorder or remove one, or change a setting. Every edit replaces the
//! track's stack through one `SetTrackAudioEffects`, so it is one undoable
//! step, and locked tracks accept it as they do other mix settings.

use prism_commands::Command;
use prism_core::{SequenceId, TrackId};
use prism_project::{
    AUDIO_EFFECTS, AudioEffect, AudioEffectKind, MAX_TRACK_AUDIO_EFFECTS, Project,
};

/// Whether `action` is an insert action.
pub(super) fn is_insert_action(action: &str) -> bool {
    action.starts_with("insert-")
}

fn slot(value: &str, effects: &[AudioEffect]) -> Result<usize, String> {
    value
        .parse::<usize>()
        .ok()
        .filter(|slot| *slot < effects.len())
        .ok_or_else(|| "That insert slot is empty".to_owned())
}

/// The command and undo label for an insert action on `track_id`:
/// `insert-add` (an `AUDIO_EFFECTS` index), `insert-bypass`,
/// `insert-remove`, `insert-up` and `insert-down` (a slot), and
/// `insert-set` (`slot.setting.value`).
pub(super) fn insert_command(
    project: &Project,
    sequence_id: SequenceId,
    track_id: TrackId,
    action: &str,
    value: &str,
) -> Result<(Command, &'static str), String> {
    let mut effects = project.track_audio_effects(track_id).to_vec();
    let label = match action {
        "insert-add" => {
            if effects.len() >= MAX_TRACK_AUDIO_EFFECTS {
                return Err(format!(
                    "A track holds at most {MAX_TRACK_AUDIO_EFFECTS} inserts; remove one first"
                ));
            }
            let kind = value
                .parse::<usize>()
                .ok()
                .and_then(|index| AUDIO_EFFECTS.get(index))
                .ok_or("Unknown audio effect")?;
            effects.push(AudioEffect::new(*kind));
            "Add Track Insert"
        }
        "insert-bypass" => {
            let slot = slot(value, &effects)?;
            effects[slot].enabled = !effects[slot].enabled;
            if effects[slot].enabled {
                "Turn On Track Insert"
            } else {
                "Bypass Track Insert"
            }
        }
        "insert-remove" => {
            effects.remove(slot(value, &effects)?);
            "Remove Track Insert"
        }
        "insert-up" | "insert-down" => {
            let slot = slot(value, &effects)?;
            let other = if action == "insert-up" {
                slot.checked_sub(1)
            } else {
                Some(slot + 1).filter(|other| *other < effects.len())
            };
            let Some(other) = other else {
                return Err("That insert cannot move further".to_owned());
            };
            effects.swap(slot, other);
            "Move Track Insert"
        }
        "insert-set" => {
            let mut parts = value.splitn(3, '.');
            let (Some(slot_text), Some(setting), Some(number)) =
                (parts.next(), parts.next(), parts.next())
            else {
                return Err("Unknown insert setting".to_owned());
            };
            let slot = slot(slot_text, &effects)?;
            let setting = setting
                .parse::<usize>()
                .map_err(|_| "Unknown insert setting")?;
            // A plugin keeps its settings in its entry.
            if let AudioEffectKind::Plugin { plugin } = effects[slot].kind {
                let number = number.trim().parse::<f64>().map_err(|_| "Enter a number")?;
                let entry = project
                    .audio_plugin(plugin)
                    .ok_or("That insert's plugin is missing")?;
                return Ok((
                    Command::SetAudioPlugin {
                        id: plugin,
                        plugin: Some(super::super::plugins_ui::with_param(
                            entry, setting, number,
                        )?),
                    },
                    "Track Insert Setting",
                ));
            }
            let number = number.trim().parse::<f32>().map_err(|_| "Enter a number")?;
            effects[slot].kind =
                super::super::audio_effects_ui::with_setting(effects[slot].kind, setting, number)?;
            "Track Insert Setting"
        }
        _ => return Err("Unknown insert action".to_owned()),
    };
    Ok((
        Command::SetTrackAudioEffects {
            sequence_id,
            track_id,
            effects,
        },
        label,
    ))
}

#[cfg(test)]
mod tests {
    use super::insert_command;
    use prism_commands::{Command, CommandEngine};
    use prism_core::{SequenceId, TrackId};
    use prism_project::{AudioEffectKind, Project, TrackKind};

    fn apply(
        project: &mut Project,
        ids: (SequenceId, TrackId),
        action: &str,
        value: &str,
    ) -> Result<&'static str, String> {
        let (command, label) = insert_command(project, ids.0, ids.1, action, value)?;
        CommandEngine::execute(project, command).map_err(|error| error.to_string())?;
        Ok(label)
    }

    #[test]
    fn inserts_add_bypass_move_set_and_remove() -> Result<(), Box<dyn std::error::Error>> {
        let mut project = Project::new("Inserts");
        let (sequence_id, track_id) = (SequenceId::new(), TrackId::new());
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
        let ids = (sequence_id, track_id);
        apply(&mut project, ids, "insert-add", "0")?;
        apply(&mut project, ids, "insert-add", "6")?;
        assert_eq!(
            apply(&mut project, ids, "insert-bypass", "0")?,
            "Bypass Track Insert"
        );
        apply(&mut project, ids, "insert-up", "1")?;
        apply(&mut project, ids, "insert-set", "1.0.150")?;
        let effects = project.track_audio_effects(track_id);
        assert!(matches!(effects[0].kind, AudioEffectKind::Reverb { .. }));
        assert_eq!(
            effects[1].kind,
            AudioEffectKind::HighPass { cutoff_hz: 150.0 }
        );
        assert!(!effects[1].enabled);
        assert!(
            apply(&mut project, ids, "insert-set", "1.0.5").is_err(),
            "out of range"
        );
        assert!(apply(&mut project, ids, "insert-up", "0").is_err());
        assert!(apply(&mut project, ids, "insert-remove", "4").is_err());
        for _ in 0..3 {
            apply(&mut project, ids, "insert-add", "2")?;
        }
        assert_eq!(
            apply(&mut project, ids, "insert-add", "2"),
            Err("A track holds at most 5 inserts; remove one first".to_owned())
        );
        apply(&mut project, ids, "insert-remove", "0")?;
        assert_eq!(project.track_audio_effects(track_id).len(), 4);
        Ok(())
    }

    #[test]
    fn a_plugin_insert_setting_changes_its_entry() -> Result<(), Box<dyn std::error::Error>> {
        use prism_core::AudioPluginId;
        use prism_project::{AudioEffect, AudioPlugin, PluginParam};
        let mut project = Project::new("Plugin inserts");
        let (sequence_id, track_id, plugin) =
            (SequenceId::new(), TrackId::new(), AudioPluginId::new());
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
                Command::SetAudioPlugin {
                    id: plugin,
                    plugin: Some(AudioPlugin {
                        path: "/elsewhere/Gain.clap".to_owned(),
                        plugin_id: "dev.prism.test-gain".to_owned(),
                        name: "Gain".to_owned(),
                        params: vec![PluginParam { id: 4, value: 1.0 }],
                    }),
                },
                Command::SetTrackAudioEffects {
                    sequence_id,
                    track_id,
                    effects: vec![AudioEffect::new(AudioEffectKind::Plugin { plugin })],
                },
            ],
        )?;
        let ids = (sequence_id, track_id);
        apply(&mut project, ids, "insert-set", "0.0.2.5")?;
        assert_eq!(
            project
                .audio_plugin(plugin)
                .map(|entry| entry.params.clone()),
            Some(vec![PluginParam { id: 4, value: 2.5 }])
        );
        assert!(apply(&mut project, ids, "insert-set", "0.3.1").is_err());
        Ok(())
    }
}
