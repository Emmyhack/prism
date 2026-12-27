//! Storage for Interpret Footage field orders (#652, schema v70): one row
//! per source whose field order is set by hand.

use super::{PersistenceError, Project, Transaction, parse_uuid};
use prism_core::MediaAssetId;
use prism_project::MediaFieldOrder;
use rusqlite::{Connection, params};
use std::collections::BTreeMap;

/// Table definition shared by fresh databases and the migration.
pub(super) const TABLE: &str = "CREATE TABLE IF NOT EXISTS media_field_order (
     media_id TEXT PRIMARY KEY NOT NULL REFERENCES media(id) ON DELETE CASCADE,
     field_order TEXT NOT NULL CHECK(field_order IN ('progressive', 'upper', 'lower'))
 );";

pub(super) fn write(
    transaction: &Transaction<'_>,
    project: &Project,
) -> Result<(), PersistenceError> {
    for (media_id, order) in project.media_field_orders() {
        transaction.execute(
            "INSERT INTO media_field_order(media_id, field_order) VALUES(?1, ?2)",
            params![media_id.as_uuid().to_string(), order.name()],
        )?;
    }
    Ok(())
}

pub(super) fn read(
    connection: &Connection,
) -> Result<BTreeMap<MediaAssetId, MediaFieldOrder>, PersistenceError> {
    let mut statement =
        connection.prepare("SELECT media_id, field_order FROM media_field_order")?;
    let rows = statement.query_map([], |row| {
        Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
    })?;
    let mut orders = BTreeMap::new();
    for row in rows {
        let (media_id, name) = row?;
        let order = MediaFieldOrder::from_name(&name).ok_or(PersistenceError::InvalidEnum {
            field: "media_field_order.field_order",
            value: name,
        })?;
        orders.insert(
            MediaAssetId::from_uuid(parse_uuid("media_field_order.media_id", &media_id)?),
            order,
        );
    }
    Ok(orders)
}

#[cfg(test)]
mod tests {
    use super::*;
    use prism_commands::{Command, CommandEngine};

    #[test]
    fn field_orders_round_trip_and_migrate_from_v69() -> Result<(), Box<dyn std::error::Error>> {
        let mut project = Project::new("Interpret");
        let (interlaced, other) = (MediaAssetId::new(), MediaAssetId::new());
        CommandEngine::execute_transaction(
            &mut project,
            "Setup",
            vec![
                Command::ImportMedia {
                    id: interlaced,
                    source_path: "/media/dv.mov".to_owned(),
                },
                Command::ImportMedia {
                    id: other,
                    source_path: "/media/film.mov".to_owned(),
                },
                Command::SetMediaFieldOrder {
                    media_id: interlaced,
                    field_order: Some(MediaFieldOrder::LowerFirst),
                },
            ],
        )?;
        assert_eq!(
            project.media_field_order(interlaced),
            Some(MediaFieldOrder::LowerFirst)
        );
        assert_eq!(project.media_field_order(other), None);
        let folder =
            std::env::temp_dir().join(format!("prism-field-orders-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder)?;
        let path = folder.join("interpret.prism");
        crate::save_atomic(&project, &path)?;
        let restored = crate::load(&path)?;
        assert_eq!(restored.media_field_orders(), project.media_field_orders());

        // A v69 file has no table; it opens with every source as in file.
        let connection = Connection::open(&path)?;
        connection.execute_batch("DROP TABLE media_field_order; PRAGMA user_version = 69;")?;
        drop(connection);
        let migrated = crate::load(&path)?;
        assert!(migrated.media_field_orders().is_empty());
        crate::save_atomic(&migrated, &path)?;
        std::fs::remove_dir_all(&folder)?;
        Ok(())
    }
}
