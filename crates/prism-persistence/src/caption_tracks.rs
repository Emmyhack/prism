//! Storage for caption tracks (schema v51): one row per track of sequences
//! with more than the default track, and a row for each caption of a track
//! that is not active. The track shown with the active one has a row of
//! its own (v52), and so does each track's language (v53) and style (v54,
//! stored with the sequences' styles). Those captions are stored in the `caption` table like
//! the active track's.

use super::{PersistenceError, Project, Transaction, parse_uuid};
use prism_core::{CaptionId, SequenceId};
use prism_project::{Caption, CaptionTrack, CaptionTracks};
use rusqlite::{Connection, params};
use std::collections::BTreeMap;

/// Table definitions shared by fresh databases and the v50 to v51 migration.
pub(super) const TABLES: &str = "CREATE TABLE IF NOT EXISTS caption_track (
     sequence_id TEXT NOT NULL REFERENCES sequence(id) ON DELETE CASCADE,
     position INTEGER NOT NULL CHECK(position >= 0),
     name TEXT NOT NULL,
     active INTEGER NOT NULL CHECK(active IN (0, 1)),
     PRIMARY KEY(sequence_id, position)
 );
 CREATE TABLE IF NOT EXISTS caption_track_member (
     caption_id TEXT PRIMARY KEY REFERENCES caption(id) ON DELETE CASCADE,
     position INTEGER NOT NULL CHECK(position >= 0)
 );";

fn position(index: usize) -> i64 {
    i64::try_from(index).unwrap_or(i64::MAX)
}

/// The track shown with the active one (schema v52).
pub(super) const SHOWN_TABLE: &str = "CREATE TABLE IF NOT EXISTS caption_track_shown (
     sequence_id TEXT PRIMARY KEY REFERENCES sequence(id) ON DELETE CASCADE,
     position INTEGER NOT NULL CHECK(position >= 0)
 );";

/// Each track's language (schema v53).
pub(super) const LANGUAGE_TABLE: &str = "CREATE TABLE IF NOT EXISTS caption_track_language (
     sequence_id TEXT NOT NULL REFERENCES sequence(id) ON DELETE CASCADE,
     position INTEGER NOT NULL CHECK(position >= 0),
     language TEXT NOT NULL,
     PRIMARY KEY(sequence_id, position)
 );";

/// Writes the tracks and the captions of tracks that are not active.
pub(super) fn write(
    transaction: &Transaction<'_>,
    project: &Project,
) -> Result<(), PersistenceError> {
    for (sequence_id, tracks) in project.all_caption_tracks() {
        if let Some(shown) = tracks.shown_with {
            transaction.execute(
                "INSERT INTO caption_track_shown(sequence_id, position) VALUES(?1, ?2)",
                params![sequence_id.as_uuid().to_string(), position(shown)],
            )?;
        }
        for (index, track) in tracks.tracks.iter().enumerate() {
            transaction.execute(
                "INSERT INTO caption_track(sequence_id, position, name, active)
                 VALUES(?1, ?2, ?3, ?4)",
                params![
                    sequence_id.as_uuid().to_string(),
                    position(index),
                    track.name,
                    i64::from(index == tracks.active),
                ],
            )?;
            if let Some(language) = &track.language {
                transaction.execute(
                    "INSERT INTO caption_track_language(sequence_id, position, language)
                     VALUES(?1, ?2, ?3)",
                    params![sequence_id.as_uuid().to_string(), position(index), language],
                )?;
            }
            for caption in &track.captions {
                super::captions::write_caption(transaction, *sequence_id, caption)?;
                transaction.execute(
                    "INSERT INTO caption_track_member(caption_id, position) VALUES(?1, ?2)",
                    params![caption.id.as_uuid().to_string(), position(index)],
                )?;
            }
        }
    }
    Ok(())
}

/// The sequences' (active tracks') captions and every sequence's tracks.
type SplitCaptions = (
    BTreeMap<SequenceId, Vec<Caption>>,
    BTreeMap<SequenceId, CaptionTracks>,
);

