//! Captions (`docs/QUESTIONS.md`, "Captions"): timed text on a sequence's
//! caption track, kept per sequence beside its titles. Captions on one
//! sequence never overlap, like clips on a track.

use super::{CaptionStyle, Project, ProjectError, ProjectValidationError};
use prism_core::{CaptionId, SequenceId};
use prism_timeline::RationalTime;

/// One caption: text shown from `start` for `duration`.
#[derive(Clone, Debug, PartialEq)]
pub struct Caption {
    /// Stable caption identifier.
    pub id: CaptionId,
    /// Exact sequence start.
    pub start: RationalTime,
    /// Exact positive duration.
    pub duration: RationalTime,
    /// Non-empty text; lines are separated by `\n`.
    pub text: String,
    /// When each word is spoken, from speech recognition; empty when the
    /// timing is not known (imported or typed captions).
    pub words: Vec<CaptionWord>,
    /// The caption's own look, replacing its track's and the sequence's;
    /// `None` uses theirs (`docs/QUESTIONS.md`, "Caption styles for one
    /// caption").
    pub style: Option<CaptionStyle>,
    /// Who says it, such as "Speaker 1" or a name the user gave
    /// (`docs/QUESTIONS.md`, "Speaker identification (#720)").
    pub speaker: Option<String>,
}

/// Longest speaker name, in characters.
pub const MAX_SPEAKER_NAME: usize = 64;

/// Whether `name` can name a speaker: not blank, on one line, at most
/// [`MAX_SPEAKER_NAME`] characters.
#[must_use]
pub fn speaker_is_valid(name: &str) -> bool {
    !name.trim().is_empty() && !name.contains('\n') && name.chars().count() <= MAX_SPEAKER_NAME
}

/// One recognised word of a caption, timed from the caption's start.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CaptionWord {
    /// From the caption's start, at or after 0.
    pub offset: RationalTime,
    /// Positive length, ending within the caption.
    pub duration: RationalTime,
    /// The word as recognised, with its punctuation.
    pub text: String,
}

impl Caption {
    /// Where the caption ends.
    ///
    /// # Errors
    ///
    /// Returns a time error when the end is not representable.
    pub fn end(&self) -> Result<RationalTime, prism_timeline::TimeError> {
        self.start.checked_add(self.duration)
    }

    /// Whether the times and text are valid on their own.
    #[must_use]
    pub fn is_valid(&self) -> bool {
        self.start.is_non_negative()
            && self.duration.is_positive()
            && !self.text.trim().is_empty()
            && self.end().is_ok()
            && self.words_are_valid()
            && self.style.is_none_or(|style| style.is_valid())
            && self.speaker.as_deref().is_none_or(speaker_is_valid)
    }

    /// The caption with `text`. A correction with the same number of words
    /// keeps their timing under the new spellings; otherwise the timing is
    /// dropped.
    #[must_use]
    pub fn retexted(mut self, text: &str) -> Self {
        let words: Vec<&str> = text.split_whitespace().collect();
        if words.len() == self.words.len() {
            for (word, new) in self.words.iter_mut().zip(words) {
                new.clone_into(&mut word.text);
            }
        } else {
            self.words.clear();
        }
        text.clone_into(&mut self.text);
        self
    }

    /// The caption moved to `start` and `duration`; words keep their place
    /// in the sequence, and those that no longer fit inside are dropped.
    #[must_use]
    pub fn retimed(mut self, start: RationalTime, duration: RationalTime) -> Self {
        let old = self.start;
        self.words = std::mem::take(&mut self.words)
            .into_iter()
            .filter_map(|mut word| {
                word.offset = old
                    .checked_add(word.offset)
                    .and_then(|at| at.checked_sub(start))
                    .ok()?;
                let end = word.offset.checked_add(word.duration).ok()?;
                (word.offset.is_non_negative() && end <= duration).then_some(word)
            })
            .collect();
        self.start = start;
        self.duration = duration;
        self
    }

    /// Splits the caption at `at` (inside it) into this one and one with
    /// `id`. With word timing, each part takes the words spoken in it as its
    /// text; without, both keep the whole text.
    #[must_use]
    pub fn split_at(&self, at: RationalTime, id: CaptionId) -> Option<(Self, Self)> {
        let end = self.end().ok()?;
        if at <= self.start || at >= end {
            return None;
        }
        let first = self
            .clone()
            .retimed(self.start, at.checked_sub(self.start).ok()?);
        let mut second = self.clone().retimed(at, end.checked_sub(at).ok()?);
        second.id = id;
        let text = |caption: &Self| {
            caption
                .words
                .iter()
                .map(|word| word.text.as_str())
                .collect::<Vec<_>>()
                .join(" ")
        };
        let (mut first, mut second) = (first, second);
        if !self.words.is_empty() {
            for part in [&mut first, &mut second] {
                let words = text(part);
                if words.is_empty() {
                    part.text.clone_from(&self.text);
                } else {
                    part.text = words;
                }
            }
        }
        Some((first, second))
    }

    /// This caption joined with `next`, which starts where it ends.
    #[must_use]
    pub fn merged(mut self, next: &Self) -> Option<Self> {
        let offset = self.duration;
        self.duration = self.duration.checked_add(next.duration).ok()?;
        if self.text != next.text {
            self.text.push('\n');
            self.text.push_str(&next.text);
        }
        if self.words.is_empty() || next.words.is_empty() {
            self.words.clear();
        } else {
            for word in &next.words {
                self.words.push(CaptionWord {
                    offset: offset.checked_add(word.offset).ok()?,
                    ..word.clone()
                });
            }
        }
        Some(self)
    }

