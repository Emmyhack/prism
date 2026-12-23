//! Stabilise analyses (`docs/QUESTIONS.md`, "Stabilise"; schema v59): one
//! row per analysed source, its camera path packed as little-endian `f32`
//! triples.

use crate::{PersistenceError, parse_uuid};
use prism_core::MediaAssetId;
use prism_project::{Project, StabilisationAnalysis};
use prism_timeline::RationalTime;
use rusqlite::{Connection, Transaction, params};
use std::collections::BTreeMap;

pub(super) const TABLE: &str = "CREATE TABLE IF NOT EXISTS stabilisation_analysis (
    media_id TEXT PRIMARY KEY NOT NULL REFERENCES media(id),
    source_fingerprint TEXT NOT NULL,
    width INTEGER NOT NULL CHECK(width > 0),
    height INTEGER NOT NULL CHECK(height > 0),
    frame_value INTEGER NOT NULL CHECK(frame_value > 0),
    frame_timescale INTEGER NOT NULL CHECK(frame_timescale > 0),
    path BLOB NOT NULL
);";

fn pack(path: &[[f32; 3]]) -> Vec<u8> {
    path.iter()
        .flatten()
        .flat_map(|value| value.to_le_bytes())
        .collect()
}

fn unpack(bytes: &[u8]) -> Result<Vec<[f32; 3]>, PersistenceError> {
    if !bytes.len().is_multiple_of(12) {
        return Err(PersistenceError::Integrity(
            "a stabilisation path is not whole frames".to_owned(),
        ));
    }
    Ok(bytes
        .chunks_exact(12)
        .map(|frame| {
            let value = |at: usize| {
                f32::from_le_bytes([frame[at], frame[at + 1], frame[at + 2], frame[at + 3]])
            };
            [value(0), value(4), value(8)]
        })
        .collect())
}

pub(super) fn read(
    connection: &Connection,
) -> Result<BTreeMap<MediaAssetId, StabilisationAnalysis>, PersistenceError> {
    let mut statement = connection.prepare(
        "SELECT media_id, source_fingerprint, width, height, frame_value, frame_timescale, path FROM stabilisation_analysis",
    )?;
    let rows = statement.query_map([], |row| {
        Ok((
            row.get::<_, String>(0)?,
            row.get::<_, String>(1)?,
            row.get::<_, u32>(2)?,
            row.get::<_, u32>(3)?,
            row.get::<_, i64>(4)?,
            row.get::<_, u32>(5)?,
            row.get::<_, Vec<u8>>(6)?,
        ))
    })?;
    rows.map(|row| {
        let (id, source_fingerprint, width, height, value, timescale, path) = row?;
        let frame_duration = RationalTime::new(value, timescale)
            .map_err(|error| PersistenceError::Integrity(error.to_string()))?;
        Ok((
            MediaAssetId::from_uuid(parse_uuid("stabilisation_analysis.media_id", &id)?),
            StabilisationAnalysis {
                source_fingerprint,
                width,
                height,
                frame_duration,
                path: unpack(&path)?,
            },
        ))
    })
    .collect()
}

pub(super) fn write(
    transaction: &Transaction<'_>,
    project: &Project,
) -> Result<(), PersistenceError> {
    let mut statement = transaction.prepare(
        "INSERT INTO stabilisation_analysis(media_id, source_fingerprint, width, height, frame_value, frame_timescale, path) VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?7)",
    )?;
    for (id, analysis) in project.stabilisation_analyses() {
        statement.execute(params![
            id.as_uuid().to_string(),
            analysis.source_fingerprint,
            analysis.width,
            analysis.height,
            analysis.frame_duration.value(),
            analysis.frame_duration.timescale(),
            pack(&analysis.path),
        ])?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use prism_commands::{Command, CommandEngine};
    use prism_core::MediaAssetId;
    use prism_project::{Project, StabilisationAnalysis};
    use prism_timeline::RationalTime;
    use rusqlite::Connection;

    #[test]
    fn an_analysis_saves_reopens_and_migrates() -> Result<(), Box<dyn std::error::Error>> {
        let mut project = Project::new("Steady");
        let media = MediaAssetId::new();
        CommandEngine::execute(
            &mut project,
            Command::ImportMedia {
                id: media,
                source_path: "/footage/shaky.mov".into(),
            },
        )?;
        let analysis = StabilisationAnalysis {
            source_fingerprint: "ab12:4096".to_owned(),
            width: 320,
            height: 180,
            frame_duration: RationalTime::new(1001, 30_000)?,
            path: vec![[0.0, 0.0, 0.0], [1.5, -2.25, 0.003], [3.0, -1.0, -0.001]],
        };
        project.set_stabilisation_analysis(media, Some(analysis.clone()));
        let mut connection = Connection::open_in_memory()?;
        crate::save_to_connection(&mut connection, &project)?;
        let reopened = crate::load_from_connection(&connection)?;
        assert_eq!(reopened.stabilisation_analysis(media), Some(&analysis));
        // Forgetting it saves too.
        project.set_stabilisation_analysis(media, None);
        crate::save_to_connection(&mut connection, &project)?;
        assert!(
            crate::load_from_connection(&connection)?
                .stabilisation_analyses()
                .is_empty()
        );
        // A v58 file gains the table and opens with no analyses.
        let mut old = Connection::open_in_memory()?;
        crate::save_to_connection(&mut old, &project)?;
        old.execute_batch("DROP TABLE stabilisation_analysis; PRAGMA user_version = 58;")?;
        let migrated = crate::load_from_connection(&old)?;
        assert!(migrated.stabilisation_analyses().is_empty());
        Ok(())
    }

    #[test]
    fn a_torn_path_is_refused() {
        assert!(super::unpack(&[0; 13]).is_err());
        assert_eq!(
            super::unpack(&super::pack(&[[1.0, 2.0, 3.0]])).ok(),
            Some(vec![[1.0, 2.0, 3.0]])
        );
    }
}
