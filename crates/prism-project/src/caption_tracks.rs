//! Several caption tracks per sequence (`docs/QUESTIONS.md`, "Caption
//! tracks"), for example one per language.
//!
//! One track is active: it is the one [`Project::captions`] returns, the one
//! every caption edit, transcription and regroup changes, and the one the
//! Program preview and burn-in draw. The other tracks keep their captions
//! here until they are made active. A sequence with no entry has one track
//! called [`DEFAULT_CAPTION_TRACK`].

#[path = "iso639_2.rs"]
mod iso639_2;

use super::{Caption, CaptionStyle, Project};
use prism_core::SequenceId;
use prism_timeline::RationalTime;
use std::collections::BTreeSet;

/// The name of a sequence's only track until another is added.
pub const DEFAULT_CAPTION_TRACK: &str = "Captions";

/// Longest track name, in characters.
pub const MAX_CAPTION_TRACK_NAME: usize = 60;

/// A named caption track.
#[derive(Clone, Debug, PartialEq)]
pub struct CaptionTrack {
    /// Unique within its sequence, for example a language.
    pub name: String,
    /// The track's language as an ISO 639-2 code (`eng`, `spa`, `fra`),
    /// written into embedded subtitle streams; `None` when not set
    /// (`docs/QUESTIONS.md`, "Caption track languages").
    pub language: Option<String>,
    /// The track's own look, replacing the sequence's caption style for
    /// this track; `None` uses the sequence's (`docs/QUESTIONS.md`,
    /// "Caption track styles").
    pub style: Option<CaptionStyle>,
    /// The track's captions in time order. Empty for the active track in
    /// [`CaptionTracks`]; its captions are the sequence's captions.
    pub captions: Vec<Caption>,
}

/// A sequence's caption tracks and which one is active.
#[derive(Clone, Debug, PartialEq)]
pub struct CaptionTracks {
    /// Every track, in the order shown.
    pub tracks: Vec<CaptionTrack>,
    /// Position of the active track in `tracks`.
    pub active: usize,
    /// Position of a second track shown with the active one in Program
    /// and burn-in (`docs/QUESTIONS.md`, "Two caption tracks at once").
    pub shown_with: Option<usize>,
}

/// Why a caption track change was refused.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CaptionTrackError {
    /// The name is empty, too long or used by another track.
    BadName,
    /// No track at that position.
    NotFound,
    /// A sequence keeps at least one track.
    LastTrack,
    /// A language must be an ISO 639-2 code (see [`language_name`]).
    BadLanguage,
    /// A style setting is out of range.
    BadStyle,
}

impl std::fmt::Display for CaptionTrackError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(match self {
            Self::BadName => "a caption track needs a name of its own, up to 60 characters",
            Self::NotFound => "no such caption track",
            Self::LastTrack => "a sequence keeps at least one caption track",
            Self::BadLanguage => {
                "a caption track language is a three-letter ISO 639-2 code, such as eng"
            }
            Self::BadStyle => "caption style is out of range",
        })
    }
}

impl std::error::Error for CaptionTrackError {}

fn single() -> CaptionTracks {
    CaptionTracks {
        tracks: vec![CaptionTrack {
            name: DEFAULT_CAPTION_TRACK.to_owned(),
            language: None,
            style: None,
            captions: Vec::new(),
        }],
        active: 0,
        shown_with: None,
    }
}

/// Whether `code` has a caption track language's shape: three lowercase
/// ASCII letters, as ISO 639-2 and MP4 subtitle streams use. Projects are
/// checked with this when they open, so a code stored before the list was
/// checked still opens; setting a language needs [`language_name`].
#[must_use]
pub fn is_caption_language(code: &str) -> bool {
    code.len() == 3 && code.bytes().all(|byte| byte.is_ascii_lowercase())
}

