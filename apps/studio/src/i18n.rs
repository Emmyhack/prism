//! Studio's interface language (`docs/QUESTIONS.md`, "Interface language").
//!
//! English is the source: interface text is written in English in the code,
//! and each other language has a catalogue in `apps/studio/locales/` mapping
//! that English text to its translation. `tr` looks text up in the chosen
//! language's catalogue and falls back to the English when there is no
//! entry, so a missing translation shows English rather than nothing. The
//! shared builders (menu entries, `Action` buttons and their hints, and the
//! command palette) translate what they draw, so the text passed to them
//! stays English. The choice is kept in `language.json` beside the
//! recent-projects list.

use serde::{Deserialize, Serialize};
use std::borrow::Cow;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
#[cfg(not(test))]
use std::sync::atomic::{AtomicU8, Ordering};

/// An interface language.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Language {
    /// The source language.
    English,
    /// French, from `locales/fr.json`.
    French,
}

impl Language {
    /// Every language, English first.
    pub(crate) const ALL: [Self; 2] = [Self::English, Self::French];

    /// The language's code, as stored and as its catalogue is named.
    pub(crate) fn code(self) -> &'static str {
        match self {
            Self::English => "en",
            Self::French => "fr",
        }
    }

    /// The language's name in itself, as the language menu lists it.
    pub(crate) fn native_name(self) -> &'static str {
        match self {
            Self::English => "English",
            Self::French => "Français",
        }
    }

    fn from_code(code: &str) -> Option<Self> {
        let code = code.to_ascii_lowercase();
        Self::ALL.into_iter().find(|language| {
            code == language.code()
                || code.starts_with(&format!("{}_", language.code()))
                || code.starts_with(&format!("{}-", language.code()))
        })
    }
}

// One language for the whole app; in tests, one per thread, so tests that
// switch it do not change what tests running beside them see.
#[cfg(not(test))]
static CURRENT: AtomicU8 = AtomicU8::new(0);
#[cfg(test)]
thread_local! {
    static CURRENT: std::cell::Cell<u8> = const { std::cell::Cell::new(0) };
}

fn current() -> u8 {
    #[cfg(not(test))]
    return CURRENT.load(Ordering::Relaxed);
    #[cfg(test)]
    CURRENT.with(std::cell::Cell::get)
}

/// The language the interface is shown in.
pub(crate) fn language() -> Language {
    match current() {
        1 => Language::French,
        _ => Language::English,
    }
}

/// Shows the interface in `language` from the next frame on.
pub(crate) fn set_language(language: Language) {
    let code = match language {
        Language::English => 0,
        Language::French => 1,
    };
    #[cfg(not(test))]
    CURRENT.store(code, Ordering::Relaxed);
    #[cfg(test)]
    CURRENT.with(|current| current.set(code));
}

#[derive(Deserialize)]
struct Catalogue {
    version: u32,
    language: String,
    strings: HashMap<String, String>,
}

/// The French catalogue, read once.
fn french() -> &'static HashMap<String, String> {
    static FRENCH: OnceLock<HashMap<String, String>> = OnceLock::new();
    FRENCH.get_or_init(|| {
        serde_json::from_str::<Catalogue>(include_str!("../locales/fr.json"))
            .ok()
            .filter(|catalogue| catalogue.version == 1 && catalogue.language == "fr")
            .map(|catalogue| catalogue.strings)
            .unwrap_or_default()
    })
}

/// `text` (English) in the interface language, or `text` itself when that
/// language has no translation of it.
pub(crate) fn tr(text: &str) -> Cow<'_, str> {
    match language() {
        Language::English => Cow::Borrowed(text),
        Language::French => french()
            .get(text)
            .map_or(Cow::Borrowed(text), |translated| {
                Cow::Owned(translated.clone())
            }),
    }
}

/// Whether the French catalogue has `text`, for tests that check labels
/// made outside the interface code.
#[cfg(test)]
pub(crate) fn french_has(text: &str) -> bool {
    french().contains_key(text)
}

/// `template` translated, with its one `{}` replaced by `value`, for
/// labels such as "Open {}" that carry a name or number.
pub(crate) fn tr_with(template: &str, value: &str) -> String {
    tr(template).replacen("{}", value, 1)
}

/// `template` translated, with its `{}` replaced by `values` in order. A
/// translation may reorder them with `{0}`, `{1}`… instead.
pub(crate) fn tr_args(template: &str, values: &[&str]) -> String {
    let translated = tr(template);
    if values
        .iter()
        .enumerate()
        .any(|(index, _)| translated.contains(&format!("{{{index}}}")))
    {
        let mut text = translated.into_owned();
        for (index, value) in values.iter().enumerate() {
            text = text.replace(&format!("{{{index}}}"), value);
        }
        return text;
    }
    let mut text = String::with_capacity(translated.len());
    let mut values = values.iter();
    let mut rest = translated.as_ref();
    while let Some(at) = rest.find("{}") {
        text.push_str(&rest[..at]);
        text.push_str(values.next().copied().unwrap_or("{}"));
        rest = &rest[at + 2..];
    }
    text.push_str(rest);
    text
}

