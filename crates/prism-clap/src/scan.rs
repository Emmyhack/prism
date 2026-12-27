//! Where CLAP plugins are installed, and finding them there.
//!
//! The folders are the ones the CLAP standard names (`entry.h`): every
//! folder in the `CLAP_PATH` environment variable first, then
//!
//! - macOS: `~/Library/Audio/Plug-Ins/CLAP` and
//!   `/Library/Audio/Plug-Ins/CLAP`;
//! - Windows: `%LOCALAPPDATA%\Programs\Common\CLAP` and
//!   `%COMMONPROGRAMFILES%\CLAP`;
//! - Linux and others: `~/.clap` and `/usr/lib/clap`.
//!
//! A plugin is a file ending in `.clap`, or on macOS a bundle folder ending
//! in `.clap` whose library is in `Contents/MacOS`. Folders are searched
//! to any depth, but never inside a bundle.

use std::ffi::OsString;
use std::path::{Path, PathBuf};

/// The folders searched when `CLAP_PATH` is `clap_path` and the home and
/// system folders are as given (each may be missing).
#[must_use]
pub fn folders_from(
    clap_path: Option<&OsString>,
    home: Option<&Path>,
    local_app_data: Option<&Path>,
    common_program_files: Option<&Path>,
) -> Vec<PathBuf> {
    let mut folders: Vec<PathBuf> = clap_path
        .map(|value| std::env::split_paths(value).collect())
        .unwrap_or_default();
    if cfg!(target_os = "macos") {
        if let Some(home) = home {
            folders.push(home.join("Library/Audio/Plug-Ins/CLAP"));
        }
        folders.push(PathBuf::from("/Library/Audio/Plug-Ins/CLAP"));
    } else if cfg!(windows) {
        if let Some(local) = local_app_data {
            folders.push(local.join("Programs").join("Common").join("CLAP"));
        }
        if let Some(common) = common_program_files {
            folders.push(common.join("CLAP"));
        }
    } else {
        if let Some(home) = home {
            folders.push(home.join(".clap"));
        }
        folders.push(PathBuf::from("/usr/lib/clap"));
    }
    folders.retain(|folder| !folder.as_os_str().is_empty());
    folders.dedup();
    folders
}

/// The folders searched on this machine.
#[must_use]
pub fn standard_folders() -> Vec<PathBuf> {
    let path = |name: &str| std::env::var_os(name).map(PathBuf::from);
    let home = path(if cfg!(windows) { "USERPROFILE" } else { "HOME" });
    folders_from(
        std::env::var_os("CLAP_PATH").as_ref(),
        home.as_deref(),
        path("LOCALAPPDATA").as_deref(),
        path("COMMONPROGRAMFILES").as_deref(),
    )
}

fn is_clap(path: &Path) -> bool {
    path.extension()
        .is_some_and(|extension| extension.eq_ignore_ascii_case("clap"))
}

/// Every plugin file or bundle in `folders`, each once, in a stable order.
/// Folders that are missing or unreadable are skipped.
#[must_use]
pub fn find_plugins(folders: &[PathBuf]) -> Vec<PathBuf> {
    let mut found = Vec::new();
    let mut pending: Vec<(PathBuf, usize)> =
        folders.iter().map(|folder| (folder.clone(), 0)).collect();
    while let Some((folder, depth)) = pending.pop() {
        // Deep enough for vendor folders; stops loops through links.
        if depth > 8 {
            continue;
        }
        let Ok(entries) = std::fs::read_dir(&folder) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if is_clap(&path) {
                found.push(path);
            } else if path.is_dir() {
                pending.push((path, depth + 1));
            }
        }
    }
    found.sort();
    found.dedup();
    found
}

/// The library to load for the plugin at `path`: inside a macOS bundle,
/// the file in `Contents/MacOS` named like the bundle (or else the only
/// file there); otherwise `path` itself.
#[must_use]
pub fn library_path(path: &Path) -> PathBuf {
    if !path.is_dir() {
        return path.to_path_buf();
    }
    let macos = path.join("Contents").join("MacOS");
    if let Some(stem) = path.file_stem() {
        let named = macos.join(stem);
        if named.is_file() {
            return named;
        }
    }
    let files: Vec<PathBuf> = std::fs::read_dir(&macos)
        .map(|entries| {
            entries
                .flatten()
                .map(|entry| entry.path())
                .filter(|path| path.is_file())
                .collect()
        })
        .unwrap_or_default();
    match files.as_slice() {
        [only] => only.clone(),
        _ => macos.join(path.file_stem().unwrap_or_default()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clap_path_comes_first_then_the_standard_folders() -> Result<(), std::env::JoinPathsError> {
        let clap_path = std::env::join_paths([Path::new("/studio/plugins"), Path::new("/more")])?;
        let folders = folders_from(
            Some(&clap_path),
            Some(Path::new("/home/editor")),
            Some(Path::new("/local")),
            Some(Path::new("/common")),
        );
        assert_eq!(
            folders[..2],
            [PathBuf::from("/studio/plugins"), PathBuf::from("/more")]
        );
        let expected: Vec<PathBuf> = if cfg!(target_os = "macos") {
            vec![
                "/home/editor/Library/Audio/Plug-Ins/CLAP".into(),
                "/Library/Audio/Plug-Ins/CLAP".into(),
            ]
        } else if cfg!(windows) {
            vec![
                Path::new("/local")
                    .join("Programs")
                    .join("Common")
                    .join("CLAP"),
                Path::new("/common").join("CLAP"),
            ]
        } else {
            vec!["/home/editor/.clap".into(), "/usr/lib/clap".into()]
        };
        assert_eq!(folders[2..], expected[..]);
        assert_eq!(
            folders_from(None, None, None, None).len(),
            1,
            "the system folder"
        );
        Ok(())
    }

    #[test]
    fn plugins_are_found_at_any_depth_but_not_inside_bundles() -> std::io::Result<()> {
        let root = std::env::temp_dir().join(format!("prism-clap-scan-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let vendor = root.join("Vendor");
        let bundle = vendor.join("Reverb.clap");
        std::fs::create_dir_all(bundle.join("Contents").join("MacOS"))?;
        std::fs::write(
            bundle.join("Contents").join("MacOS").join("Reverb"),
            b"library",
        )?;
        // A file named like a plugin inside a bundle is part of the bundle.
        std::fs::write(bundle.join("Contents").join("Inner.clap"), b"no")?;
        std::fs::write(root.join("Gain.CLAP"), b"library")?;
        std::fs::write(root.join("notes.txt"), b"no")?;
        let found = find_plugins(&[root.clone(), root.join("missing")]);
        assert_eq!(found, vec![root.join("Gain.CLAP"), bundle.clone()]);
        assert_eq!(
            library_path(&bundle),
            bundle.join("Contents").join("MacOS").join("Reverb")
        );
        assert_eq!(
            library_path(&root.join("Gain.CLAP")),
            root.join("Gain.CLAP")
        );
        // A bundle whose library is named otherwise uses its only file.
        std::fs::rename(
            bundle.join("Contents").join("MacOS").join("Reverb"),
            bundle.join("Contents").join("MacOS").join("ReverbLib"),
        )?;
        assert_eq!(
            library_path(&bundle),
            bundle.join("Contents").join("MacOS").join("ReverbLib")
        );
        std::fs::remove_dir_all(&root)?;
        Ok(())
    }
}