/// The English name of an ISO 639-2 language code
/// (`docs/QUESTIONS.md`, "Caption language codes"): a bibliographic or
/// terminologic code from the Library of Congress list, such as `ger` or
/// `deu` for German, or "Local use" for the reserved `qaa` to `qtz`. None
/// for any other text.
#[must_use]
pub fn language_name(code: &str) -> Option<&'static str> {
    if let Ok(found) = iso639_2::CODES.binary_search_by(|(known, _)| (*known).cmp(code)) {
        return Some(iso639_2::CODES[found].1);
    }
    (is_caption_language(code) && ("qaa"..="qtz").contains(&code)).then_some("Local use")
}

impl CaptionTracks {
    /// Whether this is what a sequence without an entry has.
    fn is_default(&self) -> bool {
        self.tracks.len() == 1
            && self.tracks[0].name == DEFAULT_CAPTION_TRACK
            && self.tracks[0].language.is_none()
            && self.tracks[0].style.is_none()
    }

    fn name_is_free(&self, name: &str, except: Option<usize>) -> bool {
        let trimmed = name.trim();
        !trimmed.is_empty()
            && trimmed == name
            && name.chars().count() <= MAX_CAPTION_TRACK_NAME
            && !self.tracks.iter().enumerate().any(|(index, track)| {
                Some(index) != except && track.name.to_lowercase() == name.to_lowercase()
            })
    }
}

impl Project {
    fn tracks_of(&self, sequence_id: SequenceId) -> CaptionTracks {
        self.caption_tracks
            .get(&sequence_id)
            .cloned()
            .unwrap_or_else(single)
    }

    fn store_tracks(&mut self, sequence_id: SequenceId, tracks: CaptionTracks) {
        if tracks.is_default() {
            self.caption_tracks.remove(&sequence_id);
        } else {
            self.caption_tracks.insert(sequence_id, tracks);
        }
    }

    /// A sequence's track names in order, and the active one's position.
    #[must_use]
    pub fn caption_track_names(&self, sequence_id: SequenceId) -> (Vec<String>, usize) {
        let tracks = self.tracks_of(sequence_id);
        (
            tracks.tracks.into_iter().map(|track| track.name).collect(),
            tracks.active,
        )
    }

    /// Every track of a sequence with its captions, the active one included.
    #[must_use]
    pub fn caption_tracks(&self, sequence_id: SequenceId) -> CaptionTracks {
        let mut tracks = self.tracks_of(sequence_id);
        if let Some(track) = tracks.tracks.get_mut(tracks.active) {
            track.captions = self.captions(sequence_id).to_vec();
        }
        tracks
    }

    /// Restores a sequence's tracks as [`Self::caption_tracks`] returned
    /// them; the active track's captions become the sequence's captions.
    /// Commands and restore validate afterwards.
    pub fn set_caption_tracks(&mut self, sequence_id: SequenceId, mut tracks: CaptionTracks) {
        let active = tracks
            .tracks
            .get_mut(tracks.active)
            .map(|track| std::mem::take(&mut track.captions))
            .unwrap_or_default();
        self.set_captions(sequence_id, active);
        self.store_tracks(sequence_id, tracks);
    }

    /// Adds an empty track after the others and makes it active.
    ///
    /// # Errors
    ///
    /// [`CaptionTrackError::BadName`] when the name is empty, too long or
    /// taken.
    pub fn add_caption_track(
        &mut self,
        sequence_id: SequenceId,
        name: &str,
    ) -> Result<usize, CaptionTrackError> {
        let mut tracks = self.caption_tracks(sequence_id);
        if !tracks.name_is_free(name, None) {
            return Err(CaptionTrackError::BadName);
        }
        tracks.tracks.push(CaptionTrack {
            name: name.to_owned(),
            language: None,
            style: None,
            captions: Vec::new(),
        });
        tracks.active = tracks.tracks.len() - 1;
        let active = tracks.active;
        self.set_caption_tracks(sequence_id, tracks);
        Ok(active)
    }

