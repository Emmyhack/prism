//! Workspaces the user saves: named arrangements of the Edit workspace kept
//! in `workspaces.json` beside the recent-projects list in the config folder,
//! so they are offered in every project.

use serde::{Deserialize, Serialize};
use std::{
    fs,
    io::{self, Write},
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

/// How many saved workspaces are kept.
pub(crate) const LIMIT: usize = 20;

const FILE_NAME: &str = "workspaces.json";

/// One saved arrangement.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct SavedWorkspace {
    pub name: String,
    /// "Editing" or "Assembly".
    pub layout: String,
    /// The Source group's front panel; `None` for the Source monitor.
    pub upper: Option<String>,
    pub section: String,
    pub browser: String,
    pub monitor_height: f32,
    pub scope_mode: i32,
}

impl SavedWorkspace {
    /// Whether every field is one Studio offers.
    pub(crate) fn is_valid(&self) -> bool {
        !self.name.trim().is_empty()
            && self.name.chars().count() <= 40
            && matches!(self.layout.as_str(), "Editing" | "Assembly")
            && self.upper.as_deref().is_none_or(|tab| {
                matches!(
                    tab,
                    "Properties"
                        | "Selection Properties"
                        | "Mixer"
                        | "Colour"
                        | "Scopes"
                        | "Timecode"
                        | "Sound"
                        | "Reference"
                        | "Clip Mixer"
                        | "Shortcuts"
                )
            })
            && matches!(self.section.as_str(), "Clip" | "Title" | "Source")
            && matches!(
                self.browser.as_str(),
                "Media"
                    | "Markers"
                    | "Captions"
                    | "Text"
                    | "Graphics"
                    | "Media Browser"
                    | "Effects"
                    | "Metadata"
                    | "Info"
                    | "History"
                    | "Jobs"
            )
            && self.monitor_height.is_finite()
            && (220.0..=4096.0).contains(&self.monitor_height)
            && (0..=3).contains(&self.scope_mode)
    }
}

#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct StoredList {
    version: u32,
    workspaces: Vec<SavedWorkspace>,
}

/// `workspaces.json` in the same folder as the recent-projects list.
pub(crate) fn default_store() -> Option<PathBuf> {
    Some(crate::recent_projects::default_store()?.with_file_name(FILE_NAME))
}

fn invalid(message: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message.to_owned())
}

/// The saved workspaces; a missing file is an empty list and invalid entries
/// are skipped.
pub(crate) fn load(store: &Path) -> Result<Vec<SavedWorkspace>, io::Error> {
    let metadata = match fs::metadata(store) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(error),
    };
    if metadata.len() > 262_144 {
        return Err(invalid("The saved workspaces file is too large"));
    }
    let list: StoredList = serde_json::from_slice(&fs::read(store)?)
        .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))?;
    if list.version != 1 {
        return Err(invalid("The saved workspaces file is from a newer Prism"));
    }
    Ok(list
        .workspaces
        .into_iter()
        .filter(SavedWorkspace::is_valid)
        .take(LIMIT)
        .collect())
}

/// Writes `workspaces` to `store` atomically.
pub(crate) fn save(store: &Path, workspaces: &[SavedWorkspace]) -> Result<(), io::Error> {
    write_list(store, workspaces, true)
}

/// Writes one portable workspace without replacing an existing file.
pub(crate) fn export(path: &Path, workspace: &SavedWorkspace) -> Result<(), io::Error> {
    write_list(path, std::slice::from_ref(workspace), false)
}

fn write_list(store: &Path, workspaces: &[SavedWorkspace], replace: bool) -> Result<(), io::Error> {
    let list = StoredList {
        version: 1,
        workspaces: workspaces.to_vec(),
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
        if replace {
            fs::rename(&temporary, store)
        } else {
            fs::hard_link(&temporary, store)
        }
    })();
    if result.is_err() || !replace {
        let _ = fs::remove_file(&temporary);
    }
    result
}

/// `workspaces` with `workspace` added, replacing one of the same name
/// (ignoring case) in place; refused when the list is full.
pub(crate) fn with_saved(
    mut workspaces: Vec<SavedWorkspace>,
    workspace: SavedWorkspace,
) -> Result<Vec<SavedWorkspace>, String> {
    if let Some(existing) = workspaces
        .iter_mut()
        .find(|saved| saved.name.eq_ignore_ascii_case(&workspace.name))
    {
        *existing = workspace;
        return Ok(workspaces);
    }
    if workspaces.len() >= LIMIT {
        return Err(format!(
            "You can keep up to {LIMIT} workspaces; delete one first"
        ));
    }
    workspaces.push(workspace);
    Ok(workspaces)
}

#[cfg(test)]
mod tests {
    use super::{LIMIT, SavedWorkspace, export, load, save, with_saved};

    fn workspace(name: &str) -> SavedWorkspace {
        SavedWorkspace {
            name: name.to_owned(),
            layout: "Editing".to_owned(),
            upper: Some("Mixer".to_owned()),
            section: "Clip".to_owned(),
            browser: "Markers".to_owned(),
            monitor_height: 400.0,
            scope_mode: 0,
        }
    }

    #[test]
    fn workspaces_round_trip_replace_by_name_and_stop_at_the_limit()
    -> Result<(), Box<dyn std::error::Error>> {
        let folder = std::env::temp_dir().join(format!("prism-workspaces-{}", std::process::id()));
        let store = folder.join("workspaces.json");
        assert!(load(&store)?.is_empty(), "no file yet");
        let list = with_saved(Vec::new(), workspace("Interviews"))?;
        let list = with_saved(
            list,
            SavedWorkspace {
                monitor_height: 500.0,
                ..workspace("interviews")
            },
        )?;
        assert_eq!(list.len(), 1, "same name, any case, replaces");
        save(&store, &list)?;
        assert_eq!(load(&store)?, list);
        let exported = folder.join("export.json");
        export(&exported, &list[0])?;
        assert_eq!(load(&exported)?, list);
        assert!(export(&exported, &workspace("Replacement")).is_err());
        assert_eq!(load(&exported)?, list);
        let full: Vec<SavedWorkspace> = (0..LIMIT)
            .map(|index| workspace(&format!("W{index}")))
            .collect();
        assert!(with_saved(full, workspace("One more")).is_err());
        assert!(
            !SavedWorkspace {
                browser: "Nowhere".to_owned(),
                ..workspace("Bad")
            }
            .is_valid()
        );
        std::fs::write(&store, br#"{"version":2,"workspaces":[]}"#)?;
        assert!(load(&store).is_err(), "a newer file is not read");
        std::fs::remove_dir_all(folder)?;
        Ok(())
    }
}
