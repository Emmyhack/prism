//! Saved shared libraries (`docs/QUESTIONS.md`, "Saved libraries and
//! credentials"): named Nextcloud or `WebDAV` connections with favourite
//! folders, kept in `libraries.json` beside the recent-projects list. App
//! passwords never go in that file; on macOS they may be kept in the login
//! Keychain instead.

use serde::{Deserialize, Serialize};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

const FILE_NAME: &str = "libraries.json";
/// Libraries kept at most.
pub(crate) const LIMIT: usize = 32;
/// Favourite folders kept per library at most.
pub(crate) const FAVOURITE_LIMIT: usize = 64;
/// The Keychain service app passwords are kept under.
const KEYCHAIN_SERVICE: &str = "Prism Studio WebDAV";

/// A favourite folder in a library.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Favourite {
    pub(crate) name: String,
    /// The folder's full HTTPS URL.
    pub(crate) url: String,
}

/// A saved library connection.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct SavedLibrary {
    pub(crate) name: String,
    /// The library's HTTPS `WebDAV` root.
    pub(crate) server: String,
    pub(crate) username: String,
    #[serde(default)]
    pub(crate) favourites: Vec<Favourite>,
}

impl SavedLibrary {
    /// A name, an HTTPS server, and favourites inside that server.
    pub(crate) fn is_valid(&self) -> bool {
        let name = self.name.trim();
        !name.is_empty()
            && name.chars().count() <= 80
            && self.server.starts_with("https://")
            && self.server.len() <= 2048
            && self.username.chars().count() <= 256
            && self.favourites.len() <= FAVOURITE_LIMIT
            && self
                .favourites
                .iter()
                .all(|favourite| favourite.url.starts_with(&self.server))
    }

    /// Adds `url` as a favourite (named after its last folder), unless it is
    /// already one or outside this library.
    pub(crate) fn add_favourite(&mut self, url: &str) -> Result<(), String> {
        if !url.starts_with(&self.server) {
            return Err("That folder is in another library".to_owned());
        }
        if self.favourites.iter().any(|favourite| favourite.url == url) {
            return Ok(());
        }
        if self.favourites.len() >= FAVOURITE_LIMIT {
            return Err(format!(
                "A library keeps up to {FAVOURITE_LIMIT} favourites"
            ));
        }
        let name = url
            .trim_end_matches('/')
            .rsplit('/')
            .next()
            .filter(|_| url.trim_end_matches('/') != self.server.trim_end_matches('/'))
            .map_or_else(|| self.name.clone(), |last| last.replace("%20", " "));
        self.favourites.push(Favourite {
            name,
            url: url.to_owned(),
        });
        Ok(())
    }
}

#[derive(Debug, Default, Serialize, Deserialize)]
struct StoredList {
    version: u32,
    libraries: Vec<SavedLibrary>,
}

/// `libraries.json` in the same folder as the recent-projects list.
pub(crate) fn default_store() -> Option<PathBuf> {
    Some(crate::recent_projects::default_store()?.with_file_name(FILE_NAME))
}

/// The saved libraries; a missing file is an empty list and invalid entries
/// are skipped.
pub(crate) fn load(store: &Path) -> Result<Vec<SavedLibrary>, io::Error> {
    let metadata = match fs::metadata(store) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(error),
    };
    if metadata.len() > 1 << 20 {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "The libraries file is too large",
        ));
    }
    let list: StoredList = serde_json::from_slice(&fs::read(store)?)
        .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))?;
    if list.version != 1 {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "The libraries file is from a newer Prism",
        ));
    }
    Ok(list
        .libraries
        .into_iter()
        .filter(SavedLibrary::is_valid)
        .take(LIMIT)
        .collect())
}

/// Writes `libraries` to `store` atomically.
pub(crate) fn save(store: &Path, libraries: &[SavedLibrary]) -> Result<(), io::Error> {
    let list = StoredList {
        version: 1,
        libraries: libraries.to_vec(),
    };
    let bytes = serde_json::to_vec_pretty(&list).map_err(io::Error::other)?;
    crate::metadata_sets::write_atomic(store, &bytes)
}

/// `libraries` with `library` added, replacing one of the same name
/// (ignoring case) in place.
pub(crate) fn with_saved(
    mut libraries: Vec<SavedLibrary>,
    library: SavedLibrary,
) -> Result<Vec<SavedLibrary>, String> {
    if !library.is_valid() {
        return Err("Name the library and give its https:// address".to_owned());
    }
    let same = |other: &SavedLibrary| other.name.trim().eq_ignore_ascii_case(library.name.trim());
    if let Some(existing) = libraries.iter_mut().find(|other| same(other)) {
        *existing = library;
    } else if libraries.len() >= LIMIT {
        return Err(format!("Prism keeps up to {LIMIT} libraries"));
    } else {
        libraries.push(library);
    }
    Ok(libraries)
}

/// The Keychain account for `username` on `server`: `user@host`, or `None`
/// when either has characters the Keychain command line can't take safely.
pub(crate) fn keychain_account(server: &str, username: &str) -> Option<String> {
    let host = server
        .strip_prefix("https://")?
        .split('/')
        .next()
        .filter(|host| !host.is_empty())?;
    let account = format!("{username}@{host}");
    let safe = !username.is_empty()
        && account
            .chars()
            .all(|c| c.is_ascii_graphic() && !matches!(c, '"' | '\'' | '\\'));
    safe.then_some(account)
}

