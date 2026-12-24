//! High contrast (`docs/QUESTIONS.md`, "Accessibility").
//!
//! Studio's palette stays violet on graphite either way. High contrast
//! brightens secondary text, faint text, borders and dividers so each meets
//! WCAG AA against every surface it sits on: 4.5:1 for text, 3:1 for the
//! lines around controls. The choice is kept in `contrast.json` beside the
//! recent-projects list.

use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
#[cfg(not(test))]
use std::sync::atomic::{AtomicBool, Ordering};

// One setting for the whole app; in tests, one per thread, so a test that
// turns it on does not change the colours tests beside it read.
#[cfg(not(test))]
static HIGH: AtomicBool = AtomicBool::new(false);
#[cfg(test)]
thread_local! {
    static HIGH: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Whether the interface is drawn in high contrast.
pub(crate) fn high_contrast() -> bool {
    #[cfg(not(test))]
    return HIGH.load(Ordering::Relaxed);
    #[cfg(test)]
    HIGH.with(std::cell::Cell::get)
}

/// Draws the interface in high contrast, or not, from the next frame on.
pub(crate) fn set_high_contrast(high: bool) {
    #[cfg(not(test))]
    HIGH.store(high, Ordering::Relaxed);
    #[cfg(test)]
    HIGH.with(|current| current.set(high));
}

#[derive(Serialize, Deserialize)]
struct Stored {
    version: u32,
    high_contrast: bool,
}

/// `contrast.json` in the same folder as the recent-projects list.
pub(crate) fn default_store() -> Option<PathBuf> {
    Some(crate::recent_projects::default_store()?.with_file_name("contrast.json"))
}

/// The saved choice; off when nothing readable is saved.
pub(crate) fn load(store: Option<&Path>) -> bool {
    store
        .and_then(|store| std::fs::read(store).ok())
        .and_then(|bytes| serde_json::from_slice::<Stored>(&bytes).ok())
        .is_some_and(|stored| stored.version == 1 && stored.high_contrast)
}

/// Saves the choice for later sessions.
///
/// # Errors
///
/// Returns the file system's error when the file cannot be written.
pub(crate) fn save(store: &Path, high: bool) -> std::io::Result<()> {
    if let Some(folder) = store.parent() {
        std::fs::create_dir_all(folder)?;
    }
    let stored = Stored {
        version: 1,
        high_contrast: high,
    };
    let bytes = serde_json::to_vec_pretty(&stored).map_err(std::io::Error::other)?;
    std::fs::write(store, bytes)
}

#[cfg(test)]
mod tests {
    use super::{high_contrast, load, save, set_high_contrast};

    #[test]
    fn the_choice_saves_and_loads_and_defaults_to_off() -> Result<(), Box<dyn std::error::Error>> {
        let folder = std::env::temp_dir().join(format!("prism-contrast-{}", std::process::id()));
        let store = folder.join("prefs").join("contrast.json");
        assert!(!load(Some(&store)), "nothing saved is off");
        assert!(!load(None));
        save(&store, true)?;
        assert!(load(Some(&store)));
        save(&store, false)?;
        assert!(!load(Some(&store)));
        std::fs::write(&store, b"not json")?;
        assert!(!load(Some(&store)), "an unreadable file is off");
        assert!(!high_contrast());
        set_high_contrast(true);
        assert!(high_contrast());
        set_high_contrast(false);
        std::fs::remove_dir_all(&folder)?;
        Ok(())
    }
}
