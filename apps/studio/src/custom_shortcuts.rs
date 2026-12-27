//! Custom keyboard shortcuts (#642): keys changed in the Keyboard
//! Shortcuts panel, kept per layout (Standard and Prism) in
//! `Keyboard Shortcuts.json` beside the recent-projects list, so they
//! apply to every project.
//!
//! A change names a binding by its default keys (unique within a layout)
//! and gives its new keys, or none when cleared. `edit_shortcuts::bindings`
//! applies the changes over the built-in table, so dispatch and the panel
//! read the same keys.

use serde::{Deserialize, Serialize};
use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

/// A key with its modifiers, as `edit_shortcuts` writes keys ("k", "Up").
#[derive(Clone, Debug, Eq, Hash, Ord, PartialEq, PartialOrd, Serialize, Deserialize)]
pub(crate) struct Keys {
    pub key: String,
    pub primary: bool,
    pub shift: bool,
}

impl Keys {
    pub(crate) fn new(key: &str, primary: bool, shift: bool) -> Self {
        Self {
            key: key.to_owned(),
            primary,
            shift,
        }
    }

    /// The name a change is filed under, such as `ctrl+shift+k`.
    pub(crate) fn id(&self) -> String {
        let mut id = String::new();
        if self.primary {
            id.push_str("ctrl+");
        }
        if self.shift {
            id.push_str("shift+");
        }
        id.push_str(&self.key.to_lowercase());
        id
    }

    /// Whether `key` is a key name the shortcut table could hold.
    fn valid(&self) -> bool {
        let count = self.key.chars().count();
        (1..=16).contains(&count) && !self.key.chars().any(|c| c.is_control() || c == '+')
    }
}

/// Every change, per layout: default keys' id → new keys (None: cleared).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub(crate) struct Changes {
    pub version: u32,
    pub standard: BTreeMap<String, Option<Keys>>,
    pub prism: BTreeMap<String, Option<Keys>>,
}

impl Changes {
    fn layout(&self, premiere: bool) -> &BTreeMap<String, Option<Keys>> {
        if premiere {
            &self.standard
        } else {
            &self.prism
        }
    }

    fn layout_mut(&mut self, premiere: bool) -> &mut BTreeMap<String, Option<Keys>> {
        if premiere {
            &mut self.standard
        } else {
            &mut self.prism
        }
    }

    /// The keys of the binding whose defaults are `default`: its change, or
    /// its defaults.
    pub(crate) fn keys_of(&self, premiere: bool, default: &Keys) -> Option<Keys> {
        self.layout(premiere)
            .get(&default.id())
            .cloned()
            .unwrap_or_else(|| Some(default.clone()))
    }

    /// Whether the binding whose defaults are `default` was changed.
    pub(crate) fn changed(&self, premiere: bool, default: &Keys) -> bool {
        self.layout(premiere).contains_key(&default.id())
    }

    /// Gives `keys` to the binding whose defaults are `default`, taking
    /// them from any other binding in `defaults` (every binding's default
    /// keys, in table order). Returns the defaults of the binding that lost
    /// them.
    pub(crate) fn assign(
        &mut self,
        premiere: bool,
        defaults: &[Keys],
        default: &Keys,
        keys: Option<Keys>,
    ) -> Option<Keys> {
        let mut taken = None;
        if let Some(keys) = &keys {
            for other in defaults.iter().filter(|other| *other != default) {
                if self.keys_of(premiere, other).as_ref() == Some(keys) {
                    self.set(premiere, other, None);
                    taken = Some(other.clone());
                }
            }
        }
        self.set(premiere, default, keys);
        taken
    }

    fn set(&mut self, premiere: bool, default: &Keys, keys: Option<Keys>) {
        let layout = self.layout_mut(premiere);
        if keys.as_ref() == Some(default) {
            layout.remove(&default.id());
        } else {
            layout.insert(default.id(), keys);
        }
    }

    /// Reset to Defaults for one layout.
    pub(crate) fn reset(&mut self, premiere: bool) {
        self.layout_mut(premiere).clear();
    }

    /// Whether every change names real keys and no two bindings of a
    /// layout end up with the same keys.
    fn valid(&self) -> bool {
        self.version == 1
            && [&self.standard, &self.prism].iter().all(|layout| {
                layout.len() <= 512
                    && layout.keys().all(|id| (1..=40).contains(&id.len()))
                    && layout.values().flatten().all(Keys::valid)
                    && layout.values().flatten().collect::<BTreeSet<_>>().len()
                        == layout.values().flatten().count()
            })
    }
}

thread_local! {
    /// The changes in use, on the interface thread (each test thread has
    /// its own, so tests never see another's changes).
    static CHANGES: RefCell<Option<Changes>> = const { RefCell::new(None) };
}

/// `Keyboard Shortcuts.json` beside the recent-projects list; none in
/// tests, which leave the real file alone.
pub(crate) fn default_store() -> Option<PathBuf> {
    if cfg!(test) {
        return None;
    }
    Some(crate::recent_projects::default_store()?.with_file_name("Keyboard Shortcuts.json"))
}