    /// Words in order, each with text, inside the caption.
    fn words_are_valid(&self) -> bool {
        let mut previous = RationalTime::ZERO;
        self.words.iter().all(|word| {
            let end = word.offset.checked_add(word.duration).ok();
            let fits = word.offset >= previous
                && word.duration.is_positive()
                && !word.text.trim().is_empty()
                && end.is_some_and(|end| end <= self.duration);
            if let Some(end) = end {
                previous = end;
            }
            fits
        })
    }
}

impl Project {
    /// A sequence's captions in time order.
    #[must_use]
    pub fn captions(&self, sequence_id: SequenceId) -> &[Caption] {
        self.captions.get(&sequence_id).map_or(&[], Vec::as_slice)
    }

    /// Every sequence's captions, for persistence.
    #[must_use]
    pub const fn all_captions(&self) -> &std::collections::BTreeMap<SequenceId, Vec<Caption>> {
        &self.captions
    }

    /// Replaces a sequence's captions, kept in time order. Commands validate
    /// before commit.
    pub fn set_captions(&mut self, sequence_id: SequenceId, mut captions: Vec<Caption>) {
        captions.sort_by(|a, b| (a.start, a.id).cmp(&(b.start, b.id)));
        if captions.is_empty() {
            self.captions.remove(&sequence_id);
        } else {
            self.captions.insert(sequence_id, captions);
        }
    }

    pub(super) fn validate_captions(&self) -> Result<(), ProjectError> {
        let fail =
            |reason| -> ProjectError { ProjectValidationError::InvalidCaption { reason }.into() };
        let mut seen = std::collections::BTreeSet::new();
        for (sequence_id, captions) in &self.captions {
            if !self.sequences.contains_key(sequence_id) {
                return Err(fail("captions reference a missing sequence"));
            }
            let mut previous_end: Option<RationalTime> = None;
            for caption in captions {
                if !caption.is_valid() {
                    return Err(fail(
                        "a caption needs text, a start at or after 0 and a positive length",
                    ));
                }
                if !seen.insert(caption.id) {
                    return Err(fail("two captions share an ID"));
                }
                if previous_end.is_some_and(|end| caption.start < end) {
                    return Err(fail("captions overlap or are out of order"));
                }
                previous_end = caption.end().ok();
            }
        }
        self.validate_caption_tracks().map_err(fail)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Sequence;

    fn caption(start: i64, duration: i64, text: &str) -> Caption {
        Caption {
            id: CaptionId::new(),
            start: RationalTime::from_integer(start),
            duration: RationalTime::from_integer(duration),
            text: text.to_owned(),
            words: Vec::new(),
            style: None,
            speaker: None,
        }
    }

    #[test]
    fn word_timing_follows_edits_splits_and_merges() {
        let word = |offset, text: &str| CaptionWord {
            offset: RationalTime::from_integer(offset),
            duration: RationalTime::from_integer(1),
            text: text.to_owned(),
        };
        let mut timed = caption(10, 4, "one two three");
        timed.words = vec![word(0, "one"), word(1, "two"), word(3, "three")];
        let fixed = timed.clone().retexted("one too three");
        assert_eq!(fixed.words[1].text, "too");
        assert!(timed.clone().retexted("one two").words.is_empty());
        let moved = timed.clone().retimed(
            RationalTime::from_integer(11),
            RationalTime::from_integer(3),
        );
        assert_eq!(moved.words.len(), 2, "one no longer fits");
        assert_eq!(moved.words[0].offset, RationalTime::ZERO);
        let (left, right) = timed
            .split_at(RationalTime::from_integer(12), CaptionId::new())
            .unwrap_or_else(|| (timed.clone(), timed.clone()));
        assert_eq!(
            (left.text.as_str(), right.text.as_str()),
            ("one two", "three")
        );
        assert_eq!(right.words[0].offset, RationalTime::from_integer(1));
        let joined = left.merged(&right).unwrap_or_else(|| timed.clone());
        assert_eq!(joined.words, timed.words);
        assert!(joined.is_valid());
    }

    #[test]
    fn captions_stay_in_order_and_may_not_overlap() {
        let mut project = Project::new("Captions");
        let sequence_id = SequenceId::new();
        project.sequences.insert(
            sequence_id,
            Sequence {
                id: sequence_id,
                name: "Main".to_owned(),
                tracks: Vec::new(),
                markers: Vec::new(),
                titles: Vec::new(),
                transitions: Vec::new(),
            },
        );
        project.set_captions(
            sequence_id,
            vec![caption(3, 2, "Second"), caption(0, 3, "First")],
        );
        assert_eq!(project.captions(sequence_id)[0].text, "First");
        assert!(project.validate().is_ok(), "touching captions are fine");
        project.set_captions(
            sequence_id,
            vec![caption(0, 3, "First"), caption(2, 2, "Overlap")],
        );
        assert!(project.validate().is_err());
        project.set_captions(sequence_id, vec![caption(0, 3, " ")]);
        assert!(project.validate().is_err(), "empty text");
        project.set_captions(sequence_id, Vec::new());
        assert!(project.captions(sequence_id).is_empty());
    }
}