    /// Makes the track at `index` active.
    ///
    /// # Errors
    ///
    /// [`CaptionTrackError::NotFound`] for a position past the last track.
    pub fn select_caption_track(
        &mut self,
        sequence_id: SequenceId,
        index: usize,
    ) -> Result<(), CaptionTrackError> {
        let mut tracks = self.caption_tracks(sequence_id);
        if index >= tracks.tracks.len() {
            return Err(CaptionTrackError::NotFound);
        }
        // Choosing the track shown with the active one swaps the two.
        if tracks.shown_with == Some(index) {
            tracks.shown_with = Some(tracks.active);
        }
        tracks.active = index;
        self.set_caption_tracks(sequence_id, tracks);
        Ok(())
    }

    /// The track shown with the active one, if any.
    #[must_use]
    pub fn caption_track_shown_with(&self, sequence_id: SequenceId) -> Option<usize> {
        self.caption_tracks
            .get(&sequence_id)
            .and_then(|tracks| tracks.shown_with)
    }

    /// The captions of the track shown with the active one, if any.
    #[must_use]
    pub fn shown_with_captions(&self, sequence_id: SequenceId) -> Option<&[Caption]> {
        let tracks = self.caption_tracks.get(&sequence_id)?;
        tracks
            .tracks
            .get(tracks.shown_with?)
            .map(|track| track.captions.as_slice())
    }

    /// Shows the track at `index` with the active one, or none.
    ///
    /// # Errors
    ///
    /// [`CaptionTrackError::NotFound`] for a position past the last track
    /// or the active track's own.
    pub fn show_caption_track_with(
        &mut self,
        sequence_id: SequenceId,
        index: Option<usize>,
    ) -> Result<(), CaptionTrackError> {
        let mut tracks = self.tracks_of(sequence_id);
        if index.is_some_and(|index| index >= tracks.tracks.len() || index == tracks.active) {
            return Err(CaptionTrackError::NotFound);
        }
        tracks.shown_with = index;
        self.store_tracks(sequence_id, tracks);
        Ok(())
    }

    /// Renames the track at `index`.
    ///
    /// # Errors
    ///
    /// [`CaptionTrackError::NotFound`] or [`CaptionTrackError::BadName`].
    pub fn rename_caption_track(
        &mut self,
        sequence_id: SequenceId,
        index: usize,
        name: &str,
    ) -> Result<(), CaptionTrackError> {
        let mut tracks = self.tracks_of(sequence_id);
        if index >= tracks.tracks.len() {
            return Err(CaptionTrackError::NotFound);
        }
        if !tracks.name_is_free(name, Some(index)) {
            return Err(CaptionTrackError::BadName);
        }
        name.clone_into(&mut tracks.tracks[index].name);
        self.store_tracks(sequence_id, tracks);
        Ok(())
    }

    /// Sets or clears the language of the track at `index`.
    ///
    /// # Errors
    ///
    /// [`CaptionTrackError::NotFound`] or [`CaptionTrackError::BadLanguage`].
    pub fn set_caption_track_language(
        &mut self,
        sequence_id: SequenceId,
        index: usize,
        language: Option<&str>,
    ) -> Result<(), CaptionTrackError> {
        let mut tracks = self.tracks_of(sequence_id);
        let track = tracks
            .tracks
            .get_mut(index)
            .ok_or(CaptionTrackError::NotFound)?;
        if language.is_some_and(|code| language_name(code).is_none()) {
            return Err(CaptionTrackError::BadLanguage);
        }
        track.language = language.map(str::to_owned);
        self.store_tracks(sequence_id, tracks);
        Ok(())
    }

    /// The track at `index`'s own style, if it has one.
    #[must_use]
    pub fn caption_track_style(
        &self,
        sequence_id: SequenceId,
        index: usize,
    ) -> Option<CaptionStyle> {
        self.caption_tracks
            .get(&sequence_id)
            .and_then(|tracks| tracks.tracks.get(index)?.style)
    }

