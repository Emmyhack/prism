//! Text tools for titles and captions (`docs/QUESTIONS.md`, "Title text
//! styles and layers"): the Layers list of a sequence's titles, case-aware
//! replacing for Replace All, and a local spell check against the system
//! word list plus your own dictionary.

use super::*;
use std::collections::{BTreeSet, HashSet};

/// The system word list spell check reads, where the system has one.
const SYSTEM_WORDS: &str = "/usr/share/dict/words";
/// Your own words, kept beside the recent-projects list.
const DICTIONARY_FILE: &str = "spelling-dictionary.txt";

/// One title in the Layers list.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct TitleLayer {
    /// Its place among the sequence's titles.
    pub(super) index: usize,
    /// Its first line.
    pub(super) label: String,
    /// When it shows, as seconds from the sequence start.
    pub(super) start: f64,
    pub(super) end: f64,
    /// Whether it shows at the playhead.
    pub(super) live: bool,
}

/// A word spell check does not know, and where it is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Misspelling {
    pub(super) word: String,
    /// "Title 2" or "Caption 14".
    pub(super) place: String,
}

/// `text` with every `find` replaced by `with`, and how many were replaced.
/// Without `match_case`, letters match whatever their case.
pub(super) fn replace_in(text: &str, find: &str, with: &str, match_case: bool) -> (String, usize) {
    if find.is_empty() {
        return (text.to_owned(), 0);
    }
    let mut result = String::with_capacity(text.len());
    let mut count = 0;
    let mut rest = text;
    while let Some(first) = rest.chars().next() {
        if let Some(length) = match_length(rest, find, match_case) {
            result.push_str(with);
            rest = &rest[length..];
            count += 1;
        } else {
            result.push(first);
            rest = &rest[first.len_utf8()..];
        }
    }
    (result, count)
}

/// The byte length of `find` at the start of `text`, when it is there.
fn match_length(text: &str, find: &str, match_case: bool) -> Option<usize> {
    let mut length = 0;
    let mut chars = text.chars();
    for wanted in find.chars() {
        let found = chars.next()?;
        let same = if match_case {
            found == wanted
        } else {
            found.to_lowercase().eq(wanted.to_lowercase())
        };
        if !same {
            return None;
        }
        length += found.len_utf8();
    }
    Some(length)
}

/// The words of `text`: letters with apostrophes inside them.
fn words(text: &str) -> impl Iterator<Item = &str> {
    text.split(|character: char| {
        !(character.is_alphabetic() || character == '\'' || character == '’')
    })
    .map(|word| word.trim_matches(|character| character == '\'' || character == '’'))
    .filter(|word| !word.is_empty())
}

/// Spell check's word list, loaded the first time it is used.
#[derive(Debug, Default)]
pub(super) enum WordList {
    #[default]
    Unloaded,
    /// The system has no word list.
    Missing,
    Ready(Speller),
}

/// A word list: the system's words and your own, matched without case.
#[derive(Debug, Default)]
pub(super) struct Speller {
    known: HashSet<String>,
    own: BTreeSet<String>,
    /// Where your own words are kept; none in tests.
    store: Option<PathBuf>,
}

impl Speller {
    /// The system word list and your dictionary; `None` when the system has
    /// no word list, as spell check would then flag every word.
    pub(super) fn load(system: &Path, store: Option<PathBuf>) -> Option<Self> {
        let list = std::fs::read_to_string(system).ok()?;
        let mut speller = Self::from_words(list.lines());
        if let Some(own) = store
            .as_deref()
            .and_then(|path| std::fs::read_to_string(path).ok())
        {
            for word in own.lines().map(str::trim).filter(|word| !word.is_empty()) {
                speller.own.insert(word.to_lowercase());
            }
        }
        speller.store = store;
        Some(speller)
    }

