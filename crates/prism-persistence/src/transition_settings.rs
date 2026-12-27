//! Storage for transition settings: the direction and softness of Wipe,
//! Push and Slide (schema v57), the softness of Iris and Clock Wipe and the
//! colour of Dip to Colour (schema v67). One row per transition whose
//! settings are not the defaults (left, hard edge, black).

use super::{PersistenceError, Project, Transaction, parse_uuid};
use prism_core::TransitionId;
use prism_project::{MAX_WIPE_SOFTNESS, TransitionDirection, TransitionSettings};
use rusqlite::{Connection, params};
use std::collections::BTreeMap;

/// Table definition shared by fresh databases and the migration.
pub(super) const TABLE: &str = "CREATE TABLE IF NOT EXISTS transition_settings (
     transition_id TEXT PRIMARY KEY NOT NULL REFERENCES transition(id) ON DELETE CASCADE,
     direction TEXT NOT NULL CHECK(direction IN ('left', 'right', 'up', 'down')),
     softness INTEGER NOT NULL CHECK(softness >= 0 AND softness <= 50),
     colour INTEGER NOT NULL DEFAULT 0 CHECK(colour >= 0 AND colour <= 16777215)
 );";

/// Adds Dip to Colour's colour to a v66 table: black, as before.
pub(super) fn add_colour_column(connection: &Connection) -> Result<(), PersistenceError> {
    let has_column: bool = connection.query_row(
        "SELECT COUNT(*) > 0 FROM pragma_table_info('transition_settings') WHERE name = 'colour'",
        [],
        |row| row.get(0),
    )?;
    if !has_column {
        connection.execute_batch(
            "ALTER TABLE transition_settings ADD COLUMN colour INTEGER NOT NULL DEFAULT 0 \
             CHECK(colour >= 0 AND colour <= 16777215);",
        )?;
    }
    Ok(())
}

/// `colour` packed as `0xRRGGBB`.
fn packed([red, green, blue]: [u8; 3]) -> u32 {
    u32::from(red) << 16 | u32::from(green) << 8 | u32::from(blue)
}

/// `0xRRGGBB` as RGB.
fn unpacked(colour: u32) -> [u8; 3] {
    let [_, red, green, blue] = colour.to_be_bytes();
    [red, green, blue]
}

pub(super) fn write(
    transaction: &Transaction<'_>,
    project: &Project,
) -> Result<(), PersistenceError> {
    for (transition_id, settings) in project.all_transition_settings() {
        transaction.execute(
            "INSERT INTO transition_settings(transition_id, direction, softness, colour) VALUES(?1, ?2, ?3, ?4)",
            params![
                transition_id.as_uuid().to_string(),
                settings.direction.name(),
                settings.softness,
                packed(settings.colour),
            ],
        )?;
    }
    Ok(())
}

pub(super) fn read(
    connection: &Connection,
) -> Result<BTreeMap<TransitionId, TransitionSettings>, PersistenceError> {
    let mut statement = connection
        .prepare("SELECT transition_id, direction, softness, colour FROM transition_settings")?;
    let rows = statement.query_map([], |row| {
        Ok((
            row.get::<_, String>(0)?,
            row.get::<_, String>(1)?,
            row.get::<_, u8>(2)?,
            row.get::<_, u32>(3)?,
        ))
    })?;
    let mut all = BTreeMap::new();
    for row in rows {
        let (transition_id, direction, softness, colour) = row?;
        let direction =
            TransitionDirection::from_name(&direction).ok_or(PersistenceError::InvalidEnum {
                field: "transition_settings.direction",
                value: direction.clone(),
            })?;
        if softness > MAX_WIPE_SOFTNESS {
            return Err(PersistenceError::InvalidEnum {
                field: "transition_settings.softness",
                value: softness.to_string(),
            });
        }
        all.insert(
            TransitionId::from_uuid(parse_uuid(
                "transition_settings.transition_id",
                &transition_id,
            )?),
            TransitionSettings {
                direction,
                softness,
                colour: unpacked(colour),
            },
        );
    }
    Ok(all)
}

