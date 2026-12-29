//! Storage for audio clip effects (schema v28) and track inserts (v48): one
//! row per effect, in stack order, with up to three parameters in `a`, `b`
//! and `c`.

use super::{PersistenceError, Project, Transaction, parse_uuid};
use prism_core::{AudioPluginId, ClipId, TrackId};
use prism_project::{AUDIO_EFFECTS, AudioEffect, AudioEffectKind};
use rusqlite::{Connection, params};
use std::collections::BTreeMap;

/// Table definition shared by fresh databases and the migration.
pub(super) const TABLE: &str = "CREATE TABLE IF NOT EXISTS clip_audio_effect (
     clip_id TEXT NOT NULL REFERENCES clip(id) ON DELETE CASCADE,
     position INTEGER NOT NULL CHECK(position >= 0),
     kind TEXT NOT NULL,
     enabled INTEGER NOT NULL CHECK(enabled IN (0, 1)),
     a REAL NOT NULL DEFAULT 0,
     b REAL NOT NULL DEFAULT 0,
     c REAL NOT NULL DEFAULT 0,
     plugin TEXT,
     PRIMARY KEY(clip_id, position)
 );";

/// Track inserts (schema v48): the same rows, keyed by audio track.
pub(super) const TRACK_TABLE: &str = "CREATE TABLE IF NOT EXISTS track_audio_effect (
     track_id TEXT NOT NULL REFERENCES track(id) ON DELETE CASCADE,
     position INTEGER NOT NULL CHECK(position >= 0),
     kind TEXT NOT NULL,
     enabled INTEGER NOT NULL CHECK(enabled IN (0, 1)),
     a REAL NOT NULL DEFAULT 0,
     b REAL NOT NULL DEFAULT 0,
     c REAL NOT NULL DEFAULT 0,
     plugin TEXT,
     PRIMARY KEY(track_id, position)
 );";

const fn kind_name(kind: &AudioEffectKind) -> &'static str {
    match kind {
        AudioEffectKind::HighPass { .. } => "high_pass",
        AudioEffectKind::Equalizer { .. } => "equalizer",
        AudioEffectKind::Compressor { .. } => "compressor",
        AudioEffectKind::NoiseReduction { .. } => "noise_reduction",
        AudioEffectKind::HumRemoval { .. } => "hum_removal",
        AudioEffectKind::DeEsser { .. } => "de_esser",
        AudioEffectKind::Reverb { .. } => "reverb",
        AudioEffectKind::EnhanceSpeech { .. } => "enhance_speech",
        AudioEffectKind::FillLeft => "fill_left",
        AudioEffectKind::FillRight => "fill_right",
        AudioEffectKind::SwapChannels => "swap_channels",
        AudioEffectKind::Plugin { .. } => "plugin",
    }
}

pub(super) fn write(
    transaction: &Transaction<'_>,
    project: &Project,
) -> Result<(), PersistenceError> {
    for (clip_id, effects) in project.all_clip_audio_effects() {
        write_stack(
            transaction,
            "clip_audio_effect",
            "clip_id",
            clip_id.as_uuid(),
            effects,
        )?;
    }
    for (track_id, effects) in &project.audio().track_effects {
        write_stack(
            transaction,
            "track_audio_effect",
            "track_id",
            track_id.as_uuid(),
            effects,
        )?;
    }
    Ok(())
}

/// Writes one stack's rows into `table`, keyed by `owner` in `column`.
fn write_stack(
    transaction: &Transaction<'_>,
    table: &str,
    column: &str,
    owner: uuid::Uuid,
    effects: &[AudioEffect],
) -> Result<(), PersistenceError> {
    for (position, effect) in effects.iter().enumerate() {
        let mut columns = [0.0_f32; 3];
        for (slot, value) in columns.iter_mut().zip(effect.kind.values()) {
            *slot = value;
        }
        transaction.execute(
            &format!(
                "INSERT INTO {table}({column}, position, kind, enabled, a, b, c, plugin)
                 VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)"
            ),
            params![
                owner.to_string(),
                i64::try_from(position).unwrap_or(i64::MAX),
                kind_name(&effect.kind),
                effect.enabled,
                f64::from(columns[0]),
                f64::from(columns[1]),
                f64::from(columns[2]),
                match effect.kind {
                    AudioEffectKind::Plugin { plugin } => Some(plugin.as_uuid().to_string()),
                    _ => None,
                },
            ],
        )?;
    }
    Ok(())
}