    pub(super) fn from_words<'a>(list: impl IntoIterator<Item = &'a str>) -> Self {
        Self {
            known: list
                .into_iter()
                .map(|word| word.trim().to_lowercase())
                .filter(|word| !word.is_empty())
                .collect(),
            ..Self::default()
        }
    }

    fn has(&self, word: &str) -> bool {
        self.known.contains(word) || self.own.contains(word)
    }

    /// Whether `word` is known, as written or as a plain form of it.
    pub(super) fn knows(&self, word: &str) -> bool {
        // Capitals are acronyms and names spell check leaves alone, as
        // other editors do by default.
        if word.chars().count() < 2 || word.chars().all(|character| !character.is_lowercase()) {
            return true;
        }
        let lower = word.to_lowercase().replace('’', "'");
        let lower = lower
            .strip_suffix("'s")
            .or_else(|| lower.strip_suffix('\''))
            .unwrap_or(&lower);
        if let Some(stem) = ["n't", "'re", "'ll", "'ve", "'d", "'m"]
            .iter()
            .find_map(|ending| lower.strip_suffix(ending))
        {
            // Word lists rarely hold contractions; "can't" and "won't"
            // have no stem of their own.
            return matches!(stem, "ca" | "wo" | "sha") || self.knows(stem);
        }
        self.has(lower) || plain_forms(lower).iter().any(|form| self.has(form))
    }

    /// The words of `text` this list does not know, each once, in order.
    pub(super) fn unknown(&self, text: &str) -> Vec<String> {
        let mut seen = BTreeSet::new();
        words(text)
            .filter(|word| !self.knows(word))
            .filter(|word| seen.insert(word.to_lowercase()))
            .map(str::to_owned)
            .collect()
    }

    /// Adds `word` to your dictionary, and keeps the dictionary.
    pub(super) fn learn(&mut self, word: &str) -> Result<(), String> {
        let word = word.trim().to_lowercase();
        if word.is_empty() || !self.own.insert(word) {
            return Ok(());
        }
        let Some(store) = &self.store else {
            return Ok(());
        };
        let mut text = self.own.iter().cloned().collect::<Vec<_>>().join("\n");
        text.push('\n');
        std::fs::write(store, text).map_err(|error| format!("Could not keep the word: {error}"))
    }
}

/// Plain forms a word may come from: "titles" from "title", "fading" from
/// "fade", "stopped" from "stop".
fn plain_forms(word: &str) -> Vec<String> {
    let mut forms = Vec::new();
    let mut add = |stem: &str, ending: &str| {
        if stem.chars().count() >= 2 {
            forms.push(format!("{stem}{ending}"));
            // A doubled last letter: "stopped", "running".
            let mut chars = stem.chars().rev();
            if let (Some(last), Some(before)) = (chars.next(), chars.next())
                && last == before
                && ending.is_empty()
            {
                forms.push(stem[..stem.len() - last.len_utf8()].to_owned());
            }
        }
    };
    if let Some(stem) = word.strip_suffix("ies") {
        add(stem, "y");
    }
    for suffix in [
        "es", "s", "ed", "d", "ing", "ly", "er", "est", "r", "st", "ness", "ment",
    ] {
        if let Some(stem) = word.strip_suffix(suffix) {
            add(stem, "");
            if matches!(suffix, "ing" | "ed" | "er" | "est") {
                add(stem, "e");
            }
        }
    }
    if let Some(stem) = word.strip_suffix("ily") {
        add(stem, "y");
    }
    forms
}

/// Where your own words are kept.
fn dictionary_store() -> Option<PathBuf> {
    if cfg!(test) {
        return None;
    }
    Some(crate::recent_projects::default_store()?.with_file_name(DICTIONARY_FILE))
}

impl NativeExportRuntime {
    /// The active sequence's titles, for the Layers list.
    pub(super) fn title_layers(&self) -> Vec<TitleLayer> {
        let playhead = self.playhead.get();
        let project = self.project.borrow();
        let Some(sequence) = project.as_ref().and_then(Project::active_sequence) else {
            return Vec::new();
        };
        sequence
            .titles
            .iter()
            .enumerate()
            .map(|(index, title)| {
                let end = title
                    .start
                    .checked_add(title.duration)
                    .unwrap_or(title.start);
                TitleLayer {
                    index,
                    label: graphic_label(title),
                    start: title.start.as_seconds_f64(),
                    end: end.as_seconds_f64(),
                    live: playhead >= title.start && playhead < end,
                }
            })
            .collect()
    }

    /// Runs `check` with the word list, loading it the first time; `None`
    /// when the system has no word list.
    fn with_speller<T>(&self, check: impl FnOnce(&mut Speller) -> T) -> Option<T> {
        let mut list = self.speller.borrow_mut();
        if matches!(*list, WordList::Unloaded) {
            *list = Speller::load(Path::new(SYSTEM_WORDS), dictionary_store())
                .map_or(WordList::Missing, WordList::Ready);
        }
        match &mut *list {
            WordList::Ready(speller) => Some(check(speller)),
            WordList::Unloaded | WordList::Missing => None,
        }
    }

