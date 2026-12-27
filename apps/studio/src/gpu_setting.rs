//! View › GPU Rendering (`docs/QUESTIONS.md`, "GPU rendering (#509)") and
//! Export › Render on GPU (#554): both on by default. When on and the
//! machine has a GPU, Program playback stacks every visible track on the
//! GPU, and exports composite on it. View › Hardware Decoding (#582) is
//! off by default; on, video decodes on the platform's hardware decoder.
//! The choices are kept in `gpu.json` beside the recent-projects list.

use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[derive(Serialize, Deserialize)]
struct Stored {
    version: u32,
    gpu_rendering: bool,
    /// Missing from files written before #554: on.
    #[serde(default = "on")]
    export_on_gpu: bool,
    /// Missing from files written before #582: off.
    #[serde(default)]
    hardware_decode: bool,
}

const fn on() -> bool {
    true
}

/// The saved GPU choices.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct GpuSettings {
    /// View › GPU Rendering: Program playback on the GPU.
    pub(crate) playback: bool,
    /// Export › Render on GPU.
    pub(crate) export: bool,
    /// View › Hardware Decoding (`docs/QUESTIONS.md`, "Hardware decoding").
    pub(crate) hardware_decode: bool,
}

impl Default for GpuSettings {
    fn default() -> Self {
        Self {
            playback: true,
            export: true,
            hardware_decode: false,
        }
    }
}

/// `gpu.json` in the same folder as the recent-projects list; none in
/// tests, which leave the real setting alone.
pub(crate) fn default_store() -> Option<PathBuf> {
    if cfg!(test) {
        return None;
    }
    Some(crate::recent_projects::default_store()?.with_file_name("gpu.json"))
}

/// The saved choices; both GPU choices on and hardware decoding off when
/// nothing readable is saved.
pub(crate) fn load(store: Option<&Path>) -> GpuSettings {
    store
        .and_then(|store| std::fs::read(store).ok())
        .and_then(|bytes| serde_json::from_slice::<Stored>(&bytes).ok())
        .filter(|stored| stored.version == 1)
        .map_or_else(GpuSettings::default, |stored| GpuSettings {
            playback: stored.gpu_rendering,
            export: stored.export_on_gpu,
            hardware_decode: stored.hardware_decode,
        })
}

/// Saves the choices for later sessions.
///
/// # Errors
///
/// Returns the file system's error when the file cannot be written.
pub(crate) fn save(store: &Path, settings: GpuSettings) -> std::io::Result<()> {
    if let Some(folder) = store.parent() {
        std::fs::create_dir_all(folder)?;
    }
    let stored = Stored {
        version: 1,
        gpu_rendering: settings.playback,
        export_on_gpu: settings.export,
        hardware_decode: settings.hardware_decode,
    };
    let bytes = serde_json::to_vec_pretty(&stored).map_err(std::io::Error::other)?;
    std::fs::write(store, bytes)
}

#[cfg(test)]
mod tests {
    use super::{GpuSettings, load, save};

    #[test]
    fn the_choice_saves_and_loads_and_defaults_to_on() -> Result<(), Box<dyn std::error::Error>> {
        let folder = std::env::temp_dir().join(format!("prism-gpu-setting-{}", std::process::id()));
        let store = folder.join("prefs").join("gpu.json");
        let both = GpuSettings::default();
        assert_eq!(load(Some(&store)), both, "nothing saved is on");
        assert_eq!(load(None), both);
        let export_off = GpuSettings {
            export: false,
            ..both
        };
        save(&store, export_off)?;
        assert_eq!(load(Some(&store)), export_off);
        let playback_off = GpuSettings {
            playback: false,
            ..both
        };
        save(&store, playback_off)?;
        assert_eq!(load(Some(&store)), playback_off);
        // A file from before Render on GPU was saved keeps it on.
        std::fs::write(&store, br#"{"version": 1, "gpu_rendering": false}"#)?;
        assert_eq!(load(Some(&store)), playback_off);
        let hardware = GpuSettings {
            hardware_decode: true,
            ..both
        };
        save(&store, hardware)?;
        assert_eq!(load(Some(&store)), hardware);
        std::fs::write(&store, b"not json")?;
        assert_eq!(load(Some(&store)), both, "an unreadable file is on");
        std::fs::remove_dir_all(&folder)?;
        Ok(())
    }
}
