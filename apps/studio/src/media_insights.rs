//! The media intelligence cache (`docs/QUESTIONS.md`, "Media intelligence
//! search"): what analysis found in each media file, kept on this computer
//! in `media-insights.json` beside the recent-projects list and used again
//! while the file is unchanged.

use prism_media::{INSIGHT_VERSION, MediaInsight};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

const FILE_NAME: &str = "media-insights.json";
/// Files remembered at most; the oldest analyses go first.
const LIMIT: usize = 5_000;
/// Largest cache file read.
const MAX_BYTES: u64 = 64 << 20;

/// One analysed file: its size and change time when analysed, and what was
/// found.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Entry {
    size: u64,
    modified: u64,
    /// Order analysed, to forget the oldest first.
    sequence: u64,
    insight: MediaInsight,
}

/// Analyses by media path.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct InsightCache {
    version: u32,
    entries: BTreeMap<String, Entry>,
}

/// `media-insights.json` in the same folder as the recent-projects list.
pub(crate) fn default_store() -> Option<PathBuf> {
    Some(crate::recent_projects::default_store()?.with_file_name(FILE_NAME))
}

/// (size, change time in seconds) of `path`, when it is a file.
fn stamp(path: &Path) -> Option<(u64, u64)> {
    let metadata = fs::metadata(path).ok().filter(fs::Metadata::is_file)?;
    let modified = metadata
        .modified()
        .ok()?
        .duration_since(UNIX_EPOCH)
        .ok()?
        .as_secs();
    Some((metadata.len(), modified))
}

impl InsightCache {
    /// The saved cache; a missing file is empty, and a file from another
    /// version starts over.
    pub(crate) fn load(store: &Path) -> Result<Self, io::Error> {
        let metadata = match fs::metadata(store) {
            Ok(metadata) => metadata,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Self::default()),
            Err(error) => return Err(error),
        };
        if metadata.len() > MAX_BYTES {
            return Ok(Self::default());
        }
        let cache: Self = serde_json::from_slice(&fs::read(store)?)
            .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))?;
        Ok(if cache.version == INSIGHT_VERSION {
            cache
        } else {
            Self::default()
        })
    }

    /// Writes the cache to `store` atomically.
    pub(crate) fn save(&self, store: &Path) -> Result<(), io::Error> {
        let bytes = serde_json::to_vec(self).map_err(io::Error::other)?;
        crate::metadata_sets::write_atomic(store, &bytes)
    }

    /// What analysis found in `path`, while the file is unchanged.
    pub(crate) fn get(&self, path: &str) -> Option<&MediaInsight> {
        let entry = self.entries.get(path)?;
        let current = stamp(Path::new(path))?;
        (current == (entry.size, entry.modified) && entry.insight.version == INSIGHT_VERSION)
            .then_some(&entry.insight)
    }

    /// Remembers `insight` for `path` as the file is now; ignored when the
    /// file is gone.
    pub(crate) fn insert(&mut self, path: &str, insight: MediaInsight) {
        let Some((size, modified)) = stamp(Path::new(path)) else {
            return;
        };
        self.version = INSIGHT_VERSION;
        let sequence = self
            .entries
            .values()
            .map(|entry| entry.sequence)
            .max()
            .map_or(0, |last| last.saturating_add(1));
        self.entries.insert(
            path.to_owned(),
            Entry {
                size,
                modified,
                sequence,
                insight,
            },
        );
        while self.entries.len() > LIMIT {
            let oldest = self
                .entries
                .iter()
                .min_by_key(|(_, entry)| entry.sequence)
                .map(|(path, _)| path.clone());
            match oldest {
                Some(path) => self.entries.remove(&path),
                None => break,
            };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::InsightCache;
    use prism_media::{INSIGHT_VERSION, MediaInsight};

    type TestResult = Result<(), Box<dyn std::error::Error>>;

    #[test]
    fn insights_round_trip_and_are_forgotten_when_the_file_changes() -> TestResult {
        let folder = std::env::temp_dir().join(format!("prism-insights-{}", std::process::id()));
        std::fs::create_dir_all(&folder)?;
        let media = folder.join("clip.mov");
        std::fs::write(&media, b"one")?;
        let path = media.to_string_lossy().into_owned();
        let insight = MediaInsight {
            version: INSIGHT_VERSION,
            transcript: "harbour".to_owned(),
            ..MediaInsight::default()
        };
        let mut cache = InsightCache::default();
        cache.insert(&path, insight.clone());
        cache.insert("/no/such/file.mov", insight.clone());
        assert_eq!(cache.get(&path), Some(&insight));
        assert_eq!(cache.get("/no/such/file.mov"), None);

        let store = folder.join("media-insights.json");
        cache.save(&store)?;
        let loaded = InsightCache::load(&store)?;
        assert_eq!(loaded, cache);
        assert_eq!(
            InsightCache::load(&folder.join("none.json"))?,
            InsightCache::default()
        );

        std::fs::write(&media, b"changed")?;
        assert_eq!(loaded.get(&path), None, "a changed file is analysed again");
        std::fs::remove_dir_all(&folder)?;
        Ok(())
    }
}
