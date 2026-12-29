//! Your guide sets (`docs/QUESTIONS.md`, "Custom guides (#712)"): named
//! sets of Program monitor guides, kept in `guide-sets.json` beside the
//! recent-projects list so they are offered in every project.

use crate::view_preferences::Guide;
use serde::{Deserialize, Serialize};
use std::{
    fs, io,
    path::{Path, PathBuf},
};

/// How many sets are kept.
pub(crate) const LIMIT: usize = 20;

const FILE_NAME: &str = "guide-sets.json";

/// One named set of guides.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct GuideSet {
    pub name: String,
    pub guides: Vec<Guide>,
}

impl GuideSet {
    pub(crate) fn is_valid(&self) -> bool {
        !self.name.trim().is_empty()
            && self.name.chars().count() <= 40
            && !self.guides.is_empty()
            && self.guides.len() <= Guide::LIMIT
            && self.guides.iter().all(|guide| guide.valid())
    }
}

#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct StoredList {
    version: u32,
    sets: Vec<GuideSet>,
}

/// `guide-sets.json` in the same folder as the recent-projects list.
pub(crate) fn default_store() -> Option<PathBuf> {
    Some(crate::recent_projects::default_store()?.with_file_name(FILE_NAME))
}

fn invalid(message: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message.to_owned())
}

/// The saved sets; a missing file is none, and invalid sets are skipped.
pub(crate) fn load(store: &Path) -> Result<Vec<GuideSet>, io::Error> {
    let metadata = match fs::metadata(store) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(error),
    };
    if metadata.len() > 262_144 {
        return Err(invalid("The guide sets file is too large"));
    }
    let list: StoredList = serde_json::from_slice(&fs::read(store)?)
        .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))?;
    if list.version != 1 {
        return Err(invalid("The guide sets file is from a newer Prism"));
    }
    Ok(list
        .sets
        .into_iter()
        .filter(GuideSet::is_valid)
        .take(LIMIT)
        .collect())
}

/// Writes `sets` to `store` atomically.
pub(crate) fn save(store: &Path, sets: &[GuideSet]) -> Result<(), io::Error> {
    let list = StoredList {
        version: 1,
        sets: sets.to_vec(),
    };
    let bytes = serde_json::to_vec_pretty(&list).map_err(io::Error::other)?;
    crate::metadata_sets::write_atomic(store, &bytes)
}

/// `sets` with `set` added, replacing one of the same name (ignoring case)
/// in place; refused when the list is full or the set is not valid.
pub(crate) fn with_saved(mut sets: Vec<GuideSet>, set: GuideSet) -> Result<Vec<GuideSet>, String> {
    if set.guides.is_empty() {
        return Err("Add a guide first".to_owned());
    }
    if !set.is_valid() {
        return Err("Name the guide set (up to 40 characters)".to_owned());
    }
    if let Some(existing) = sets
        .iter_mut()
        .find(|saved| saved.name.eq_ignore_ascii_case(&set.name))
    {
        *existing = set;
        return Ok(sets);
    }
    if sets.len() >= LIMIT {
        return Err(format!(
            "You can keep up to {LIMIT} guide sets; delete one first"
        ));
    }
    sets.push(set);
    Ok(sets)
}

#[cfg(test)]
mod tests {
    use super::{GuideSet, LIMIT, load, save, with_saved};
    use crate::view_preferences::Guide;

    fn set(name: &str) -> GuideSet {
        GuideSet {
            name: name.to_owned(),
            guides: vec![
                Guide {
                    vertical: true,
                    at: 0.5,
                },
                Guide {
                    vertical: false,
                    at: 0.25,
                },
            ],
        }
    }

    #[test]
    fn guide_sets_round_trip_replace_by_name_and_stop_at_the_limit()
    -> Result<(), Box<dyn std::error::Error>> {
        let folder = std::env::temp_dir().join(format!("prism-guide-sets-{}", std::process::id()));
        let store = folder.join("guide-sets.json");
        assert!(load(&store)?.is_empty(), "a missing file is none");
        let sets = with_saved(Vec::new(), set("Thirds"))?;
        let mut replaced = set("thirds");
        replaced.guides.pop();
        let sets = with_saved(sets, replaced)?;
        assert_eq!(sets.len(), 1, "same name, any case, replaces");
        assert_eq!(sets[0].guides.len(), 1);
        save(&store, &sets)?;
        assert_eq!(load(&store)?, sets);
        let empty = GuideSet {
            name: "Empty".to_owned(),
            guides: Vec::new(),
        };
        assert!(with_saved(Vec::new(), empty).is_err());
        assert!(with_saved(Vec::new(), set("  ")).is_err());
        let full: Vec<GuideSet> = (0..LIMIT)
            .map(|index| set(&format!("Set {index}")))
            .collect();
        assert!(with_saved(full, set("One more")).is_err());
        std::fs::remove_dir_all(&folder)?;
        Ok(())
    }
}