#[cfg(test)]
mod tests {
    use super::*;
    use prism_commands::{Command, CommandEngine};
    use prism_core::{ClipId, MediaAssetId, SequenceId, TrackId};
    use prism_project::{TrackKind, TransitionAlignment, TransitionKind};
    use prism_timeline::RationalTime;

    #[test]
    fn moving_transitions_round_trip_and_migrate_from_v56() -> Result<(), Box<dyn std::error::Error>>
    {
        let mut project = Project::new("Moves");
        let (media_id, sequence_id, track_id) =
            (MediaAssetId::new(), SequenceId::new(), TrackId::new());
        let clips = [ClipId::new(), ClipId::new(), ClipId::new(), ClipId::new()];
        let (wipe, slide, dip) = (
            TransitionId::new(),
            TransitionId::new(),
            TransitionId::new(),
        );
        let mut commands = vec![
            Command::ImportMedia {
                id: media_id,
                source_path: "clip.mov".to_owned(),
            },
            Command::CreateSequence {
                id: sequence_id,
                name: "Main".to_owned(),
            },
            Command::CreateTrack {
                sequence_id,
                id: track_id,
                kind: TrackKind::Video,
            },
        ];
        for (index, id) in (0..).zip(clips) {
            commands.push(Command::InsertClip {
                sequence_id,
                track_id,
                id,
                media_id,
                timeline_start: RationalTime::from_integer(4 * index),
                source_start: RationalTime::from_integer(1),
                source_duration: RationalTime::from_integer(4),
            });
        }
        for (id, pair, kind) in [
            (wipe, [clips[0], clips[1]], TransitionKind::Wipe),
            (slide, [clips[1], clips[2]], TransitionKind::Slide),
            (dip, [clips[2], clips[3]], TransitionKind::DipToBlack),
        ] {
            commands.push(Command::AddTransition {
                sequence_id,
                id,
                outgoing_clip: pair[0],
                incoming_clip: pair[1],
                duration: RationalTime::from_integer(1),
                alignment: TransitionAlignment::Centered,
                kind,
            });
        }
        let settings = TransitionSettings {
            direction: TransitionDirection::Down,
            softness: 25,
            ..TransitionSettings::default()
        };
        commands.push(Command::SetTransitionStyle {
            sequence_id,
            transition_id: wipe,
            kind: TransitionKind::Wipe,
            settings,
        });
        CommandEngine::execute_transaction(&mut project, "Moves", commands)?;
        let mut connection = Connection::open_in_memory()?;
        crate::save_to_connection(&mut connection, &project)?;
        let restored = crate::load_from_connection(&connection)?;
        assert_eq!(restored.transition_settings(wipe), settings);
        assert_eq!(
            restored.transition_settings(slide),
            TransitionSettings::default()
        );
        assert_eq!(restored.all_transition_settings().len(), 1);
        let kinds: Vec<_> = restored.sequences[&sequence_id]
            .transitions
            .iter()
            .map(|transition| transition.kind)
            .collect();
        assert_eq!(
            kinds,
            [
                TransitionKind::Wipe,
                TransitionKind::Slide,
                TransitionKind::DipToBlack
            ]
        );

        // A v56 file has dips but no moving kinds and no settings table.
        connection.execute_batch(
            "DELETE FROM transition WHERE kind IN ('wipe', 'slide');
             DROP TABLE transition_settings;
             PRAGMA user_version = 56;",
        )?;
        let migrated = crate::load_from_connection(&connection)?;
        assert!(migrated.all_transition_settings().is_empty());
        assert_eq!(migrated.sequences[&sequence_id].transitions.len(), 1);
        let version: u32 = connection.query_row("PRAGMA user_version", [], |row| row.get(0))?;
        assert_eq!(version, crate::STORAGE_SCHEMA_VERSION);
        Ok(())
    }

