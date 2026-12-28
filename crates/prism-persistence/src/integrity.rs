//! Project integrity (`docs/QUESTIONS.md`, "Project integrity (#678)"):
//! opening never writes to the project, leftover temporaries from
//! interrupted saves are removed, and a full disk is named.

use super::PersistenceError;
use rusqlite::{Connection, OpenFlags, backup::Backup};
use std::path::Path;
use std::time::{Duration, SystemTime};

/// How old a leftover temporary must be before a save removes it, so a
/// save still under way in another window is never disturbed.
pub(super) const STALE_TEMPORARY: Duration = Duration::from_secs(60 * 60);

/// The project at `path`, opened read-only and copied into memory, where
/// upgrading and validating it cannot change the file.
pub(super) fn open_copy(path: &Path) -> Result<Connection, PersistenceError> {
    if !path.is_file() {
        return Err(PersistenceError::Io(std::io::Error::new(
            std::io::ErrorKind::NotFound,
            format!("{} does not exist", path.display()),
        )));
    }
    let file = Connection::open_with_flags(
        path,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )?;
    let mut memory = Connection::open_in_memory()?;
    Backup::new(&file, &mut memory)?.run_to_completion(256, Duration::ZERO, None)?;
    Ok(memory)
}

/// Removes the temporaries interrupted saves of `path` left beside it,
/// once older than [`STALE_TEMPORARY`]. Failures are ignored: the save
/// itself has succeeded.
pub(super) fn remove_stale_temporaries(path: &Path) {
    let (Some(folder), Some(name)) = (path.parent(), path.file_name()) else {
        return;
    };
    let prefix = format!(".{}.", name.to_string_lossy());
    let folder = if folder.as_os_str().is_empty() {
        Path::new(".")
    } else {
        folder
    };
    let Ok(entries) = std::fs::read_dir(folder) else {
        return;
    };
    let now = SystemTime::now();
    for entry in entries.flatten() {
        let file_name = entry.file_name();
        let file_name = file_name.to_string_lossy();
        if !(file_name.starts_with(&prefix) && file_name.ends_with(".tmp")) {
            continue;
        }
        let stale = entry
            .metadata()
            .and_then(|metadata| metadata.modified())
            .ok()
            .and_then(|modified| now.duration_since(modified).ok())
            .is_some_and(|age| age >= STALE_TEMPORARY);
        if stale {
            let _ = std::fs::remove_file(entry.path());
        }
    }
}

