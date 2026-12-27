//! Storage for clip groups (`docs/QUESTIONS.md`, "Clip groups", schema
//! v68): one row per member clip.

use super::{PersistenceError, Project, Transaction, parse_uuid};
use prism_core::{ClipId, GroupId, SequenceId};
use prism_project::ClipGroup;
use rusqlite::{Connection, params};
use std::collections::{BTreeMap, BTreeSet};

/// Table definition shared by fresh databases and the v67 to v68 migration.
pub(super) const TABLE: &str = "CREATE TABLE IF NOT EXISTS clip_group (
     group_id TEXT NOT NULL,
     sequence_id TEXT NOT NULL REFERENCES sequence(id) ON DELETE CASCADE,
     clip_id TEXT NOT NULL UNIQUE REFERENCES clip(id) ON DELETE CASCADE,
     PRIMARY KEY(group_id, clip_id)
 );";

pub(super) fn write(
    transaction: &Transaction<'_>,
    project: &Project,
) -> Result<(), PersistenceError> {
    for group in project.clip_groups() {
        for clip_id in &group.clips {
            transaction.execute(
                "INSERT INTO clip_group(group_id, sequence_id, clip_id) VALUES(?1, ?2, ?3)",
                params![
                    group.id.as_uuid().to_string(),
                    group.sequence_id.as_uuid().to_string(),
                    clip_id.as_uuid().to_string()
                ],
            )?;
        }
    }
    Ok(())
}

/// Reads groups; `Project::restore` validates them.
pub(super) fn read(
    connection: &Connection,
) -> Result<BTreeMap<GroupId, ClipGroup>, PersistenceError> {
    let mut statement = connection.prepare(
        "SELECT group_id, sequence_id, clip_id FROM clip_group ORDER BY group_id, clip_id",
    )?;
    let rows = statement.query_map([], |row| {
        Ok((
            row.get::<_, String>(0)?,
            row.get::<_, String>(1)?,
            row.get::<_, String>(2)?,
        ))
    })?;
    let mut groups: BTreeMap<GroupId, ClipGroup> = BTreeMap::new();
    for row in rows {
        let (raw_group, raw_sequence, raw_clip) = row?;
        let id = GroupId::from_uuid(parse_uuid("clip_group.group_id", &raw_group)?);
        let sequence_id =
            SequenceId::from_uuid(parse_uuid("clip_group.sequence_id", &raw_sequence)?);
        let clip_id = ClipId::from_uuid(parse_uuid("clip_group.clip_id", &raw_clip)?);
        let group = groups.entry(id).or_insert_with(|| ClipGroup {
            id,
            sequence_id,
            clips: BTreeSet::new(),
        });
        if group.sequence_id != sequence_id {
            return Err(PersistenceError::Integrity(format!(
                "group {raw_group} spans more than one sequence"
            )));
        }
        group.clips.insert(clip_id);
    }
    Ok(groups)
}

#[cfg(test)]
mod tests {
    use super::*;
    use prism_commands::{Command, CommandEngine};
    use prism_core::{MediaAssetId, TrackId};
    use prism_project::TrackKind;
    use prism_timeline::RationalTime;

    #[test]
    fn groups_round_trip_follow_duplicates_and_migrate_from_v67()
    -> Result<(), Box<dyn std::error::Error>> {
        let mut project = Project::new("Groups");
        let (media_id, sequence_id, track_id) =
            (MediaAssetId::new(), SequenceId::new(), TrackId::new());
        let clips = [ClipId::new(), ClipId::new(), ClipId::new()];
        let mut commands = vec![
            Command::ImportMedia {
                id: media_id,
                source_path: "take.mov".to_owned(),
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
        for (id, start) in clips.iter().zip([0, 3, 6]) {
            commands.push(Command::InsertClip {
                sequence_id,
                track_id,
                id: *id,
                media_id,
                timeline_start: RationalTime::from_integer(start),
                source_start: RationalTime::ZERO,
                source_duration: RationalTime::from_integer(2),
            });
        }
        let group_id = GroupId::new();
        commands.push(Command::GroupClips {
            sequence_id,
            group_id,
            clip_ids: vec![clips[0], clips[1]],
        });
        CommandEngine::execute_transaction(&mut project, "Group", commands)?;
        // A copy of the sequence has its own copy of the group.
        let copy = SequenceId::new();
        CommandEngine::execute(
            &mut project,
            Command::DuplicateSequence {
                sequence_id,
                id: copy,
                name: "Copy".to_owned(),
            },
        )?;
        assert_eq!(project.clip_groups().count(), 2);
        let mut connection = Connection::open_in_memory()?;
        crate::save_to_connection(&mut connection, &project)?;
        let restored = crate::load_from_connection(&connection)?;
        assert_eq!(restored.all_clip_groups(), project.all_clip_groups());
        assert_eq!(
            restored.group_of_clip(clips[1]).map(|group| group.id),
            Some(group_id)
        );
        assert!(restored.group_of_clip(clips[2]).is_none());

        connection.execute_batch("DROP TABLE clip_group; PRAGMA user_version = 67;")?;
        let migrated = crate::load_from_connection(&connection)?;
        assert_eq!(migrated.clip_groups().count(), 0);
        let version: u32 = connection.query_row("PRAGMA user_version", [], |row| row.get(0))?;
        assert_eq!(version, crate::STORAGE_SCHEMA_VERSION);
        crate::save_to_connection(&mut connection, &migrated)?;
        Ok(())
    }
}