    /// Gives the track at `index` its own style, or `None` to use the
    /// sequence's again.
    ///
    /// # Errors
    ///
    /// [`CaptionTrackError::NotFound`] or [`CaptionTrackError::BadStyle`].
    pub fn set_caption_track_style(
        &mut self,
        sequence_id: SequenceId,
        index: usize,
        style: Option<CaptionStyle>,
    ) -> Result<(), CaptionTrackError> {
        let mut tracks = self.tracks_of(sequence_id);
        let track = tracks
            .tracks
            .get_mut(index)
            .ok_or(CaptionTrackError::NotFound)?;
        if style.is_some_and(|style| !style.is_valid()) {
            return Err(CaptionTrackError::BadStyle);
        }
        track.style = style;
        self.store_tracks(sequence_id, tracks);
        Ok(())
    }

    /// Removes the track at `index` with its captions. When it was active,
    /// the track before it (or the new first) becomes active.
    ///
    /// # Errors
    ///
    /// [`CaptionTrackError::NotFound`] or [`CaptionTrackError::LastTrack`].
    pub fn remove_caption_track(
        &mut self,
        sequence_id: SequenceId,
        index: usize,
    ) -> Result<(), CaptionTrackError> {
        let mut tracks = self.caption_tracks(sequence_id);
        if index >= tracks.tracks.len() {
            return Err(CaptionTrackError::NotFound);
        }
        if tracks.tracks.len() == 1 {
            return Err(CaptionTrackError::LastTrack);
        }
        tracks.tracks.remove(index);
        if tracks.active >= index && tracks.active > 0 {
            tracks.active -= 1;
        }
        tracks.shown_with = tracks
            .shown_with
            .and_then(|shown| match shown.cmp(&index) {
                std::cmp::Ordering::Equal => None,
                std::cmp::Ordering::Greater => Some(shown - 1),
                std::cmp::Ordering::Less => Some(shown),
            })
            .filter(|shown| *shown != tracks.active);
        self.set_caption_tracks(sequence_id, tracks);
        Ok(())
    }

    /// Replaces the captions of the track at `index`, active or not.
    /// Commands validate afterwards.
    ///
    /// # Errors
    ///
    /// [`CaptionTrackError::NotFound`] for a position past the last track.
    pub fn set_track_captions(
        &mut self,
        sequence_id: SequenceId,
        index: usize,
        captions: Vec<Caption>,
    ) -> Result<(), CaptionTrackError> {
        let mut tracks = self.caption_tracks(sequence_id);
        let track = tracks
            .tracks
            .get_mut(index)
            .ok_or(CaptionTrackError::NotFound)?;
        track.captions = captions;
        self.set_caption_tracks(sequence_id, tracks);
        Ok(())
    }

    /// Changes the captions of every track that is not active, for edits
    /// that move all of a sequence's captions (ripple and text-based cuts).
    ///
    /// # Errors
    ///
    /// Passes on the first error `change` returns; nothing is changed then.
    pub fn change_other_caption_tracks<E>(
        &mut self,
        sequence_id: SequenceId,
        mut change: impl FnMut(Vec<Caption>) -> Result<Vec<Caption>, E>,
    ) -> Result<(), E> {
        let Some(mut tracks) = self.caption_tracks.get(&sequence_id).cloned() else {
            return Ok(());
        };
        let active = tracks.active;
        for (index, track) in tracks.tracks.iter_mut().enumerate() {
            if index != active {
                let mut captions = change(std::mem::take(&mut track.captions))?;
                captions.sort_by(|a, b| (a.start, a.id).cmp(&(b.start, b.id)));
                track.captions = captions;
            }
        }
        self.caption_tracks.insert(sequence_id, tracks);
        Ok(())
    }

    /// Every caption of a sequence's tracks that are not active.
    pub fn other_track_captions(&self) -> impl Iterator<Item = &Caption> {
        self.caption_tracks.values().flat_map(|tracks| {
            tracks
                .tracks
                .iter()
                .enumerate()
                .filter(move |(index, _)| *index != tracks.active)
                .flat_map(|(_, track)| track.captions.iter())
        })
    }

    /// Sequences that have more than the default track, for persistence.
    #[must_use]
    pub const fn all_caption_tracks(
        &self,
    ) -> &std::collections::BTreeMap<SequenceId, CaptionTracks> {
        &self.caption_tracks
    }

