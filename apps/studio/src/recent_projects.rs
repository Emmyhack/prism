//! The recent-projects list shown on Home and in File › Open Recent.
//!
//! It is the one app-level file Prism keeps outside any project: a small JSON
//! file in the platform config folder holding absolute project paths, newest
//! first. Paths stay on the user's machine. Entries whose file has gone are
//! kept (and shown as missing) until the user clears the list.

use serde::{Deserialize, Serialize};
use std::{
    fs,
    io::{self, Write},
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

/// How many projects the list keeps.
pub(crate) const LIMIT: usize = 10;

const FILE_NAME: &str = "recent-projects.json";

#[derive(Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct StoredList {
    version: u32,
    projects: Vec<String>,
}

/// Where the list lives: `PRISM_CONFIG_DIR` when set, otherwise the platform
/// config folder (macOS `~/Library/Application Support/Prism`, Windows
/// `%APPDATA%\Prism`, elsewhere `$XDG_CONFIG_HOME/prism` or
/// `~/.config/prism`). `None` when no folder can be found.
pub(crate) fn default_store() -> Option<PathBuf> {
    let absolute = |name: &str| {
        std::env::var_os(name)
            .map(PathBuf::from)
            .filter(|path| path.is_absolute())
    };
    let folder = if let Some(folder) = absolute("PRISM_CONFIG_DIR") {
        folder
    } else if cfg!(target_os = "macos") {
        absolute("HOME")?.join("Library/Application Support/Prism")
    } else if cfg!(windows) {
        absolute("APPDATA")?.join("Prism")
    } else if let Some(config) = absolute("XDG_CONFIG_HOME") {
        config.join("prism")
    } else {
        absolute("HOME")?.join(".config/prism")
    };
    Some(folder.join(FILE_NAME))
}

/// The stored projects, newest first. A missing file is an empty list.
pub(crate) fn load(store: &Path) -> Result<Vec<PathBuf>, io::Error> {
    let metadata = match fs::metadata(store) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(error),
    };
    if metadata.len() > 65_536 {
        return Err(invalid("The recent projects file is too large"));
    }
    let list: StoredList = serde_json::from_slice(&fs::read(store)?)
        .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))?;
    if list.version != 1 {
        return Err(invalid("The recent projects file is from a newer Prism"));
    }
    Ok(list
        .projects
        .into_iter()
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .take(LIMIT)
        .collect())
}

/// Puts `project` at the top of the list, removing any older entry for the
/// same path and keeping at most [`LIMIT`]. Returns the new list.
pub(crate) fn record(store: &Path, project: &Path) -> Result<Vec<PathBuf>, io::Error> {
    let project = std::path::absolute(project)?;
    if project.to_str().is_none() {
        return Err(invalid("The project path is not valid Unicode"));
    }
    // An unreadable or newer list is left alone; Clear Recent Projects resets it.
    let mut projects = load(store)?;
    projects.retain(|path| path != &project);
    projects.insert(0, project);
    projects.truncate(LIMIT);
    save(store, &projects)?;
    Ok(projects)
}

/// Empties the list.
pub(crate) fn clear(store: &Path) -> Result<(), io::Error> {
    match fs::remove_file(store) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
        _ => Ok(()),
    }
}

fn invalid(message: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message.to_owned())
}

fn save(store: &Path, projects: &[PathBuf]) -> Result<(), io::Error> {
    let list = StoredList {
        version: 1,
        projects: projects
            .iter()
            .filter_map(|path| path.to_str().map(str::to_owned))
            .collect(),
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

#[cfg(test)]
mod tests {
    use super::{LIMIT, clear, load, record};
    use std::{fs, path::PathBuf};

    type TestResult = Result<(), Box<dyn std::error::Error>>;

    fn folder(name: &str) -> Result<PathBuf, Box<dyn std::error::Error>> {
        let nonce = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)?
            .as_nanos();
        Ok(std::env::temp_dir().join(format!(
            "prism-recent-{name}-{}-{nonce}",
            std::process::id()
        )))
    }

    #[test]
    fn newest_first_without_duplicates_and_capped() -> TestResult {
        let root = folder("order")?;
        // The folder does not exist yet: recording creates it.
        let store = root.join("config/recent-projects.json");
        assert!(load(&store)?.is_empty());
        let project = |index: usize| root.join(format!("project-{index}.prism"));
        record(&store, &project(1))?;
        record(&store, &project(2))?;
        let list = record(&store, &project(1))?;
        assert_eq!(
            list,
            [project(1), project(2)],
            "re-opening moves to the top"
        );
        for index in 3..=LIMIT + 3 {
            record(&store, &project(index))?;
        }
        let list = load(&store)?;
        assert_eq!(list.len(), LIMIT);
        assert_eq!(list.first(), Some(&project(LIMIT + 3)));
        // Projects that no longer exist stay listed: none of these files exist.
        assert!(list.iter().all(|path| !path.exists()));
        clear(&store)?;
        assert!(load(&store)?.is_empty());
        clear(&store)?;
        fs::remove_dir_all(root)?;
        Ok(())
    }

    #[test]
    fn unreadable_and_future_lists_are_kept_until_cleared() -> TestResult {
        let root = folder("invalid")?;
        fs::create_dir_all(&root)?;
        let store = root.join("recent-projects.json");
        let project = root.join("kept.prism");
        fs::write(&store, b"not json")?;
        assert!(load(&store).is_err());
        let future = br#"{"version":2,"projects":[]}"#;
        fs::write(&store, future)?;
        assert!(load(&store).is_err());
        assert!(record(&store, &project).is_err());
        assert_eq!(fs::read(&store)?, future, "a newer list is not overwritten");
        clear(&store)?;
        assert_eq!(record(&store, &project)?, std::slice::from_ref(&project));
        // Relative entries written by hand are ignored.
        fs::write(&store, br#"{"version":1,"projects":["relative.prism"]}"#)?;
        assert!(load(&store)?.is_empty());
        fs::remove_dir_all(root)?;
        Ok(())
    }
}