    /// Words spell check does not know in the active sequence's titles and
    /// captions; `None` when spell check is unavailable.
    pub(super) fn misspellings(&self) -> Option<Vec<Misspelling>> {
        let texts: Vec<(String, String)> = {
            let project = self.project.borrow();
            let project = project.as_ref()?;
            let sequence = project.active_sequence()?;
            let titles = sequence
                .titles
                .iter()
                .enumerate()
                .map(|(index, title)| (format!("Title {}", index + 1), title.text.clone()));
            let captions = project
                .captions(sequence.id)
                .iter()
                .enumerate()
                .map(|(index, caption)| (format!("Caption {}", index + 1), caption.text.clone()));
            titles.chain(captions).collect()
        };
        self.with_speller(|speller| {
            texts
                .iter()
                .flat_map(|(place, text)| {
                    speller.unknown(text).into_iter().map(|word| Misspelling {
                        word,
                        place: place.clone(),
                    })
                })
                .collect()
        })
    }

    /// Adds `word` to your dictionary.
    pub(super) fn add_to_dictionary(&self, ui: &PrismStudio, word: &str) {
        match self.with_speller(|speller| speller.learn(word)) {
            Some(Ok(())) => ui.set_feedback(format!("Added “{word}” to your dictionary").into()),
            Some(Err(error)) => ui.set_feedback(error.into()),
            None => {}
        }
    }

    /// Uses `speller` in place of the system word list (tests).
    #[cfg(test)]
    pub(super) fn use_speller(&self, speller: Speller) {
        *self.speller.borrow_mut() = WordList::Ready(speller);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn replace_matches_with_or_without_case() {
        assert_eq!(
            replace_in("Prism and prism", "prism", "Lens", false),
            ("Lens and Lens".to_owned(), 2)
        );
        assert_eq!(
            replace_in("Prism and prism", "prism", "Lens", true),
            ("Prism and Lens".to_owned(), 1)
        );
        assert_eq!(
            replace_in("ÉCOLE école", "école", "x", false),
            ("x x".to_owned(), 2)
        );
        assert_eq!(replace_in("aaa", "aa", "b", true), ("ba".to_owned(), 1));
        assert_eq!(replace_in("abc", "", "x", true), ("abc".to_owned(), 0));
    }

    #[test]
    fn spell_check_knows_plain_forms_and_your_words() {
        let mut speller = Speller::from_words(["title", "fade", "stop", "city", "the", "quick"]);
        for word in [
            "titles", "Fading", "stopped", "cities", "title's", "NASA", "a", "The",
        ] {
            assert!(speller.knows(word), "{word}");
        }
        assert_eq!(
            speller.unknown("The quik titles, the quik Prismz"),
            vec!["quik".to_owned(), "Prismz".to_owned()]
        );
        assert!(speller.learn("Prismz").is_ok());
        assert!(speller.knows("prismz"));
        assert_eq!(
            speller.unknown("quik 2024 can’t stop’d"),
            vec!["quik".to_owned()]
        );
        assert_eq!(speller.unknown("quiks'll"), vec!["quiks'll".to_owned()]);
    }

    #[test]
    fn everyday_words_pass_the_system_word_list() {
        let Some(speller) = Speller::load(Path::new(SYSTEM_WORDS), None) else {
            return;
        };
        let text = "Welcome back! Today we're cooking the quickest dinners, \
                    and I'll show you how the titles fade in smoothly.";
        assert_eq!(speller.unknown(text), Vec::<String>::new());
        assert_eq!(speller.unknown("Welcom to the showw"), ["Welcom", "showw"]);
    }

    #[test]
    fn without_a_system_word_list_spell_check_is_off() {
        assert!(Speller::load(Path::new("/no/such/words"), None).is_none());
    }
}

#[cfg(test)]
#[path = "title_text_tests.rs"]
mod ui_tests;

/// A title's name in lists: its first line, or "Shape" for a shape graphic
/// with no text.
pub(crate) fn graphic_label(title: &prism_project::Title) -> String {
    if title.has_text() {
        title.text.lines().next().unwrap_or_default().to_owned()
    } else {
        crate::i18n::tr("Shape").into_owned()
    }
}
