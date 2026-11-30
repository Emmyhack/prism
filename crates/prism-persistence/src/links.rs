//! Storage for persisted linked-clip groups (schema v13).

use super::{PersistenceError, Project, Transaction, parse_uuid};
use prism_core::{ClipId, LinkId, SequenceId};
use prism_project::ClipLink;
use rusqlite::{Connection, params};
use std::collections::{BTreeMap, BTreeSet};

/// Table definition shared by fresh databases and the v12 to v13 migration.
pub(super) const CLIP_LINK_TABLE: &str = "CREATE TABLE IF NOT EXISTS clip_link (
     link_id TEXT NOT NULL,
     sequence_id TEXT NOT NULL REFERENCES sequence(id) ON DELETE CASCADE,
     clip_id TEXT NOT NULL UNIQUE REFERENCES clip(id) ON DELETE CASCADE,
     PRIMARY KEY(link_id, clip_id)
 );";

pub(super) fn write_links(
    transaction: &Transaction<'_>,
    project: &Project,
) -> Result<(), PersistenceError> {
    for link in project.clip_links() {
        for clip_id in &link.clips {
            transaction.execute(
                "INSERT INTO clip_link(link_id, sequence_id, clip_id) VALUES(?1, ?2, ?3)",
                params![
                    link.id.as_uuid().to_string(),
                    link.sequence_id.as_uuid().to_string(),
                    clip_id.as_uuid().to_string()
                ],
            )?;
        }
    }
    Ok(())
}

/// Reads link groups. Membership rules are enforced by domain validation in
/// `Project::restore`, so a corrupt group is rejected rather than repaired.
pub(super) fn read_links(
    connection: &Connection,
) -> Result<BTreeMap<LinkId, ClipLink>, PersistenceError> {
    let mut statement = connection
        .prepare("SELECT link_id, sequence_id, clip_id FROM clip_link ORDER BY link_id, clip_id")?;
    let rows = statement.query_map([], |row| {
        Ok((
            row.get::<_, String>(0)?,
            row.get::<_, String>(1)?,
            row.get::<_, String>(2)?,
        ))
    })?;
    let mut links: BTreeMap<LinkId, ClipLink> = BTreeMap::new();
    for row in rows {
        let (raw_link, raw_sequence, raw_clip) = row?;
        let id = LinkId::from_uuid(parse_uuid("clip_link.link_id", &raw_link)?);
        let sequence_id =
            SequenceId::from_uuid(parse_uuid("clip_link.sequence_id", &raw_sequence)?);
        let clip_id = ClipId::from_uuid(parse_uuid("clip_link.clip_id", &raw_clip)?);
        let link = links.entry(id).or_insert_with(|| ClipLink {
            id,
            sequence_id,
            clips: BTreeSet::new(),
        });
        if link.sequence_id != sequence_id {
            return Err(PersistenceError::Integrity(format!(
                "link {raw_link} spans more than one sequence"
            )));
        }
        link.clips.insert(clip_id);
    }
    Ok(links)
}