/// Splits the stored captions into the active tracks' (returned as the
/// sequences' captions) and the tracks' own. Project validation checks the
/// result.
pub(super) fn read(
    connection: &Connection,
    mut captions: BTreeMap<SequenceId, Vec<Caption>>,
) -> Result<SplitCaptions, PersistenceError> {
    let mut tracks: BTreeMap<SequenceId, CaptionTracks> = BTreeMap::new();
    let mut statement = connection.prepare(
        "SELECT sequence_id, name, active FROM caption_track ORDER BY sequence_id, position",
    )?;
    let rows = statement.query_map([], |row| {
        Ok((
            row.get::<_, String>(0)?,
            row.get::<_, String>(1)?,
            row.get::<_, bool>(2)?,
        ))
    })?;
    for row in rows {
        let (raw_sequence, name, active) = row?;
        let sequence_id =
            SequenceId::from_uuid(parse_uuid("caption_track.sequence_id", &raw_sequence)?);
        let entry = tracks.entry(sequence_id).or_insert(CaptionTracks {
            tracks: Vec::new(),
            active: 0,
            shown_with: None,
        });
        if active {
            entry.active = entry.tracks.len();
        }
        entry.tracks.push(CaptionTrack {
            name,
            language: None,
            style: None,
            captions: Vec::new(),
        });
    }
    read_languages(connection, &mut tracks)?;
    for (sequence_id, index, style) in super::caption_styles::read_track_styles(connection)? {
        let track = usize::try_from(index)
            .ok()
            .and_then(|index| tracks.get_mut(&sequence_id)?.tracks.get_mut(index))
            .ok_or(PersistenceError::InvalidInteger {
                field: "caption_track_style.position",
                value: index,
            })?;
        track.style = Some(style);
    }
    let mut statement =
        connection.prepare("SELECT sequence_id, position FROM caption_track_shown")?;
    let rows = statement.query_map([], |row| {
        Ok((row.get::<_, String>(0)?, row.get::<_, i64>(1)?))
    })?;
    for row in rows {
        let (raw_sequence, shown) = row?;
        let sequence_id = SequenceId::from_uuid(parse_uuid(
            "caption_track_shown.sequence_id",
            &raw_sequence,
        )?);
        let shown = usize::try_from(shown).map_err(|_| PersistenceError::InvalidInteger {
            field: "caption_track_shown.position",
            value: shown,
        })?;
        if let Some(entry) = tracks.get_mut(&sequence_id) {
            entry.shown_with = Some(shown);
        }
    }
    let mut members: BTreeMap<CaptionId, usize> = BTreeMap::new();
    let mut statement =
        connection.prepare("SELECT caption_id, position FROM caption_track_member")?;
    let rows = statement.query_map([], |row| {
        Ok((row.get::<_, String>(0)?, row.get::<_, i64>(1)?))
    })?;
    for row in rows {
        let (raw_id, index) = row?;
        let id = CaptionId::from_uuid(parse_uuid("caption_track_member.caption_id", &raw_id)?);
        let index = usize::try_from(index).map_err(|_| PersistenceError::InvalidInteger {
            field: "caption_track_member.position",
            value: index,
        })?;
        members.insert(id, index);
    }
    for (sequence_id, list) in &mut captions {
        let (others, active): (Vec<Caption>, Vec<Caption>) = std::mem::take(list)
            .into_iter()
            .partition(|caption| members.contains_key(&caption.id));
        *list = active;
        for caption in others {
            let track = members
                .get(&caption.id)
                .and_then(|index| tracks.get_mut(sequence_id)?.tracks.get_mut(*index))
                .ok_or(PersistenceError::InvalidEnum {
                    field: "caption_track_member.position",
                    value: "a track the sequence does not have".to_owned(),
                })?;
            track.captions.push(caption);
        }
    }
    captions.retain(|_, list| !list.is_empty());
    Ok((captions, tracks))
}

