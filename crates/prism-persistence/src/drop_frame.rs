//! Sequences set to show drop-frame timecode (schema v66; #608): one row
//! per such sequence. Projects saved before have none, so they keep
//! showing non-drop-frame timecode.

use super::{PersistenceError, Project, Transaction, parse_uuid};
use prism_core::SequenceId;
use rusqlite::{Connection, params};
use std::collections::BTreeSet;

/// Table definition shared by fresh databases and the migration.
pub(super) const TABLE: &str = "CREATE TABLE IF NOT EXISTS sequence_drop_frame (
     sequence_id TEXT PRIMARY KEY NOT NULL REFERENCES sequence(id) ON DELETE CASCADE
 );";

pub(super) fn write(
    transaction: &Transaction<'_>,
    project: &Project,
) -> Result<(), PersistenceError> {
    for sequence_id in project.drop_frame_sequences() {
        transaction.execute(
            "INSERT INTO sequence_drop_frame(sequence_id) VALUES(?1)",
            params![sequence_id.as_uuid().to_string()],
        )?;
    }
    Ok(())
}

pub(super) fn read(connection: &Connection) -> Result<BTreeSet<SequenceId>, PersistenceError> {
    let mut statement =
        connection.prepare("SELECT sequence_id FROM sequence_drop_frame ORDER BY sequence_id")?;
    let rows = statement.query_map([], |row| row.get::<_, String>(0))?;
    let mut sequences = BTreeSet::new();
    for row in rows {
        sequences.insert(SequenceId::from_uuid(parse_uuid(
            "sequence_drop_frame.sequence_id",
            &row?,
        )?));
    }
    Ok(sequences)
}

#[cfg(test)]
mod tests {
    use crate::{load_from_connection, save_to_connection};
    use prism_commands::{Command, CommandEngine};
    use prism_core::SequenceId;
    use prism_project::Project;
    use prism_timeline::RationalTime;
    use rusqlite::Connection;

    #[test]
    fn drop_frame_round_trips_and_older_projects_show_non_drop()
    -> Result<(), Box<dyn std::error::Error>> {
        let mut project = Project::new("Timecode");
        let (ntsc, other) = (SequenceId::new(), SequenceId::new());
        let mut commands = Vec::new();
        for id in [ntsc, other] {
            commands.push(Command::CreateSequence {
                id,
                name: "Main".to_owned(),
            });
            commands.push(Command::SetSequenceFrameRate {
                sequence_id: id,
                frame_rate: RationalTime::NTSC_FRAME_RATE,
            });
        }
        commands.push(Command::SetSequenceTimecode {
            sequence_id: ntsc,
            drop_frame: true,
        });
        CommandEngine::execute_transaction(&mut project, "Setup", commands)?;
        let mut connection = Connection::open_in_memory()?;
        save_to_connection(&mut connection, &project)?;
        save_to_connection(&mut connection, &project)?;
        let loaded = load_from_connection(&connection)?;
        assert!(loaded.sequence_drop_frame(ntsc));
        assert!(!loaded.sequence_drop_frame(other));
        assert_eq!(
            loaded.sequence_timecode(ntsc).map(|t| t.format(1800)),
            Some("00:01:00;02".to_owned())
        );
        // Recreate the v65 layout: no table, so every sequence is non-drop.
        connection.execute_batch("DROP TABLE sequence_drop_frame; PRAGMA user_version = 65;")?;
        let migrated = load_from_connection(&connection)?;
        assert!(!migrated.sequence_drop_frame(ntsc));
        let version: u32 = connection.query_row("PRAGMA user_version", [], |row| row.get(0))?;
        assert_eq!(version, crate::STORAGE_SCHEMA_VERSION);
        Ok(())
    }
}
