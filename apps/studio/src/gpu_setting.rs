//! View › GPU Rendering (`docs/QUESTIONS.md`, "GPU rendering (#509)"): on
//! by default. When on and the machine has a GPU, Program playback stacks
//! every visible track on the GPU. The choice is kept in `gpu.json` beside
//! the recent-projects list.

use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[derive(Serialize, Deserialize)]
struct Stored {
    version: u32,
    gpu_rendering: bool,
}

/// `gpu.json` in the same folder as the recent-projects list; none in
/// tests, which leave the real setting alone.
pub(crate) fn default_store() -> Option<PathBuf> {
    if cfg!(test) {
        return None;
    }
    Some(crate::recent_projects::default_store()?.with_file_name("gpu.json"))
}

/// The saved choice; on when nothing readable is saved.
pub(crate) fn load(store: Option<&Path>) -> bool {
    store
        .and_then(|store| std::fs::read(store).ok())
        .and_then(|bytes| serde_json::from_slice::<Stored>(&bytes).ok())
        .is_none_or(|stored| stored.version != 1 || stored.gpu_rendering)
}

/// Saves the choice for later sessions.
///
/// # Errors
///
/// Returns the file system's error when the file cannot be written.
pub(crate) fn save(store: &Path, on: bool) -> std::io::Result<()> {
    if let Some(folder) = store.parent() {
        std::fs::create_dir_all(folder)?;
    }
    let stored = Stored {
        version: 1,
        gpu_rendering: on,
    };
    let bytes = serde_json::to_vec_pretty(&stored).map_err(std::io::Error::other)?;
    std::fs::write(store, bytes)
}

#[cfg(test)]
mod tests {
    use super::{load, save};

    #[test]
    fn the_choice_saves_and_loads_and_defaults_to_on() -> Result<(), Box<dyn std::error::Error>> {
        let folder = std::env::temp_dir().join(format!("prism-gpu-setting-{}", std::process::id()));
        let store = folder.join("prefs").join("gpu.json");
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
