//! Playback › Audio Scrubbing (`docs/QUESTIONS.md`, "Audio scrubbing
//! (#591)"): on by default. Kept in `playback.json` beside the
//! recent-projects list, so it holds for every project.

use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[derive(Serialize, Deserialize)]
struct Stored {
    version: u32,
    audio_scrubbing: bool,
}

/// `playback.json` in the same folder as the recent-projects list; none in
/// tests, which leave the real setting alone.
pub(crate) fn default_store() -> Option<PathBuf> {
    if cfg!(test) {
        return None;
    }
    Some(crate::recent_projects::default_store()?.with_file_name("playback.json"))
}

/// Whether audio scrubbing is on; on when nothing readable is saved.
pub(crate) fn load(store: Option<&Path>) -> bool {
    store
        .and_then(|store| std::fs::read(store).ok())
        .and_then(|bytes| serde_json::from_slice::<Stored>(&bytes).ok())
        .filter(|stored| stored.version == 1)
        .is_none_or(|stored| stored.audio_scrubbing)
}

/// Saves the choice for later sessions.
///
/// # Errors
///
/// Returns the file system's error when the file cannot be written.
pub(crate) fn save(store: &Path, audio_scrubbing: bool) -> std::io::Result<()> {
    if let Some(folder) = store.parent() {
        std::fs::create_dir_all(folder)?;
    }
    let stored = Stored {
        version: 1,
        audio_scrubbing,
    };
    let bytes = serde_json::to_vec_pretty(&stored).map_err(std::io::Error::other)?;
    std::fs::write(store, bytes)
}

#[cfg(test)]
mod tests {
    use super::{load, save};

    #[test]
    fn the_choice_saves_and_loads_and_defaults_to_on() -> Result<(), Box<dyn std::error::Error>> {
        let folder =
            std::env::temp_dir().join(format!("prism-playback-setting-{}", std::process::id()));
        let store = folder.join("prefs").join("playback.json");
        assert!(load(Some(&store)), "nothing saved is on");
        assert!(load(None));
        save(&store, false)?;
        assert!(!load(Some(&store)));
        save(&store, true)?;
        assert!(load(Some(&store)));
        std::fs::write(&store, b"not json")?;
        assert!(load(Some(&store)), "an unreadable file is on");
        std::fs::remove_dir_all(&folder)?;
        Ok(())
    }
}