    #[test]
    #[allow(clippy::too_many_lines)]
    fn shapes_and_colour_dips_round_trip_and_migrate_from_v66()
    -> Result<(), Box<dyn std::error::Error>> {
        let mut project = Project::new("Shapes");
        let (media_id, sequence_id, track_id) =
            (MediaAssetId::new(), SequenceId::new(), TrackId::new());
        let clips = [
            ClipId::new(),
            ClipId::new(),
            ClipId::new(),
            ClipId::new(),
            ClipId::new(),
        ];
        let mut commands = vec![
            Command::ImportMedia {
                id: media_id,
                source_path: "clip.mov".to_owned(),
            },
            Command::CreateSequence {
                id: sequence_id,
                name: "Main".to_owned(),
            },
            Command::CreateTrack {
                sequence_id,
                id: track_id,
                kind: TrackKind::Video,
            },
        ];
        for (index, id) in (0..).zip(clips) {
            commands.push(Command::InsertClip {
                sequence_id,
                track_id,
                id,
                media_id,
                timeline_start: RationalTime::from_integer(4 * index),
                source_start: RationalTime::from_integer(1),
                source_duration: RationalTime::from_integer(4),
            });
        }
        let styles = [
            (
                TransitionKind::IrisRound,
                TransitionSettings {
                    softness: 20,
                    ..TransitionSettings::default()
                },
            ),
            (TransitionKind::IrisBox, TransitionSettings::default()),
            (
                TransitionKind::ClockWipe,
                TransitionSettings {
                    softness: 5,
                    ..TransitionSettings::default()
                },
            ),
            (
                TransitionKind::DipToColour,
                TransitionSettings {
                    colour: [255, 128, 1],
                    ..TransitionSettings::default()
                },
            ),
        ];
        let ids: Vec<_> = styles.iter().map(|_| TransitionId::new()).collect();
        for (index, ((kind, settings), id)) in styles.iter().zip(&ids).enumerate() {
            commands.push(Command::AddTransition {
                sequence_id,
                id: *id,
                outgoing_clip: clips[index],
                incoming_clip: clips[index + 1],
                duration: RationalTime::from_integer(1),
                alignment: TransitionAlignment::Centered,
                kind: *kind,
            });
            commands.push(Command::SetTransitionStyle {
                sequence_id,
                transition_id: *id,
                kind: *kind,
                settings: *settings,
            });
        }
        CommandEngine::execute_transaction(&mut project, "Shapes", commands)?;
        let mut connection = Connection::open_in_memory()?;
        crate::save_to_connection(&mut connection, &project)?;
        let restored = crate::load_from_connection(&connection)?;
        for ((kind, settings), id) in styles.iter().zip(&ids) {
            assert_eq!(restored.transition_settings(*id), *settings, "{kind:?}");
        }
        let kinds: Vec<_> = restored.sequences[&sequence_id]
            .transitions
            .iter()
            .map(|transition| transition.kind)
            .collect();
        assert_eq!(kinds, styles.map(|(kind, _)| kind));

        // A v66 file allows neither the new kinds nor a colour.
        connection.execute_batch("DELETE FROM transition; DROP TABLE transition_settings;")?;
        crate::audio_tests::downgrade_transitions(
            &connection,
            "'dissolve', 'dip_to_black', 'dip_to_white', 'wipe', 'push', 'slide', 'constant_power', 'constant_gain', 'exponential_fade'",
            66,
        )?;
        connection.execute_batch(
            "CREATE TABLE transition_settings (
                 transition_id TEXT PRIMARY KEY NOT NULL REFERENCES transition(id) ON DELETE CASCADE,
                 direction TEXT NOT NULL CHECK(direction IN ('left', 'right', 'up', 'down')),
                 softness INTEGER NOT NULL CHECK(softness >= 0 AND softness <= 50)
             );",
        )?;
        let migrated = crate::load_from_connection(&connection)?;
        assert!(migrated.all_transition_settings().is_empty());
        let version: u32 = connection.query_row("PRAGMA user_version", [], |row| row.get(0))?;
        assert_eq!(version, crate::STORAGE_SCHEMA_VERSION);
        // The migrated file takes the new kinds and a colour.
        crate::save_to_connection(&mut connection, &project)?;
        let again = crate::load_from_connection(&connection)?;
        assert_eq!(again.transition_settings(ids[3]).colour, [255, 128, 1]);
        Ok(())
    }
}