    pub(super) fn validate_caption_tracks(&self) -> Result<(), &'static str> {
        let mut seen: BTreeSet<_> = self
            .all_captions()
            .values()
            .flatten()
            .map(|caption| caption.id)
            .collect();
        for (sequence_id, tracks) in &self.caption_tracks {
            if !self.sequences.contains_key(sequence_id) {
                return Err("caption tracks reference a missing sequence");
            }
            if tracks.active >= tracks.tracks.len() {
                return Err("the active caption track is missing");
            }
            if tracks
                .shown_with
                .is_some_and(|shown| shown >= tracks.tracks.len() || shown == tracks.active)
            {
                return Err("the caption track shown with the active one is missing");
            }
            for (index, track) in tracks.tracks.iter().enumerate() {
                if !tracks.name_is_free(&track.name, Some(index)) {
                    return Err("caption tracks need distinct names of up to 60 characters");
                }
                if track
                    .language
                    .as_deref()
                    .is_some_and(|code| !is_caption_language(code))
                {
                    return Err("a caption track language is a three-letter ISO 639-2 code");
                }
                if track.style.is_some_and(|style| !style.is_valid()) {
                    return Err("a caption track style is out of range");
                }
                if index == tracks.active && !track.captions.is_empty() {
                    return Err("the active caption track keeps its captions on the sequence");
                }
                let mut previous_end: Option<RationalTime> = None;
                for caption in &track.captions {
                    if !caption.is_valid() {
                        return Err(
                            "a caption needs text, a start at or after 0 and a positive length",
                        );
                    }
                    if !seen.insert(caption.id) {
                        return Err("two captions share an ID");
                    }
                    if previous_end.is_some_and(|end| caption.start < end) {
                        return Err("captions overlap or are out of order");
                    }
                    previous_end = caption.end().ok();
                }
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Sequence;
    use prism_core::CaptionId;

    fn caption(start: i64, text: &str) -> Caption {
        Caption {
            id: CaptionId::new(),
            start: RationalTime::from_integer(start),
            duration: RationalTime::from_integer(1),
            text: text.to_owned(),
            words: Vec::new(),
            style: None,
            speaker: None,
        }
    }

    fn sequence(project: &mut Project) -> SequenceId {
        let id = SequenceId::new();
        project.sequences.insert(
            id,
            Sequence {
                id,
                name: "Main".to_owned(),
                tracks: Vec::new(),
                markers: Vec::new(),
                titles: Vec::new(),
                transitions: Vec::new(),
            },
        );
        id
    }

    fn texts(captions: &[Caption]) -> Vec<&str> {
        captions.iter().map(|c| c.text.as_str()).collect()
    }

    #[test]
    fn tracks_switch_rename_and_remove_while_edits_reach_the_active_one()
    -> Result<(), Box<dyn std::error::Error>> {
        let mut project = Project::new("Tracks");
        let id = sequence(&mut project);
        project.set_captions(id, vec![caption(0, "Hello")]);
        assert_eq!(
            project.caption_track_names(id),
            (vec![DEFAULT_CAPTION_TRACK.to_owned()], 0)
        );
        assert!(project.all_caption_tracks().is_empty());

        assert_eq!(project.add_caption_track(id, "Français")?, 1);
        assert!(project.captions(id).is_empty(), "the new track is active");
        project.set_captions(id, vec![caption(0, "Bonjour")]);
        assert_eq!(
            project.add_caption_track(id, "captions"),
            Err(CaptionTrackError::BadName),
            "names are unique regardless of case"
        );
        assert_eq!(
            project.add_caption_track(id, " x"),
            Err(CaptionTrackError::BadName)
        );
        project.validate()?;

        project.select_caption_track(id, 0)?;
        assert_eq!(texts(project.captions(id)), ["Hello"]);
        let all = project.caption_tracks(id);
        assert_eq!(texts(&all.tracks[1].captions), ["Bonjour"]);

        // Edits that move every track reach the others too.
        project.change_other_caption_tracks(id, |mut captions| {
            for caption in &mut captions {
                caption.start = RationalTime::from_integer(5);
            }
            Ok::<_, CaptionTrackError>(captions)
        })?;
        assert_eq!(
            project.caption_tracks(id).tracks[1].captions[0].start,
            RationalTime::from_integer(5)
        );
        assert_eq!(project.other_track_captions().count(), 1);

        // A second track shows with the active one; choosing it swaps them.
        project.show_caption_track_with(id, Some(1))?;
        assert_eq!(
            project.shown_with_captions(id).map(texts),
            Some(vec!["Bonjour"])
        );
        assert_eq!(
            project.show_caption_track_with(id, Some(0)),
            Err(CaptionTrackError::NotFound),
            "not the active track itself"
        );
        project.select_caption_track(id, 1)?;
        assert_eq!(project.caption_track_shown_with(id), Some(0));
        project.select_caption_track(id, 0)?;
        assert_eq!(project.caption_track_shown_with(id), Some(1));
        project.validate()?;

        project.rename_caption_track(id, 0, "English")?;
        assert_eq!(
            project.caption_track_names(id).0,
            ["English".to_owned(), "Français".to_owned()]
        );
        project.remove_caption_track(id, 0)?;
        assert_eq!(
            project.caption_track_shown_with(id),
            None,
            "it became active"
        );
        assert_eq!(
            project.caption_track_names(id),
            (vec!["Français".to_owned()], 0)
        );
        assert_eq!(texts(project.captions(id)), ["Bonjour"]);
        assert_eq!(
            project.remove_caption_track(id, 0),
            Err(CaptionTrackError::LastTrack)
        );
        project.validate()?;
        Ok(())
    }

    #[test]
    fn track_languages_are_iso_codes_and_survive_switching()
    -> Result<(), Box<dyn std::error::Error>> {
        let mut project = Project::new("Tracks");
        let id = sequence(&mut project);
        assert_eq!(project.caption_tracks(id).tracks[0].language, None);
        project.set_caption_track_language(id, 0, Some("eng"))?;
        assert!(
            project.all_caption_tracks().contains_key(&id),
            "a language alone is stored"
        );
        for bad in ["en", "ENG", "en1", "engl", "", "xyz", "qua", "qta "] {
            assert_eq!(
                project.set_caption_track_language(id, 0, Some(bad)),
                Err(CaptionTrackError::BadLanguage)
            );
        }
        assert_eq!(
            project.set_caption_track_language(id, 1, Some("spa")),
            Err(CaptionTrackError::NotFound)
        );
        project.add_caption_track(id, "Español")?;
        project.set_caption_track_language(id, 1, Some("spa"))?;
        project.select_caption_track(id, 0)?;
        for (code, name) in [
            ("ger", "German"),
            ("deu", "German"),
            ("yor", "Yoruba"),
            ("zxx", "No linguistic content"),
            ("qaa", "Local use"),
            ("qtz", "Local use"),
        ] {
            assert_eq!(language_name(code), Some(name), "{code}");
        }
        assert!(
            iso639_2::CODES.windows(2).all(|pair| pair[0].0 < pair[1].0),
            "the table is sorted for the binary search"
        );
        let languages: Vec<_> = project
            .caption_tracks(id)
            .tracks
            .into_iter()
            .map(|track| track.language)
            .collect();
        assert_eq!(languages, [Some("eng".to_owned()), Some("spa".to_owned())]);
        project.validate()?;
        project.remove_caption_track(id, 1)?;
        project.set_caption_track_language(id, 0, None)?;
        assert!(
            project.all_caption_tracks().is_empty(),
            "back to the default"
        );
        Ok(())
    }

    #[test]
    fn caption_ids_stay_unique_across_tracks() -> Result<(), Box<dyn std::error::Error>> {
        let mut project = Project::new("Tracks");
        let id = sequence(&mut project);
        let shared = caption(0, "Same");
        project.set_captions(id, vec![shared.clone()]);
        project.add_caption_track(id, "Copy")?;
        project.set_captions(id, vec![shared]);
        assert!(project.validate().is_err());
        Ok(())
    }
}
