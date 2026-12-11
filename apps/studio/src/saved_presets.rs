//! Your own effect presets in the Effects browser (`docs/QUESTIONS.md`,
//! "Effect presets"): the preset files you saved or applied, remembered in
//! `effect-presets.json` beside the recent-projects list, newest first, so
//! they are offered in every project. The presets stay files where you put
//! them; the list only points at them.

use serde::{Deserialize, Serialize};
use std::{
    fs,
    io::{self, Write},
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

/// How many presets are remembered.
pub(crate) const LIMIT: usize = 20;

const FILE_NAME: &str = "effect-presets.json";

/// One remembered preset file.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct SavedPreset {
    /// Shown in the browser: the file's name without its extension.
    pub name: String,
    /// Where the file is.
    pub path: String,
    /// Whether it holds audio effects (else video).
    pub audio: bool,
}

impl SavedPreset {
    /// The entry for the preset file at `path`.
    pub(crate) fn new(path: &Path, audio: bool) -> Self {
        let file = path
            .file_name()
            .map_or_else(String::new, |name| name.to_string_lossy().into_owned());
        let name = [".prism-effects.json", ".json"]
            .iter()
            .find_map(|suffix| file.strip_suffix(suffix))
            .unwrap_or(&file)
            .to_owned();
        Self {
            name: if name.trim().is_empty() {
                "Preset".to_owned()
            } else {
                name
            },
            path: path.to_string_lossy().into_owned(),
            audio,
        }
    }

    fn is_valid(&self) -> bool {
        !self.name.trim().is_empty()
            && self.name.chars().count() <= 120
            && !self.path.trim().is_empty()
            && !self.path.contains('\0')
    }
}

#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct StoredList {
    version: u32,
    presets: Vec<SavedPreset>,
}

/// `effect-presets.json` in the same folder as the recent-projects list.
pub(crate) fn default_store() -> Option<PathBuf> {
    Some(crate::recent_projects::default_store()?.with_file_name(FILE_NAME))
}

fn invalid(message: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message.to_owned())
}

/// The remembered presets; a missing file is an empty list and invalid
/// entries are skipped.
pub(crate) fn load(store: &Path) -> Result<Vec<SavedPreset>, io::Error> {
    let metadata = match fs::metadata(store) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(error),
    };
    if metadata.len() > 262_144 {
        return Err(invalid("The saved presets list is too large"));
    }
    let list: StoredList = serde_json::from_slice(&fs::read(store)?)
        .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))?;
    if list.version != 1 {
        return Err(invalid("The saved presets list is from a newer Prism"));
    }
    Ok(list
        .presets
        .into_iter()
        .filter(SavedPreset::is_valid)
        .take(LIMIT)
        .collect())
}

/// Writes `presets` to `store` atomically.
pub(crate) fn save(store: &Path, presets: &[SavedPreset]) -> Result<(), io::Error> {
    let list = StoredList {
        version: 1,
        presets: presets.to_vec(),
    };
    let bytes = serde_json::to_vec_pretty(&list).map_err(io::Error::other)?;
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
        file.write_all(&bytes)?;
        file.sync_all()?;
        drop(file);
        fs::rename(&temporary, store)
    })();
    if result.is_err() {
        let _ = fs::remove_file(&temporary);
    }
    result
}

/// `presets` with `preset` first: one already listed for the same file
/// moves up, and the oldest falls off past [`LIMIT`].
pub(crate) fn remembered(mut presets: Vec<SavedPreset>, preset: SavedPreset) -> Vec<SavedPreset> {
    presets.retain(|each| each.path != preset.path);
    presets.insert(0, preset);
    presets.truncate(LIMIT);
    presets
}

#[cfg(test)]
mod tests {
    use super::{LIMIT, SavedPreset, load, remembered, save};
    use std::path::Path;

    #[test]
    fn presets_are_named_remembered_newest_first_and_stored()
    -> Result<(), Box<dyn std::error::Error>> {
        let preset = |path: &str| SavedPreset::new(Path::new(path), false);
        assert_eq!(
            preset("/looks/Warm film.prism-effects.json").name,
            "Warm film"
        );
        assert_eq!(preset("/looks/Cool.json").name, "Cool");
        assert_eq!(preset("/looks/Plain").name, "Plain");
        let list = remembered(Vec::new(), preset("/a.json"));
        let list = remembered(list, preset("/b.json"));
        let list = remembered(list, preset("/a.json"));
        assert_eq!(
            list.iter()
                .map(|each| each.name.as_str())
                .collect::<Vec<_>>(),
            ["a", "b"],
            "applying again moves it up, once"
        );
        let full = (0..LIMIT + 3).fold(Vec::new(), |list, index| {
            remembered(list, preset(&format!("/p{index}.json")))
        });
        assert_eq!(full.len(), LIMIT);
        assert_eq!(full[0].name, format!("p{}", LIMIT + 2));
        let folder = std::env::temp_dir().join(format!("prism-presets-{}", std::process::id()));
        let store = folder.join("effect-presets.json");
        assert!(load(&store)?.is_empty(), "no file yet");
        save(&store, &list)?;
        assert_eq!(load(&store)?, list);
        std::fs::write(&store, br#"{"version":2,"presets":[]}"#)?;
        assert!(load(&store).is_err(), "a newer file is not read");
        std::fs::remove_dir_all(folder)?;
        Ok(())
    }
}