/// Reads audio effect stacks in order; `Project::restore` validates them.
pub(super) fn read(
    connection: &Connection,
) -> Result<BTreeMap<ClipId, Vec<AudioEffect>>, PersistenceError> {
    Ok(read_stacks(connection, "clip_audio_effect", "clip_id")?
        .into_iter()
        .map(|(owner, effects)| (ClipId::from_uuid(owner), effects))
        .collect())
}

/// Reads track insert stacks in order (schema v48).
pub(super) fn read_tracks(
    connection: &Connection,
) -> Result<BTreeMap<TrackId, Vec<AudioEffect>>, PersistenceError> {
    Ok(read_stacks(connection, "track_audio_effect", "track_id")?
        .into_iter()
        .map(|(owner, effects)| (TrackId::from_uuid(owner), effects))
        .collect())
}

fn read_stacks(
    connection: &Connection,
    table: &'static str,
    column: &'static str,
) -> Result<BTreeMap<uuid::Uuid, Vec<AudioEffect>>, PersistenceError> {
    let mut statement = connection.prepare(&format!(
        "SELECT {column}, kind, enabled, a, b, c, plugin FROM {table} ORDER BY {column}, position"
    ))?;
    let rows = statement.query_map([], |row| {
        Ok((
            row.get::<_, String>(0)?,
            row.get::<_, String>(1)?,
            row.get::<_, bool>(2)?,
            [
                row.get::<_, f64>(3)?,
                row.get::<_, f64>(4)?,
                row.get::<_, f64>(5)?,
            ],
            row.get::<_, Option<String>>(6)?,
        ))
    })?;
    let mut stacks: BTreeMap<uuid::Uuid, Vec<AudioEffect>> = BTreeMap::new();
    for row in rows {
        let (raw_owner, name, enabled, columns, plugin) = row?;
        if name == "plugin" {
            let plugin = plugin.ok_or_else(|| PersistenceError::InvalidEnum {
                field: "audio_effect.plugin",
                value: String::new(),
            })?;
            let plugin = AudioPluginId::from_uuid(parse_uuid("audio_effect.plugin", &plugin)?);
            stacks
                .entry(parse_uuid(column, &raw_owner)?)
                .or_default()
                .push(AudioEffect {
                    enabled,
                    kind: AudioEffectKind::Plugin { plugin },
                });
            continue;
        }
        let template = AUDIO_EFFECTS
            .iter()
            .find(|kind| kind_name(kind) == name)
            .ok_or_else(|| PersistenceError::InvalidEnum {
                field: "audio_effect.kind",
                value: name.clone(),
            })?;
        #[allow(clippy::cast_possible_truncation)]
        let columns = columns.map(|value| value as f32);
        let kind = template
            .with_values(&columns[..template.values().len()])
            .ok_or_else(|| PersistenceError::InvalidEnum {
                field: "audio_effect.kind",
                value: name,
            })?;
        stacks
            .entry(parse_uuid(column, &raw_owner)?)
            .or_default()
            .push(AudioEffect { enabled, kind });
    }
    Ok(stacks)
}

#[cfg(test)]
mod tests {
    use crate::{load_from_connection, save_to_connection};
    use prism_commands::{Command, CommandEngine};
    use prism_core::{ClipId, MediaAssetId, SequenceId, TrackId};
    use prism_project::{AudioEffect, AudioEffectKind, Project, TrackKind};
    use prism_timeline::RationalTime;
    use rusqlite::Connection;

