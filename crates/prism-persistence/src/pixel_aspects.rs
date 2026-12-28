//! Storage for Interpret Footage pixel aspects (#656, schema v71): one row
//! per source whose pixel aspect is set by hand.

use super::{PersistenceError, Project, Transaction, parse_uuid};
use prism_core::MediaAssetId;
use prism_project::MediaPixelAspect;
use rusqlite::{Connection, params};
use std::collections::BTreeMap;

/// Table definition shared by fresh databases and the migration.
pub(super) const TABLE: &str = "CREATE TABLE IF NOT EXISTS media_pixel_aspect (
     media_id TEXT PRIMARY KEY NOT NULL REFERENCES media(id) ON DELETE CASCADE,
     num INTEGER NOT NULL CHECK(num > 0),
     den INTEGER NOT NULL CHECK(den > 0)
 );";

pub(super) fn write(
    transaction: &Transaction<'_>,
    project: &Project,
) -> Result<(), PersistenceError> {
    for (media_id, aspect) in project.media_pixel_aspects() {
        transaction.execute(
            "INSERT INTO media_pixel_aspect(media_id, num, den) VALUES(?1, ?2, ?3)",
            params![media_id.as_uuid().to_string(), aspect.num(), aspect.den()],
        )?;
    }
    Ok(())
}

pub(super) fn read(
    connection: &Connection,
) -> Result<BTreeMap<MediaAssetId, MediaPixelAspect>, PersistenceError> {
    let mut statement = connection.prepare("SELECT media_id, num, den FROM media_pixel_aspect")?;
    let rows = statement.query_map([], |row| {
        Ok((
            row.get::<_, String>(0)?,
            row.get::<_, u32>(1)?,
            row.get::<_, u32>(2)?,
        ))
    })?;
    let mut aspects = BTreeMap::new();
    for row in rows {
        let (media_id, num, den) = row?;
        let aspect = MediaPixelAspect::new(num, den).ok_or(PersistenceError::InvalidEnum {
            field: "media_pixel_aspect",
            value: format!("{num}/{den}"),
        })?;
        aspects.insert(
            MediaAssetId::from_uuid(parse_uuid("media_pixel_aspect.media_id", &media_id)?),
            aspect,
        );
    }
    Ok(aspects)
}

#[cfg(test)]
mod tests {
    use super::*;
    use prism_commands::{Command, CommandEngine};

    #[test]
    fn pixel_aspects_round_trip_and_migrate_from_v70() -> Result<(), Box<dyn std::error::Error>> {
        let mut project = Project::new("Interpret");
        let (hdv, other) = (MediaAssetId::new(), MediaAssetId::new());
        CommandEngine::execute_transaction(
            &mut project,
            "Setup",
            vec![
                Command::ImportMedia {
                    id: hdv,
                    source_path: "/media/hdv.m2t".to_owned(),
                },
                Command::ImportMedia {
                    id: other,
                    source_path: "/media/film.mov".to_owned(),
                },
                Command::SetMediaPixelAspect {
                    media_id: hdv,
                    pixel_aspect: MediaPixelAspect::new(4, 3),
                },
            ],
        )?;
        assert_eq!(project.media_pixel_aspect(hdv), MediaPixelAspect::new(4, 3));
        assert_eq!(project.media_pixel_aspect(other), None);
        let folder =
            std::env::temp_dir().join(format!("prism-pixel-aspects-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder)?;
        let path = folder.join("interpret.prism");
        crate::save_atomic(&project, &path)?;
        let restored = crate::load(&path)?;
        assert_eq!(
            restored.media_pixel_aspects(),
            project.media_pixel_aspects()
        );

        // A v70 file has no table; it opens with every source as in file.
        let connection = Connection::open(&path)?;
        connection.execute_batch("DROP TABLE media_pixel_aspect; PRAGMA user_version = 70;")?;
        drop(connection);
        let migrated = crate::load(&path)?;
        assert!(migrated.media_pixel_aspects().is_empty());
        crate::save_atomic(&migrated, &path)?;
        std::fs::remove_dir_all(&folder)?;
        Ok(())
    }
}
