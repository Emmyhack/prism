use super::{PersistenceError, parse_uuid};
use prism_core::MediaAssetId;
use prism_project::{MediaBins, Project};
use rusqlite::{Connection, Transaction, params};
use std::collections::BTreeSet;

pub(super) const TABLES: &str = "CREATE TABLE IF NOT EXISTS media_bin (
    path TEXT NOT NULL PRIMARY KEY
);
CREATE TABLE IF NOT EXISTS media_bin_member (
    media_id TEXT NOT NULL PRIMARY KEY REFERENCES media(id),
    path TEXT NOT NULL REFERENCES media_bin(path)
);";

pub(super) fn read(connection: &Connection) -> Result<MediaBins, PersistenceError> {
    let mut paths = connection.prepare("SELECT path FROM media_bin")?;
    let folders = paths
        .query_map([], |row| row.get::<_, String>(0))?
        .collect::<Result<BTreeSet<_>, _>>()?;
    let mut memberships = connection.prepare("SELECT media_id, path FROM media_bin_member")?;
    let rows = memberships.query_map([], |row| {
        Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
    })?;
    let members = rows
        .map(|row| {
            let (id, path) = row?;
            let id = MediaAssetId::from_uuid(parse_uuid("media_bin_member.media_id", &id)?);
            Ok((id, path))
        })
        .collect::<Result<_, PersistenceError>>()?;
    Ok(MediaBins { folders, members })
}

pub(super) fn write(
    transaction: &Transaction<'_>,
    project: &Project,
) -> Result<(), PersistenceError> {
    let mut folder = transaction.prepare("INSERT INTO media_bin(path) VALUES(?1)")?;
    let mut member =
        transaction.prepare("INSERT INTO media_bin_member(media_id, path) VALUES(?1, ?2)")?;
    for path in &project.media_bins().folders {
        folder.execute([path])?;
    }
    for (id, path) in &project.media_bins().members {
        member.execute(params![id.as_uuid().to_string(), path])?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use prism_commands::{Command, CommandEngine};

    #[test]
    fn nested_bins_and_memberships_round_trip_and_migrate_from_v32()
    -> Result<(), Box<dyn std::error::Error>> {
        let mut project = Project::new("Bins");
        let id = MediaAssetId::new();
        CommandEngine::execute_transaction(
            &mut project,
            "Organize media",
            vec![
                Command::ImportMedia {
                    id,
                    source_path: "clip.mov".to_owned(),
                },
                Command::CreateMediaBin {
                    path: "Interview".to_owned(),
                },
                Command::CreateMediaBin {
                    path: "Interview/Day 1".to_owned(),
                },
                Command::SetMediaBin {
                    id,
                    path: Some("Interview/Day 1".to_owned()),
                },
            ],
        )?;
        assert!(
            CommandEngine::execute(
                &mut project,
                Command::CreateMediaBin {
                    path: "Missing/Child".to_owned(),
                }
            )
            .is_err()
        );
        let mut connection = Connection::open_in_memory()?;
        crate::save_to_connection(&mut connection, &project)?;
        let restored = crate::load_from_connection(&connection)?;
        assert_eq!(restored.media_bin(id), Some("Interview/Day 1"));
        assert_eq!(restored.media_bins().folders, project.media_bins().folders);

        connection.execute_batch(
            "DROP TABLE media_bin_member; DROP TABLE media_bin; PRAGMA user_version = 32;",
        )?;
        let migrated = crate::load_from_connection(&connection)?;
        assert!(migrated.media_bins().folders.is_empty());
        assert!(migrated.media_bin(id).is_none());
        assert!(migrated.media.contains_key(&id));
        Ok(())
    }
}
