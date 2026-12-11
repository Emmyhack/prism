use crate::{PersistenceError, parse_uuid};
use prism_core::MediaAssetId;
use prism_project::{MediaLog, Project};
use rusqlite::{Connection, Transaction, params};
use std::collections::BTreeMap;

pub(super) const TABLE: &str = "CREATE TABLE IF NOT EXISTS media_log (
    media_id TEXT PRIMARY KEY NOT NULL REFERENCES media(id),
    description TEXT NOT NULL,
    scene TEXT NOT NULL,
    take TEXT NOT NULL,
    notes TEXT NOT NULL,
    custom_fields_json TEXT NOT NULL DEFAULT '{}'
);";

pub(super) fn read(
    connection: &Connection,
) -> Result<BTreeMap<MediaAssetId, MediaLog>, PersistenceError> {
    let mut statement = connection.prepare(
        "SELECT media_id, description, scene, take, notes, custom_fields_json FROM media_log",
    )?;
    let rows = statement.query_map([], |row| {
        Ok((
            row.get::<_, String>(0)?,
            MediaLog {
                description: row.get(1)?,
                scene: row.get(2)?,
                take: row.get(3)?,
                notes: row.get(4)?,
                custom_fields: serde_json::from_str::<BTreeMap<String, String>>(
                    &row.get::<_, String>(5)?,
                )
                .map_err(|error| {
                    rusqlite::Error::FromSqlConversionFailure(
                        5,
                        rusqlite::types::Type::Text,
                        Box::new(error),
                    )
                })?,
            },
        ))
    })?;
    rows.map(|row| {
        let (id, log) = row?;
        Ok((
            MediaAssetId::from_uuid(parse_uuid("media_log.media_id", &id)?),
            log,
        ))
    })
    .collect()
}

pub(super) fn write(
    transaction: &Transaction<'_>,
    project: &Project,
) -> Result<(), PersistenceError> {
    let mut statement = transaction.prepare(
        "INSERT INTO media_log(media_id, description, scene, take, notes, custom_fields_json) VALUES(?1, ?2, ?3, ?4, ?5, ?6)",
    )?;
    for (id, log) in project.media_logs() {
        statement.execute(params![
            id.as_uuid().to_string(),
            log.description,
            log.scene,
            log.take,
            log.notes,
            serde_json::to_string(&log.custom_fields)
                .map_err(|error| PersistenceError::Integrity(error.to_string()))?
        ])?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use prism_commands::{Command, CommandEngine};

    #[test]
    fn media_log_migrates_saves_and_clears() -> Result<(), Box<dyn std::error::Error>> {
        let mut connection = Connection::open_in_memory()?;
        let mut project = Project::new("Logging");
        let id = MediaAssetId::new();
        CommandEngine::execute(
            &mut project,
            Command::ImportMedia {
                id,
                source_path: "/footage/shot.mov".into(),
            },
        )?;
        crate::save_to_connection(&mut connection, &project)?;
        connection.execute_batch("DROP TABLE media_log; PRAGMA user_version = 23;")?;
        let mut project = crate::load_from_connection(&connection)?;
        assert!(project.media_log(id).is_none());

        let log = MediaLog {
            description: "Wide angle".into(),
            scene: "12A".into(),
            take: "003".into(),
            notes: "First line\nSecond line".into(),
            ..MediaLog::default()
        };
        CommandEngine::execute(
            &mut project,
            Command::SetMediaLog {
                id,
                log: log.clone(),
            },
        )?;
        crate::save_to_connection(&mut connection, &project)?;
        assert_eq!(
            crate::load_from_connection(&connection)?.media_log(id),
            Some(&log)
        );

        CommandEngine::execute(
            &mut project,
            Command::SetMediaLog {
                id,
                log: MediaLog::default(),
            },
        )?;
        crate::save_to_connection(&mut connection, &project)?;
        assert!(
            crate::load_from_connection(&connection)?
                .media_log(id)
                .is_none()
        );
        Ok(())
    }
}