fn read_languages(
    connection: &Connection,
    tracks: &mut BTreeMap<SequenceId, CaptionTracks>,
) -> Result<(), PersistenceError> {
    let mut statement =
        connection.prepare("SELECT sequence_id, position, language FROM caption_track_language")?;
    let rows = statement.query_map([], |row| {
        Ok((
            row.get::<_, String>(0)?,
            row.get::<_, i64>(1)?,
            row.get::<_, String>(2)?,
        ))
    })?;
    for row in rows {
        let (raw_sequence, index, language) = row?;
        let sequence_id = SequenceId::from_uuid(parse_uuid(
            "caption_track_language.sequence_id",
            &raw_sequence,
        )?);
        let track = usize::try_from(index)
            .ok()
            .and_then(|index| tracks.get_mut(&sequence_id)?.tracks.get_mut(index))
            .ok_or(PersistenceError::InvalidInteger {
                field: "caption_track_language.position",
                value: index,
            })?;
        track.language = Some(language);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use crate::{load_from_connection, save_to_connection};
    use prism_core::CaptionId;
    use prism_project::{Caption, Project, Sequence};
    use prism_timeline::RationalTime;
    use rusqlite::Connection;

    fn caption(start: i64, text: &str) -> Caption {
        Caption {
            id: CaptionId::new(),
            start: RationalTime::from_integer(start),
            duration: RationalTime::from_integer(1),
            text: text.to_owned(),
            words: Vec::new(),
            style: None,
            speaker: None,
        }
    }

    #[test]
    fn caption_tracks_round_trip_and_v50_projects_open_with_one()
    -> Result<(), Box<dyn std::error::Error>> {
        let mut project = Project::new("Tracks");
        let sequence_id = prism_core::SequenceId::new();
        project.sequences.insert(
            sequence_id,
            Sequence {
                id: sequence_id,
                name: "Main".to_owned(),
                tracks: Vec::new(),
                markers: Vec::new(),
                titles: Vec::new(),
                transitions: Vec::new(),
            },
        );
        project.set_captions(sequence_id, vec![caption(0, "Hello"), caption(2, "Bye")]);
        project.add_caption_track(sequence_id, "Deutsch")?;
        project.set_captions(sequence_id, vec![caption(0, "Hallo")]);
        project.add_caption_track(sequence_id, "Empty")?;
        project.select_caption_track(sequence_id, 1)?;
        project.show_caption_track_with(sequence_id, Some(0))?;
        project.set_caption_track_language(sequence_id, 1, Some("deu"))?;
        project.set_caption_track_style(
            sequence_id,
            0,
            Some(prism_project::CaptionStyle::PRESETS[2].1),
        )?;

        let mut connection = Connection::open_in_memory()?;
        save_to_connection(&mut connection, &project)?;
        let loaded = load_from_connection(&connection)?;
        assert_eq!(
            loaded.caption_tracks(sequence_id),
            project.caption_tracks(sequence_id)
        );
        assert_eq!(loaded.captions(sequence_id)[0].text, "Hallo");
        assert_eq!(loaded.caption_track_shown_with(sequence_id), Some(0));
        assert_eq!(
            loaded.caption_tracks(sequence_id).tracks[1]
                .language
                .as_deref(),
            Some("deu")
        );

        // A v53 database has no track styles: every track uses the
        // sequence's.
        let mut connection = Connection::open_in_memory()?;
        save_to_connection(&mut connection, &project)?;
        connection.execute_batch("DROP TABLE caption_track_style; PRAGMA user_version = 53;")?;
        let migrated = load_from_connection(&connection)?;
        assert_eq!(migrated.caption_track_style(sequence_id, 0), None);
        assert_eq!(
            migrated.caption_tracks(sequence_id).tracks[1]
                .language
                .as_deref(),
            Some("deu")
        );

        // A v52 database has no languages: none is set.
        let mut connection = Connection::open_in_memory()?;
        save_to_connection(&mut connection, &project)?;
        connection.execute_batch(
            "DROP TABLE caption_track_style; DROP TABLE caption_track_language; PRAGMA user_version = 52;",
        )?;
        let migrated = load_from_connection(&connection)?;
        assert!(
            migrated
                .caption_tracks(sequence_id)
                .tracks
                .iter()
                .all(|track| track.language.is_none())
        );

        // A v51 database has no shown track: none is shown with the active.
        let mut connection = Connection::open_in_memory()?;
        save_to_connection(&mut connection, &project)?;
        connection.execute_batch("DROP TABLE caption_track_style; DROP TABLE caption_track_language; DROP TABLE caption_track_shown; PRAGMA user_version = 51;")?;
        let migrated = load_from_connection(&connection)?;
        assert_eq!(migrated.caption_track_shown_with(sequence_id), None);
        assert_eq!(migrated.caption_track_names(sequence_id).1, 1);

        // A v50 database has no track tables: one default track.
        let mut connection = Connection::open_in_memory()?;
        let mut single = project.clone();
        single.remove_caption_track(sequence_id, 2)?;
        single.remove_caption_track(sequence_id, 1)?;
        single.rename_caption_track(sequence_id, 0, prism_project::DEFAULT_CAPTION_TRACK)?;
        single.set_caption_track_language(sequence_id, 0, None)?;
        single.set_caption_track_style(sequence_id, 0, None)?;
        save_to_connection(&mut connection, &single)?;
        connection.execute_batch(
            "DROP TABLE caption_track_style; DROP TABLE caption_track_language; DROP TABLE caption_track_shown; DROP TABLE caption_track_member; DROP TABLE caption_track; PRAGMA user_version = 50;",
        )?;
        let migrated = load_from_connection(&connection)?;
        assert_eq!(
            migrated.caption_track_names(sequence_id),
            (vec!["Captions".to_owned()], 0)
        );
        assert_eq!(migrated.captions(sequence_id).len(), 2);
        Ok(())
    }
}
