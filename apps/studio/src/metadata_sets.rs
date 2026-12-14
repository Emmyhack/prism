//! Your own metadata sets (`docs/QUESTIONS.md`, "Metadata sets"): named
//! lists of Metadata panel fields, kept in `metadata-sets.json` beside the
//! recent-projects list so they are offered in every project. A set shows
//! only its fields, in the order the panel lists them.

use serde::{Deserialize, Serialize};
use std::{
    fs,
    io::{self, Write},
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

/// How many sets are kept.
pub(crate) const LIMIT: usize = 20;
/// How many fields one set may name.
pub(crate) const FIELD_LIMIT: usize = 64;

/// The sets Studio always offers; your own sets may not reuse their names.
pub(crate) const BUILT_IN: [&str; 4] = ["All", "Camera", "XMP", "Logging"];

const FILE_NAME: &str = "metadata-sets.json";

/// One named set of Metadata panel fields.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct MetadataSet {
    pub name: String,
    /// Field labels as the Metadata panel shows them, such as "Codec",
    /// "Scene" or a custom schema field such as "client:shot".
    pub fields: Vec<String>,
}

impl MetadataSet {
    /// Whether the name is free and every field is a plausible label.
    pub(crate) fn is_valid(&self) -> bool {
        let name = self.name.trim();
        !name.is_empty()
            && name.chars().count() <= 40
            && !BUILT_IN
                .iter()
                .any(|built_in| built_in.eq_ignore_ascii_case(name))
            && !self.fields.is_empty()
            && self.fields.len() <= FIELD_LIMIT
            && self.fields.iter().all(|field| {
                !field.trim().is_empty() && field.chars().count() <= 80 && !field.contains('\0')
            })
    }

    /// Whether the panel row labelled `label` belongs to this set.
    pub(crate) fn shows(&self, label: &str) -> bool {
        self.fields.iter().any(|field| field == label)
    }
}

#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct StoredList {
    version: u32,
    sets: Vec<MetadataSet>,
}

/// `metadata-sets.json` in the same folder as the recent-projects list.
pub(crate) fn default_store() -> Option<PathBuf> {
    Some(crate::recent_projects::default_store()?.with_file_name(FILE_NAME))
}

fn invalid(message: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message.to_owned())
}

/// The saved sets; a missing file is an empty list and invalid sets are
/// skipped.
pub(crate) fn load(store: &Path) -> Result<Vec<MetadataSet>, io::Error> {
    let metadata = match fs::metadata(store) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(error),
    };
    if metadata.len() > 262_144 {
        return Err(invalid("The metadata sets file is too large"));
    }
    let list: StoredList = serde_json::from_slice(&fs::read(store)?)
        .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))?;
    if list.version != 1 {
        return Err(invalid("The metadata sets file is from a newer Prism"));
    }
    Ok(list
        .sets
        .into_iter()
        .filter(MetadataSet::is_valid)
        .take(LIMIT)
        .collect())
}

/// Writes `sets` to `store` atomically.
pub(crate) fn save(store: &Path, sets: &[MetadataSet]) -> Result<(), io::Error> {
    let list = StoredList {
        version: 1,
        sets: sets.to_vec(),
    };
    let bytes = serde_json::to_vec_pretty(&list).map_err(io::Error::other)?;
    write_atomic(store, &bytes)
}

/// Writes `bytes` to `store` through a temporary file, so readers see the
/// old or the new contents, never part of either.
pub(crate) fn write_atomic(store: &Path, bytes: &[u8]) -> Result<(), io::Error> {
    if let Some(folder) = store.parent() {
        fs::create_dir_all(folder)?;
    }
    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(io::Error::other)?
        .as_nanos();
    let temporary = store.with_extension(format!("{}-{nonce}.tmp", std::process::id()));
    let result = (|| {
        let mut file = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&temporary)?;
        file.write_all(bytes)?;
        file.sync_all()?;
        drop(file);
        fs::rename(&temporary, store)
    })();
    if result.is_err() {
        let _ = fs::remove_file(&temporary);
    }
    result
}

/// `sets` with `set` added, replacing one of the same name (ignoring case)
/// in place; refused when the set is invalid or the list is full.
pub(crate) fn with_saved(
    mut sets: Vec<MetadataSet>,
    set: MetadataSet,
) -> Result<Vec<MetadataSet>, String> {
    if !set.is_valid() {
        return Err(
            "Name the set (not All, Camera, XMP or Logging) and choose at least one field"
                .to_owned(),
        );
    }
    if let Some(existing) = sets
        .iter_mut()
        .find(|saved| saved.name.eq_ignore_ascii_case(set.name.trim()))
    {
        *existing = set;
        return Ok(sets);
    }
    if sets.len() >= LIMIT {
        return Err(format!(
            "You can keep up to {LIMIT} metadata sets; delete one first"
        ));
    }
    sets.push(set);
    Ok(sets)
}

/// `sets` without the set named `name` (ignoring case).
pub(crate) fn without(mut sets: Vec<MetadataSet>, name: &str) -> Vec<MetadataSet> {
    sets.retain(|set| !set.name.eq_ignore_ascii_case(name));
    sets
}

#[cfg(test)]
mod tests {
    use super::{LIMIT, MetadataSet, load, save, with_saved, without};

    fn set(name: &str, fields: &[&str]) -> MetadataSet {
        MetadataSet {
            name: name.to_owned(),
            fields: fields.iter().map(|field| (*field).to_owned()).collect(),
        }
    }

    #[test]
    fn sets_round_trip_replace_by_name_and_refuse_invalid_ones()
    -> Result<(), Box<dyn std::error::Error>> {
        let folder =
            std::env::temp_dir().join(format!("prism-metadata-sets-{}", std::process::id()));
        let store = folder.join("metadata-sets.json");
        assert!(load(&store)?.is_empty(), "a missing file is no sets");
        let sets = with_saved(Vec::new(), set("Dailies", &["Codec", "Scene", "Take"]))?;
        let sets = with_saved(sets, set("dailies", &["Frame size"]))?;
        assert_eq!(
            sets,
            [set("dailies", &["Frame size"])],
            "same name replaces"
        );
        let sets = with_saved(sets, set("Delivery", &["Container", "client:shot"]))?;
        save(&store, &sets)?;
        assert_eq!(load(&store)?, sets);
        assert!(sets[1].shows("client:shot") && !sets[1].shows("Codec"));
        assert_eq!(without(sets.clone(), "DAILIES"), [sets[1].clone()]);

        for bad in [
            set("XMP", &["Codec"]),
            set(" ", &["Codec"]),
            set("Empty", &[]),
        ] {
            assert!(with_saved(Vec::new(), bad).is_err());
        }
        let full = (0..LIMIT)
            .map(|index| set(&format!("Set {index}"), &["Codec"]))
            .collect::<Vec<_>>();
        assert!(with_saved(full, set("One more", &["Codec"])).is_err());
        std::fs::write(&store, br#"{"version":2,"sets":[]}"#)?;
        assert!(load(&store).is_err(), "newer files are refused");
        std::fs::remove_dir_all(&folder)?;
        Ok(())
    }
}
