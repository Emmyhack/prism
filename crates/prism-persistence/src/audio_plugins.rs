//! Storage for plugin effects' plugins and settings (schema v65; #585):
//! one row per entry, and one per parameter set away from its default, in
//! order. An effect row of kind `plugin` names its entry in its `plugin`
//! column.

use super::{PersistenceError, Project, Transaction, parse_uuid};
use prism_core::AudioPluginId;
use prism_project::{AudioPlugin, PluginParam};
use rusqlite::{Connection, params};
use std::collections::BTreeMap;

/// Table definitions shared by fresh databases and the migration.
pub(super) const TABLES: &str = "CREATE TABLE IF NOT EXISTS audio_plugin (
     id TEXT PRIMARY KEY NOT NULL,
     path TEXT NOT NULL,
     plugin_id TEXT NOT NULL,
     name TEXT NOT NULL
 );
 CREATE TABLE IF NOT EXISTS audio_plugin_param (
     plugin TEXT NOT NULL REFERENCES audio_plugin(id) ON DELETE CASCADE,
     position INTEGER NOT NULL CHECK(position >= 0),
     param_id INTEGER NOT NULL CHECK(param_id >= 0),
     value REAL NOT NULL,
     PRIMARY KEY(plugin, position)
 );";

/// Gives both audio effect tables the `plugin` column, where they lack it.
pub(super) fn add_plugin_columns(connection: &Connection) -> Result<(), PersistenceError> {
    for table in ["clip_audio_effect", "track_audio_effect"] {
        let (exists, has_column): (bool, bool) = connection.query_row(
            &format!(
                "SELECT
                   (SELECT COUNT(*) > 0 FROM sqlite_master WHERE type = 'table' AND name = '{table}'),
                   (SELECT COUNT(*) > 0 FROM pragma_table_info('{table}') WHERE name = 'plugin')"
            ),
            [],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )?;
        if exists && !has_column {
            connection.execute_batch(&format!("ALTER TABLE {table} ADD COLUMN plugin TEXT;"))?;
        }
    }
    Ok(())
}

pub(super) fn write(
    transaction: &Transaction<'_>,
    project: &Project,
) -> Result<(), PersistenceError> {
    for (id, plugin) in project.audio_plugins() {
        transaction.execute(
            "INSERT INTO audio_plugin(id, path, plugin_id, name) VALUES(?1, ?2, ?3, ?4)",
            params![
                id.as_uuid().to_string(),
                plugin.path,
                plugin.plugin_id,
                plugin.name
            ],
        )?;
        for (position, param) in plugin.params.iter().enumerate() {
            transaction.execute(
                "INSERT INTO audio_plugin_param(plugin, position, param_id, value)
                 VALUES(?1, ?2, ?3, ?4)",
                params![
                    id.as_uuid().to_string(),
                    i64::try_from(position).unwrap_or(i64::MAX),
                    i64::from(param.id),
                    param.value
                ],
            )?;
        }
    }
    Ok(())
}

/// Reads every entry; `Project::restore` validates them.
pub(super) fn read(
    connection: &Connection,
) -> Result<BTreeMap<AudioPluginId, AudioPlugin>, PersistenceError> {
    let mut plugins = BTreeMap::new();
    let mut statement =
        connection.prepare("SELECT id, path, plugin_id, name FROM audio_plugin ORDER BY id")?;
    let rows = statement.query_map([], |row| {
        Ok((
            row.get::<_, String>(0)?,
            AudioPlugin {
                path: row.get(1)?,
                plugin_id: row.get(2)?,
                name: row.get(3)?,
                params: Vec::new(),
            },
        ))
    })?;
    for row in rows {
        let (id, plugin) = row?;
        plugins.insert(
            AudioPluginId::from_uuid(parse_uuid("audio_plugin.id", &id)?),
            plugin,
        );
    }
    let mut statement = connection.prepare(
        "SELECT plugin, param_id, value FROM audio_plugin_param ORDER BY plugin, position",
    )?;
    let rows = statement.query_map([], |row| {
        Ok((
            row.get::<_, String>(0)?,
            row.get::<_, i64>(1)?,
            row.get::<_, f64>(2)?,
        ))
    })?;
    for row in rows {
        let (plugin, id, value) = row?;
        let plugin = AudioPluginId::from_uuid(parse_uuid("audio_plugin_param.plugin", &plugin)?);
        let id = u32::try_from(id).map_err(|_| PersistenceError::InvalidEnum {
            field: "audio_plugin_param.param_id",
            value: id.to_string(),
        })?;
        if let Some(entry) = plugins.get_mut(&plugin) {
            entry.params.push(PluginParam { id, value });
        }
    }
    Ok(plugins)
}

#[cfg(test)]
mod tests {
    use crate::{load_from_connection, save_to_connection};
    use prism_commands::{Command, CommandEngine};
    use prism_core::{AudioPluginId, ClipId, MediaAssetId, SequenceId, TrackId};
    use prism_project::{
        AudioEffect, AudioEffectKind, AudioPlugin, PluginParam, Project, TrackKind,
    };
    use prism_timeline::RationalTime;
    use rusqlite::Connection;