/// Reads changes from `path`, refusing a file that is not valid as a
/// whole.
///
/// # Errors
///
/// Says why the file cannot be used.
pub(crate) fn read(path: &Path) -> Result<Changes, String> {
    let bytes = std::fs::read(path).map_err(|error| error.to_string())?;
    if bytes.len() > 1024 * 1024 {
        return Err("That file is too large to be keyboard shortcuts".to_owned());
    }
    let changes: Changes = serde_json::from_slice(&bytes)
        .map_err(|_| "That file is not a set of Prism keyboard shortcuts".to_owned())?;
    if !changes.valid() {
        return Err("That file is not a set of Prism keyboard shortcuts".to_owned());
    }
    Ok(changes)
}

/// Writes `changes` to `path`.
///
/// # Errors
///
/// Returns the file system's error.
pub(crate) fn write(path: &Path, changes: &Changes) -> Result<(), String> {
    if let Some(folder) = path.parent() {
        std::fs::create_dir_all(folder).map_err(|error| error.to_string())?;
    }
    let text = serde_json::to_vec_pretty(changes).map_err(|error| error.to_string())?;
    let partial = path.with_extension("json.partial");
    std::fs::write(&partial, text).map_err(|error| error.to_string())?;
    std::fs::rename(&partial, path).map_err(|error| error.to_string())
}

/// The changes in use: loaded from the saved file on first use.
pub(crate) fn current() -> Changes {
    CHANGES.with(|cell| {
        cell.borrow_mut()
            .get_or_insert_with(|| {
                default_store()
                    .and_then(|store| read(&store).ok())
                    .unwrap_or(Changes {
                        version: 1,
                        ..Changes::default()
                    })
            })
            .clone()
    })
}

/// Puts `changes` in use and saves them.
///
/// # Errors
///
/// Says why they could not be saved; they are in use either way.
pub(crate) fn replace(changes: Changes) -> Result<(), String> {
    let saved = default_store().map_or(Ok(()), |store| write(&store, &changes));
    CHANGES.with(|cell| *cell.borrow_mut() = Some(changes));
    saved
}

#[cfg(test)]
mod tests {
    use super::*;

    fn keys(key: &str, primary: bool, shift: bool) -> Keys {
        Keys::new(key, primary, shift)
    }

    #[test]
    fn assigning_takes_keys_from_another_binding() {
        let defaults = [
            keys("c", false, false),
            keys("k", false, false),
            keys("k", true, false),
        ];
        let mut changes = Changes {
            version: 1,
            ..Changes::default()
        };
        // Give Razor's C to the K binding: C's binding loses it.
        let taken = changes.assign(true, &defaults, &defaults[1], Some(keys("c", false, false)));
        assert_eq!(taken, Some(defaults[0].clone()));
        assert_eq!(
            changes.keys_of(true, &defaults[1]),
            Some(keys("c", false, false))
        );
        assert_eq!(changes.keys_of(true, &defaults[0]), None, "now unassigned");
        assert!(changes.changed(true, &defaults[0]));
        // The other layout is untouched.
        assert_eq!(
            changes.keys_of(false, &defaults[0]),
            Some(defaults[0].clone())
        );
        // Back to its own keys: no longer a change.
        changes.assign(true, &defaults, &defaults[1], Some(defaults[1].clone()));
        assert!(!changes.changed(true, &defaults[1]));
        assert!(changes.valid());
        changes.reset(true);
        assert_eq!(
            changes.keys_of(true, &defaults[0]),
            Some(defaults[0].clone())
        );
    }

    #[test]
    fn files_round_trip_and_bad_ones_are_refused() -> Result<(), Box<dyn std::error::Error>> {
        let folder = std::env::temp_dir().join(format!("prism-keys-{}", std::process::id()));
        std::fs::create_dir_all(&folder)?;
        let path = folder.join("keys.json");
        let mut changes = Changes {
            version: 1,
            ..Changes::default()
        };
        changes
            .standard
            .insert("k".into(), Some(keys("j", true, true)));
        changes.prism.insert("c".into(), None);
        write(&path, &changes)?;
        assert_eq!(read(&path)?, changes);
        std::fs::write(
            &path,
            "{\"version\":1,\"standard\":{\"k\":{\"key\":\"\",\"primary\":false,\"shift\":false}},\"prism\":{}}",
        )?;
        assert!(read(&path).is_err(), "an empty key");
        std::fs::write(
            &path,
            "{\"version\":1,\"standard\":{\"a\":{\"key\":\"x\",\"primary\":false,\"shift\":false},\"b\":{\"key\":\"x\",\"primary\":false,\"shift\":false}},\"prism\":{}}",
        )?;
        assert!(read(&path).is_err(), "two bindings with one key");
        std::fs::write(&path, "not json")?;
        assert!(read(&path).is_err());
        std::fs::remove_dir_all(&folder)?;
        Ok(())
    }
}