    /// One of each audio effect, one bypassed.
    fn every_effect() -> Vec<AudioEffect> {
        vec![
            AudioEffect::new(AudioEffectKind::HighPass { cutoff_hz: 120.5 }),
            AudioEffect {
                enabled: false,
                kind: AudioEffectKind::Equalizer {
                    low_db: -3.0,
                    mid_db: 2.5,
                    high_db: 4.0,
                },
            },
            AudioEffect::new(AudioEffectKind::Compressor {
                threshold_db: -24.0,
                ratio: 2.5,
                makeup_db: 6.0,
            }),
            AudioEffect::new(AudioEffectKind::NoiseReduction {
                reduction_db: 15.5,
                sensitivity_db: 4.0,
            }),
            AudioEffect::new(AudioEffectKind::HumRemoval {
                frequency_hz: 60.0,
                harmonics: 6.0,
                reduction_db: 40.0,
            }),
            AudioEffect::new(AudioEffectKind::DeEsser {
                frequency_hz: 7000.0,
                threshold_db: -24.0,
                reduction_db: 10.0,
            }),
            AudioEffect::new(AudioEffectKind::EnhanceSpeech { amount: 65.5 }),
            AudioEffect::new(AudioEffectKind::FillLeft),
        ]
    }

    /// Track inserts, one bypassed, on the fixture's audio track, survive a
    /// save (schema v48), and a v47 project opens with none.
    fn track_inserts_round_trip(
        mut project: Project,
        sequence_id: SequenceId,
        track_id: TrackId,
    ) -> Result<(), Box<dyn std::error::Error>> {
        let inserts = vec![
            AudioEffect::new(AudioEffectKind::EnhanceSpeech { amount: 40.0 }),
            AudioEffect::new(AudioEffectKind::SwapChannels),
            AudioEffect {
                enabled: false,
                kind: AudioEffectKind::Reverb {
                    size: 0.25,
                    damping: 0.75,
                    mix: 30.0,
                },
            },
        ];
        CommandEngine::execute(
            &mut project,
            Command::SetTrackAudioEffects {
                sequence_id,
                track_id,
                effects: inserts.clone(),
            },
        )?;
        let mut connection = Connection::open_in_memory()?;
        save_to_connection(&mut connection, &project)?;
        assert_eq!(
            load_from_connection(&connection)?.track_audio_effects(track_id),
            inserts.as_slice()
        );
        // A v47 project, before track inserts, opens with none.
        let mut older = Connection::open_in_memory()?;
        save_to_connection(&mut older, &project)?;
        older.execute_batch("DROP TABLE track_audio_effect; PRAGMA user_version = 47;")?;
        assert!(
            load_from_connection(&older)?
                .track_audio_effects(track_id)
                .is_empty()
        );
        Ok(())
    }

    #[test]
    fn audio_effects_round_trip_and_v27_projects_open_without_any()
    -> Result<(), Box<dyn std::error::Error>> {
        let mut project = Project::new("Audio effects");
        let (media_id, sequence_id, track_id, clip_id) = (
            MediaAssetId::new(),
            SequenceId::new(),
            TrackId::new(),
            ClipId::new(),
        );
        let effects = every_effect();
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
                Command::SetClipAudioEffects {
                    sequence_id,
                    track_id,
                    clip_id,
                    effects: effects.clone(),
                },
            ],
        )?;
        let property = prism_project::AnimatedProperty::Effect {
            effect: 0,
            setting: 0,
        };
        CommandEngine::execute(
            &mut project,
            Command::SetClipKeyframe {
                sequence_id,
                track_id,
                clip_id,
                property,
                time: RationalTime::ZERO,
                value: 220.0,
                interpolation: prism_project::KeyframeInterpolation::Linear,
            },
        )?;
        let mut connection = Connection::open_in_memory()?;
        save_to_connection(&mut connection, &project)?;
        assert_eq!(
            load_from_connection(&connection)?.clip_audio_effects(clip_id),
            effects.as_slice()
        );
        track_inserts_round_trip(project.clone(), sequence_id, track_id)?;
        assert_eq!(
            load_from_connection(&connection)?.clip_keyframes(clip_id),
            project.clip_keyframes(clip_id)
        );
        // Recreate the v27 layout, before audio effects and their keyframes.
        connection.execute_batch("DELETE FROM clip_effect_keyframe; DROP TABLE clip_audio_effect; PRAGMA user_version = 27;")?;
        let migrated = load_from_connection(&connection)?;
        assert!(migrated.clip_audio_effects(clip_id).is_empty());
        let version: u32 = connection.query_row("PRAGMA user_version", [], |row| row.get(0))?;
        assert_eq!(version, crate::STORAGE_SCHEMA_VERSION);
        Ok(())
    }
}
