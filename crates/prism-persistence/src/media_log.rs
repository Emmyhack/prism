use crate::{PersistenceError, parse_uuid};
use prism_core::MediaAssetId;
use prism_project::{MarkerColor, MediaLog, Project};
use rusqlite::{Connection, Transaction, params};
use std::collections::BTreeMap;

pub(super) const TABLE: &str = "CREATE TABLE IF NOT EXISTS media_log (
    media_id TEXT PRIMARY KEY NOT NULL REFERENCES media(id),
    description TEXT NOT NULL,
    scene TEXT NOT NULL,
    take TEXT NOT NULL,
    notes TEXT NOT NULL,
    custom_fields_json TEXT NOT NULL DEFAULT '{}',
    label TEXT CHECK(label IS NULL OR label IN ('amber', 'red', 'rose', 'violet', 'blue', 'cyan', 'green', 'yellow'))
);";

pub(super) fn read(
    connection: &Connection,
) -> Result<BTreeMap<MediaAssetId, MediaLog>, PersistenceError> {
    let mut statement = connection.prepare(
        "SELECT media_id, description, scene, take, notes, custom_fields_json, label FROM media_log",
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
                label: None,
            },
            row.get::<_, Option<String>>(6)?,
        ))
    })?;
    rows.map(|row| {
        let (id, mut log, label) = row?;
        log.label = label
            .map(|name| {
                MarkerColor::from_name(&name).ok_or(PersistenceError::InvalidEnum {
                    field: "media_log.label",
                    value: name,
                })
            })
            .transpose()?;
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
        "INSERT INTO media_log(media_id, description, scene, take, notes, custom_fields_json, label) VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?7)",
    )?;
    for (id, log) in project.media_logs() {
        statement.execute(params![
            id.as_uuid().to_string(),
            log.description,
            log.scene,
            log.take,
            log.notes,
            serde_json::to_string(&log.custom_fields)
                .map_err(|error| PersistenceError::Integrity(error.to_string()))?,
            log.label.map(MarkerColor::name),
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

    #[test]
    fn media_labels_save_reload_and_migrate_unlabelled() -> Result<(), Box<dyn std::error::Error>> {
        let mut connection = Connection::open_in_memory()?;
        let mut project = Project::new("Labels");
        let id = MediaAssetId::new();
        CommandEngine::execute(
            &mut project,
            Command::ImportMedia {
                id,
                source_path: "/footage/label.mov".into(),
            },
        )?;
        let log = MediaLog {
            scene: "4".into(),
            label: Some(MarkerColor::Cyan),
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

        // A label alone keeps the log; a version 43 file has no label column.
        let labelled = MediaLog {
            label: Some(MarkerColor::Rose),
            ..MediaLog::default()
        };
        CommandEngine::execute(
            &mut project,
            Command::SetMediaLog {
                id,
                log: labelled.clone(),
            },
        )?;
        crate::save_to_connection(&mut connection, &project)?;
        assert_eq!(
            crate::load_from_connection(&connection)?.media_log(id),
            Some(&labelled)
        );
        connection.execute_batch(
            "UPDATE media_log SET scene = '9'; ALTER TABLE media_log DROP COLUMN label; PRAGMA user_version = 43;",
        )?;
        let migrated = crate::load_from_connection(&connection)?;
        assert_eq!(
            migrated.media_log(id),
            Some(&MediaLog {
                scene: "9".into(),
                ..MediaLog::default()
            })
        );
        Ok(())
    }
}