    type TestResult = Result<(), Box<dyn std::error::Error>>;

    fn plugin(path: &str, params: Vec<PluginParam>) -> AudioPlugin {
        AudioPlugin {
            path: path.to_owned(),
            plugin_id: "dev.prism.test-gain".to_owned(),
            name: "Prism Test Gain".to_owned(),
            params,
        }
    }

    /// A clip and its track each with a plugin effect; the track's plugin
    /// file does not exist.
    fn project() -> Result<(Project, ClipId, TrackId), Box<dyn std::error::Error>> {
        let mut project = Project::new("Plugins");
        let (media_id, sequence_id, track_id, clip_id) = (
            MediaAssetId::new(),
            SequenceId::new(),
            TrackId::new(),
            ClipId::new(),
        );
        let (on_clip, on_track) = (AudioPluginId::new(), AudioPluginId::new());
        CommandEngine::execute_transaction(
            &mut project,
            "Setup",
            vec![
                Command::ImportMedia {
                    id: media_id,
                    source_path: "/media/voice.wav".to_owned(),
                },
                Command::CreateSequence {
                    id: sequence_id,
                    name: "Main".to_owned(),
                },
                Command::CreateTrack {
                    sequence_id,
                    id: track_id,
                    kind: TrackKind::Audio,
                },
                Command::InsertClip {
                    sequence_id,
                    track_id,
                    id: clip_id,
                    media_id,
                    timeline_start: RationalTime::ZERO,
                    source_start: RationalTime::ZERO,
                    source_duration: RationalTime::from_integer(4),
                },
                Command::SetAudioPlugin {
                    id: on_clip,
                    plugin: Some(plugin(
                        "/Library/Audio/Plug-Ins/CLAP/Gain.clap",
                        vec![
                            PluginParam { id: 3, value: 0.25 },
                            PluginParam { id: 0, value: -6.5 },
                        ],
                    )),
                },
                Command::SetAudioPlugin {
                    id: on_track,
                    plugin: Some(plugin("/nowhere/Missing.clap", Vec::new())),
                },
                Command::SetClipAudioEffects {
                    sequence_id,
                    track_id,
                    clip_id,
                    effects: vec![
                        AudioEffect::new(AudioEffectKind::HighPass { cutoff_hz: 90.0 }),
                        AudioEffect {
                            enabled: false,
                            kind: AudioEffectKind::Plugin { plugin: on_clip },
                        },
                    ],
                },
                Command::SetTrackAudioEffects {
                    sequence_id,
                    track_id,
                    effects: vec![AudioEffect::new(AudioEffectKind::Plugin {
                        plugin: on_track,
                    })],
                },
            ],
        )?;
        Ok((project, clip_id, track_id))
    }

    #[test]
    fn plugins_round_trip_even_when_their_files_are_missing() -> TestResult {
        let (project, clip_id, track_id) = project()?;
        let mut connection = Connection::open_in_memory()?;
        save_to_connection(&mut connection, &project)?;
        // Saving again replaces the rows rather than adding to them.
        save_to_connection(&mut connection, &project)?;
        let loaded = load_from_connection(&connection)?;
        assert_eq!(loaded.audio_plugins(), project.audio_plugins());
        assert_eq!(
            loaded.clip_audio_effects(clip_id),
            project.clip_audio_effects(clip_id)
        );
        assert_eq!(
            loaded.track_audio_effects(track_id),
            project.track_audio_effects(track_id)
        );
        Ok(())
    }

    #[test]
    fn a_v64_project_gains_the_plugin_tables() -> TestResult {
        let (project, clip_id, _) = project()?;
        let mut connection = Connection::open_in_memory()?;
        save_to_connection(&mut connection, &project)?;
        // Recreate the v64 layout: no plugin tables or columns.
        connection.execute_batch(
            "DELETE FROM clip_audio_effect WHERE kind = 'plugin';
             DELETE FROM track_audio_effect;
             DROP TABLE audio_plugin_param;
             DROP TABLE audio_plugin;
             ALTER TABLE clip_audio_effect DROP COLUMN plugin;
             ALTER TABLE track_audio_effect DROP COLUMN plugin;
             PRAGMA user_version = 64;",
        )?;
        let migrated = load_from_connection(&connection)?;
        assert!(migrated.audio_plugins().is_empty());
        assert_eq!(migrated.clip_audio_effects(clip_id).len(), 1);
        let version: u32 = connection.query_row("PRAGMA user_version", [], |row| row.get(0))?;
        assert_eq!(version, crate::STORAGE_SCHEMA_VERSION);
        save_to_connection(&mut connection, &project)?;
        assert_eq!(
            load_from_connection(&connection)?.audio_plugins(),
            project.audio_plugins()
        );
        Ok(())
    }

    #[test]
    fn an_effect_without_its_plugin_is_refused_on_load() -> TestResult {
        let (project, _, _) = project()?;
        let mut connection = Connection::open_in_memory()?;
        save_to_connection(&mut connection, &project)?;
        connection.execute_batch("DELETE FROM audio_plugin;")?;
        assert!(load_from_connection(&connection).is_err());
        Ok(())
    }
}