/// Runs the macOS `security` tool with `command` on its standard input, so
/// passwords never appear in a process list.
#[cfg(target_os = "macos")]
fn security(command: &str) -> Result<(), String> {
    use std::io::Write as _;
    use std::process::{Command, Stdio};
    let mut child = Command::new("/usr/bin/security")
        .arg("-i")
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|error| format!("Could not open the Keychain: {error}"))?;
    if let Some(mut stdin) = child.stdin.take() {
        stdin
            .write_all(format!("{command}\n").as_bytes())
            .map_err(|error| error.to_string())?;
    }
    let output = child
        .wait_with_output()
        .map_err(|error| error.to_string())?;
    let message = String::from_utf8_lossy(&output.stderr).trim().to_owned();
    if output.status.success() && message.is_empty() {
        Ok(())
    } else {
        Err(format!("The Keychain refused: {message}"))
    }
}

/// Whether passwords can be kept on this computer.
pub(crate) const fn can_remember_passwords() -> bool {
    cfg!(target_os = "macos") && !cfg!(test)
}

/// Keeps `password` for `account` in the login Keychain.
pub(crate) fn remember_password(account: &str, password: &str) -> Result<(), String> {
    if !can_remember_passwords() {
        return Err("Passwords can only be remembered in the macOS Keychain".to_owned());
    }
    let hex = password.bytes().fold(String::new(), |mut hex, byte| {
        use std::fmt::Write as _;
        let _ = write!(hex, "{byte:02x}");
        hex
    });
    #[cfg(target_os = "macos")]
    return security(&format!(
        "add-generic-password -U -s \"{KEYCHAIN_SERVICE}\" -a \"{account}\" -X {hex}"
    ));
    #[cfg(not(target_os = "macos"))]
    {
        let _ = (account, hex, KEYCHAIN_SERVICE);
        Err("Passwords can only be remembered in the macOS Keychain".to_owned())
    }
}

/// The password kept for `account`, if any.
pub(crate) fn recall_password(account: &str) -> Option<String> {
    if !can_remember_passwords() {
        return None;
    }
    let output = std::process::Command::new("/usr/bin/security")
        .args([
            "find-generic-password",
            "-s",
            KEYCHAIN_SERVICE,
            "-a",
            account,
            "-w",
        ])
        .stdin(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .output()
        .ok()
        .filter(|output| output.status.success())?;
    let password = String::from_utf8(output.stdout).ok()?;
    Some(password.trim_end_matches('\n').to_owned())
}

/// Removes the password kept for `account`.
pub(crate) fn forget_password(account: &str) {
    if can_remember_passwords() {
        let _ = std::process::Command::new("/usr/bin/security")
            .args([
                "delete-generic-password",
                "-s",
                KEYCHAIN_SERVICE,
                "-a",
                account,
            ])
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status();
    }
}

#[cfg(test)]
mod tests {
    use super::{SavedLibrary, keychain_account, load, save, with_saved};

    type TestResult = Result<(), Box<dyn std::error::Error>>;

    fn library(name: &str) -> SavedLibrary {
        SavedLibrary {
            name: name.to_owned(),
            server: "https://cloud.example/remote.php/dav/files/ada/".to_owned(),
            username: "ada".to_owned(),
            favourites: Vec::new(),
        }
    }

    #[test]
    fn libraries_and_favourites_round_trip_without_passwords() -> TestResult {
        let mut studio = library("Studio");
        studio.add_favourite("https://cloud.example/remote.php/dav/files/ada/Shoots/Day%201/")?;
        studio.add_favourite("https://cloud.example/remote.php/dav/files/ada/Shoots/Day%201/")?;
        studio.add_favourite("https://cloud.example/remote.php/dav/files/ada/")?;
        assert!(studio.add_favourite("https://elsewhere.example/").is_err());
        let names: Vec<_> = studio.favourites.iter().map(|f| f.name.as_str()).collect();
        assert_eq!(names, ["Day 1", "Studio"]);

        let libraries = with_saved(Vec::new(), studio.clone())?;
        let libraries = with_saved(libraries, library("Archive"))?;
        let mut renamed = library("STUDIO");
        renamed.username = "grace".to_owned();
        let libraries = with_saved(libraries, renamed)?;
        assert_eq!(libraries.len(), 2);
        assert_eq!(libraries[0].username, "grace");
        assert!(with_saved(libraries.clone(), library(" ")).is_err());
        let mut insecure = library("Plain");
        insecure.server = "http://cloud.example/".to_owned();
        assert!(with_saved(libraries.clone(), insecure).is_err());

        let folder = std::env::temp_dir().join(format!("prism-libraries-{}", std::process::id()));
        let store = folder.join("libraries.json");
        save(&store, &libraries)?;
        let text = std::fs::read_to_string(&store)?;
        assert!(!text.to_lowercase().contains("password"));
        assert_eq!(load(&store)?, libraries);
        assert!(load(&folder.join("none.json"))?.is_empty());
        std::fs::remove_dir_all(&folder)?;
        Ok(())
    }

    #[test]
    fn keychain_accounts_refuse_unsafe_names() {
        let server = "https://cloud.example/remote.php/dav/files/ada/";
        assert_eq!(
            keychain_account(server, "ada").as_deref(),
            Some("ada@cloud.example")
        );
        assert_eq!(keychain_account(server, "a\"da"), None);
        assert_eq!(keychain_account(server, "a da"), None);
        assert_eq!(keychain_account(server, ""), None);
        assert_eq!(keychain_account("http://cloud.example/", "ada"), None);
    }
}
