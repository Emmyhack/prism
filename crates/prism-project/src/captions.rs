//! Captions (`docs/QUESTIONS.md`, "Captions"): timed text on a sequence's
//! caption track, kept per sequence beside its titles. Captions on one
//! sequence never overlap, like clips on a track.

use super::{Project, ProjectError, ProjectValidationError};
use prism_core::{CaptionId, SequenceId};
use prism_timeline::RationalTime;

/// One caption: text shown from `start` for `duration`.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Caption {
    /// Stable caption identifier.
    pub id: CaptionId,
    /// Exact sequence start.
    pub start: RationalTime,
    /// Exact positive duration.
    pub duration: RationalTime,
    /// Non-empty text; lines are separated by `\n`.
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
        Ok(())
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
        }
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