/// Marks `text` as interface text that is translated where it is drawn,
/// for labels kept in tables and `match` arms; the catalogue test finds
/// it here.
pub(crate) const fn en(text: &'static str) -> &'static str {
    text
}

/// Marks `text` as an id that is never drawn, such as a tab's key, so the
/// catalogue test does not ask for a translation of it.
pub(crate) const fn ident(text: &'static str) -> &'static str {
    text
}

#[derive(Serialize, Deserialize)]
struct Stored {
    version: u32,
    language: String,
}

/// `language.json` in the same folder as the recent-projects list.
pub(crate) fn default_store() -> Option<PathBuf> {
    Some(crate::recent_projects::default_store()?.with_file_name("language.json"))
}

/// The saved language; with none saved, the system's (`LC_ALL`,
/// `LC_MESSAGES` or `LANG`) when Studio has it, else English.
pub(crate) fn load(store: Option<&Path>) -> Language {
    let saved = store
        .and_then(|store| std::fs::read(store).ok())
        .and_then(|bytes| serde_json::from_slice::<Stored>(&bytes).ok())
        .filter(|stored| stored.version == 1)
        .and_then(|stored| Language::from_code(&stored.language));
    saved
        .or_else(|| {
            ["LC_ALL", "LC_MESSAGES", "LANG"]
                .into_iter()
                .filter_map(std::env::var_os)
                .filter_map(|value| value.into_string().ok())
                .find(|value| !value.is_empty())
                .and_then(|value| Language::from_code(&value))
        })
        .unwrap_or(Language::English)
}

/// Saves `language` as the choice for later sessions.
///
/// # Errors
///
/// Returns the file system's error when the file cannot be written.
pub(crate) fn save(store: &Path, language: Language) -> std::io::Result<()> {
    if let Some(folder) = store.parent() {
        std::fs::create_dir_all(folder)?;
    }
    let stored = Stored {
        version: 1,
        language: language.code().to_owned(),
    };
    let bytes = serde_json::to_vec_pretty(&stored).map_err(std::io::Error::other)?;
    std::fs::write(store, bytes)
}

#[cfg(test)]
#[path = "i18n_coverage_tests.rs"]
mod coverage_tests;

#[cfg(test)]
mod tests {
    use super::{Language, french, load, save, set_language, tr};

    #[test]
    fn text_is_translated_or_left_in_english() {
        set_language(Language::French);
        assert_eq!(tr("File"), "Fichier");
        assert_eq!(tr("Not in any catalogue"), "Not in any catalogue");
        set_language(Language::English);
        assert_eq!(tr("File"), "File");
    }

    #[test]
    fn the_catalogue_reads_and_has_no_empty_entries() {
        assert!(french().len() > 300, "the French catalogue reads");
        assert!(
            french()
                .values()
                .all(|translated| !translated.trim().is_empty()),
            "every entry has a translation"
        );
    }

    #[test]
    fn the_choice_is_saved_and_read_back() -> Result<(), Box<dyn std::error::Error>> {
        let folder = std::env::temp_dir().join(format!("prism-language-{}", std::process::id()));
        let store = folder.join("language.json");
        save(&store, Language::French)?;
        assert_eq!(load(Some(&store)), Language::French);
        save(&store, Language::English)?;
        assert_eq!(load(Some(&store)), Language::English);
        assert_eq!(Language::from_code("fr_FR.UTF-8"), Some(Language::French));
        assert_eq!(Language::from_code("fr-CA"), Some(Language::French));
        assert_eq!(Language::from_code("de_DE"), None);
        let _ = std::fs::remove_dir_all(&folder);
        Ok(())
    }

    /// The string literal starting at `text`'s first `"`, unescaped, and the
    /// rest after it.
    fn literal(text: &str) -> Option<(String, &str)> {
        let body = text.trim_start().strip_prefix('"')?;
        let mut value = String::new();
        let mut chars = body.char_indices();
        while let Some((index, character)) = chars.next() {
            match character {
                '"' => return Some((value, &body[index + 1..])),
                '\\' => match chars.next().map(|(_, escaped)| escaped) {
                    Some('n') => value.push('\n'),
                    Some('t') => value.push('\t'),
                    // A line continuation: the line break and the next
                    // line's indent are not part of the string.
                    Some('\n') => {
                        while chars
                            .clone()
                            .next()
                            .is_some_and(|(_, next)| next.is_whitespace())
                        {
                            chars.next();
                        }
                    }
                    Some(escaped) => value.push(escaped),
                    None => {}
                },
                other => value.push(other),
            }
        }
        None
    }

    /// Every English label the shared builders show: menu entries and
    /// submenus, `Action` buttons and hints, the menu titles and the
    /// command palette's titles and descriptions, and anything else passed
    /// to `tr` or `describe` as a literal.
    fn shown_labels() -> Result<std::collections::BTreeSet<String>, Box<dyn std::error::Error>> {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/native_ui");
        let mut labels = std::collections::BTreeSet::new();
        for entry in std::fs::read_dir(root.join("egui_ui"))? {
            let path = entry?.path();
            let name = path
                .file_name()
                .and_then(|name| name.to_str())
                .unwrap_or("");
            if path.extension().is_none_or(|extension| extension != "rs")
                || name.ends_with("tests.rs")
            {
                continue;
            }
            let source = std::fs::read_to_string(&path)?;
            for opener in [
                "item(",
                "keyed(",
                "check(",
                "Action::new(",
                "Submenu(",
                ".hint(",
                "tr(",
                "tr_with(",
            ] {
                for (at, _) in source.match_indices(opener) {
                    let before = source[..at].chars().next_back();
                    if opener.starts_with(char::is_alphabetic)
                        && before.is_some_and(|c| c.is_alphanumeric() || c == '_')
                    {
                        continue;
                    }
                    if let Some((label, _)) = literal(&source[at + opener.len()..]) {
                        labels.insert(label);
                    }
                }
            }
            // Names given to hand-drawn controls: `describe(&response,
            // egui::WidgetType::Button, "Audio meters")`.
            for (at, _) in source.match_indices("WidgetType::") {
                let rest = source[at + "WidgetType::".len()..]
                    .trim_start_matches(|c: char| c.is_alphanumeric() || c == '_')
                    .trim_start();
                if let Some(rest) = rest.strip_prefix(',')
                    && let Some((label, _)) = literal(rest)
                {
                    labels.insert(label);
                }
            }
            if name == "menu_bar.rs" {
                let menus = source
                    .split_once("let menus = [")
                    .and_then(|(_, rest)| rest.split_once("];"))
                    .map_or("", |(menus, _)| menus);
                for (at, _) in menus.match_indices('(') {
                    if let Some((title, _)) = literal(&menus[at + 1..]) {
                        labels.insert(title);
                    }
                }
            }
        }
        // The palette: (id, title, description, shortcut, enabled).
        let launcher = std::fs::read_to_string(root.join("launcher.rs"))?;
        for (at, _) in launcher.match_indices("(\n") {
            let Some((id, rest)) = literal(&launcher[at + 1..]) else {
                continue;
            };
            if !id.contains('.') || id.contains(' ') {
                continue;
            }
            let Some((title, rest)) = literal(rest.trim_start().strip_prefix(',').unwrap_or(""))
            else {
                continue;
            };
            let Some((detail, _)) = literal(rest.trim_start().strip_prefix(',').unwrap_or(""))
            else {
                continue;
            };
            labels.insert(title);
            labels.insert(detail);
        }
        labels.extend(super::coverage_tests::translated_texts()?);
        labels.retain(|label| !label.is_empty());
        Ok(labels)
    }

    #[test]
    fn every_label_shown_has_a_french_translation_and_none_is_stale()
    -> Result<(), Box<dyn std::error::Error>> {
        let mut labels = shown_labels()?;
        labels.extend(crate::native_ui::core_labels());
        assert!(
            labels.len() > 300,
            "the scan finds the labels: {}",
            labels.len()
        );
        assert!(labels.contains("Conform Frame Rate") && labels.contains("File"));
        let missing: Vec<&String> = labels
            .iter()
            .filter(|label| !french().contains_key(label.as_str()))
            .collect();
        assert!(
            missing.is_empty(),
            "add these to apps/studio/locales/fr.json: {}",
            serde_json::to_string(&missing).unwrap_or_default()
        );
        // Every entry is text the code still shows somewhere.
        let mut sources = String::new();
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        let mut folders = vec![root];
        while let Some(folder) = folders.pop() {
            for entry in std::fs::read_dir(folder)? {
                let path = entry?.path();
                if path.is_dir() {
                    folders.push(path);
                } else if path.extension().is_some_and(|extension| extension == "rs") {
                    sources.push_str(&std::fs::read_to_string(&path)?);
                }
            }
        }
        let stale: Vec<&String> = french()
            .keys()
            .filter(|key| !labels.contains(key.as_str()))
            .filter(|key| {
                let escaped = key.replace('\\', "\\\\").replace('"', "\\\"");
                !sources.contains(&format!("\"{escaped}\""))
            })
            .collect();
        assert!(
            stale.is_empty(),
            "no longer shown; remove from fr.json: {stale:?}"
        );
        Ok(())
    }
}