/// `error` as [`PersistenceError::DiskFull`] when it means the disk is full.
pub(super) fn name_full_disk(error: PersistenceError) -> PersistenceError {
    let full = match &error {
        PersistenceError::Sql(rusqlite::Error::SqliteFailure(failure, _)) => {
            failure.code == rusqlite::ErrorCode::DiskFull
        }
        PersistenceError::Io(io) => {
            io.kind() == std::io::ErrorKind::StorageFull
                || io.kind() == std::io::ErrorKind::QuotaExceeded
        }
        _ => false,
    };
    if full {
        PersistenceError::DiskFull
    } else {
        error
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use prism_project::Project;
    use std::fs::{self, FileTimes};
    use std::path::PathBuf;

    type TestResult = Result<(), Box<dyn std::error::Error>>;

    fn folder(name: &str) -> Result<PathBuf, std::io::Error> {
        let folder = std::env::temp_dir().join(format!("prism-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&folder);
        fs::create_dir_all(&folder)?;
        Ok(folder)
    }

    fn stored_version(path: &Path) -> Result<u32, rusqlite::Error> {
        Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY)?.query_row(
            "PRAGMA user_version",
            [],
            |row| row.get(0),
        )
    }

    #[test]
    fn a_saved_project_carries_the_current_schema() -> TestResult {
        let folder = folder("schema-stamp")?;
        let path = folder.join("film.prism");
        crate::save_atomic(&Project::new("Stamp"), &path)?;
        assert_eq!(stored_version(&path)?, crate::STORAGE_SCHEMA_VERSION);
        // Saved again over itself, still.
        crate::save_atomic(&crate::load(&path)?, &path)?;
        assert_eq!(stored_version(&path)?, crate::STORAGE_SCHEMA_VERSION);
        fs::remove_dir_all(&folder)?;
        Ok(())
    }

    #[test]
    fn opening_an_older_or_read_only_project_never_changes_it() -> TestResult {
        let folder = folder("open-read-only")?;
        let path = folder.join("old.prism");
        crate::save_atomic(&Project::new("Old"), &path)?;
        // As an older Prism stored it: no frame-rate table, schema 71.
        let connection = Connection::open(&path)?;
        connection.execute_batch("DROP TABLE media_frame_rate; PRAGMA user_version = 71;")?;
        drop(connection);
        let before = fs::read(&path)?;
        let mut permissions = fs::metadata(&path)?.permissions();
        permissions.set_readonly(true);
        fs::set_permissions(&path, permissions.clone())?;

        let opened = crate::load(&path)?;
        assert_eq!(opened.name, "Old");
        assert_eq!(fs::read(&path)?, before, "the file is untouched");
        assert_eq!(stored_version(&path)?, 71);
        let names: Vec<_> = fs::read_dir(&folder)?
            .filter_map(|entry| Some(entry.ok()?.file_name().to_string_lossy().into_owned()))
            .collect();
        assert_eq!(names, ["old.prism"], "nothing is written beside it");

        #[allow(clippy::permissions_set_readonly_false)]
        permissions.set_readonly(false);
        fs::set_permissions(&path, permissions)?;
        assert!(crate::load(&folder.join("missing.prism")).is_err());
        assert!(
            !folder.join("missing.prism").exists(),
            "opening creates nothing"
        );
        fs::remove_dir_all(&folder)?;
        Ok(())
    }

    #[test]
    fn a_save_removes_only_its_own_stale_temporaries() -> TestResult {
        let folder = folder("stale-temporaries")?;
        let path = folder.join("film.prism");
        let old = SystemTime::now() - STALE_TEMPORARY - Duration::from_secs(60);
        let make = |name: &str, modified: SystemTime| -> Result<PathBuf, std::io::Error> {
            let file = folder.join(name);
            fs::write(&file, b"partial")?;
            fs::File::options()
                .write(true)
                .open(&file)?
                .set_times(FileTimes::new().set_modified(modified))?;
            Ok(file)
        };
        let stale = make(".film.prism.0f1e.tmp", old)?;
        let recent = make(".film.prism.2a3b.tmp", SystemTime::now())?;
        let other = make(".other.prism.4c5d.tmp", old)?;
        crate::save_atomic(&Project::new("Film"), &path)?;
        assert!(!stale.exists(), "an interrupted save's leftover goes");
        assert!(recent.exists(), "a save under way elsewhere is left alone");
        assert!(other.exists(), "another project's files are left alone");
        fs::remove_dir_all(&folder)?;
        Ok(())
    }

    #[test]
    fn a_full_disk_is_named() {
        let io = std::io::Error::from(std::io::ErrorKind::StorageFull);
        assert!(matches!(
            name_full_disk(PersistenceError::Io(io)),
            PersistenceError::DiskFull
        ));
        let sql = rusqlite::Error::SqliteFailure(
            rusqlite::ffi::Error::new(rusqlite::ffi::SQLITE_FULL),
            None,
        );
        assert!(matches!(
            name_full_disk(PersistenceError::Sql(sql)),
            PersistenceError::DiskFull
        ));
        let other = std::io::Error::from(std::io::ErrorKind::PermissionDenied);
        assert!(matches!(
            name_full_disk(PersistenceError::Io(other)),
            PersistenceError::Io(_)
        ));
        assert_eq!(
            PersistenceError::DiskFull.to_string(),
            "Not enough disk space to save; the project on disk is unchanged"
        );
    }
}
