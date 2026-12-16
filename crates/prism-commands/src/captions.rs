//! Caption edits (`docs/QUESTIONS.md`, "Captions"): add, update, delete and
//! replace a sequence's captions, each undoable. Captions on a sequence may
//! not overlap.

use super::{CommandError, Event};
use prism_core::{CaptionId, SequenceId};
use prism_project::{Caption, CaptionStyle, Project};

/// A caption change, wrapped by [`super::Command::Caption`].
#[derive(Clone, Debug)]
pub enum CaptionCommand {
    /// Adds a caption with a new ID.
    Add {
        /// Owning sequence.
        sequence_id: SequenceId,
        /// The caption.
        caption: Caption,
    },
    /// Replaces a caption with the same ID (text and timing).
    Update {
        /// Owning sequence.
        sequence_id: SequenceId,
        /// The new value.
        caption: Caption,
    },
    /// Removes a caption.
    Delete {
        /// Owning sequence.
        sequence_id: SequenceId,
        /// Caption to remove.
        caption_id: CaptionId,
    },
    /// Replaces every caption of a sequence (an SRT import), in one step.
    Replace {
        /// Owning sequence.
        sequence_id: SequenceId,
        /// The new captions, in any order.
        captions: Vec<Caption>,
    },
    /// Sets how a sequence's captions look; `None` returns to the standard
    /// look (`docs/QUESTIONS.md`, "Caption styles").
    SetStyle {
        /// Owning sequence.
        sequence_id: SequenceId,
        /// The style, or none for the standard one.
        style: Option<CaptionStyle>,
    },
}

/// What a [`CaptionCommand`] changed.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum CaptionEvent {
    /// A caption was added.
    Added {
        /// New caption.
        id: CaptionId,
    },
    /// A caption was updated.
    Updated {
        /// Updated caption.
        id: CaptionId,
    },
    /// A caption was removed.
    Deleted {
        /// Removed caption.
        id: CaptionId,
    },
    /// A sequence's captions were replaced.
    Replaced {
        /// How many captions it now has.
        count: usize,
    },
    /// A sequence's caption style was set or cleared.
    Styled {
        /// The sequence.
        sequence_id: SequenceId,
    },
}

/// Sorts `captions` by time and checks each is valid and none overlap.
fn checked(mut captions: Vec<Caption>) -> Result<Vec<Caption>, CommandError> {
    captions.sort_by(|a, b| (a.start, a.id).cmp(&(b.start, b.id)));
    let mut previous_end = None;
    for caption in &captions {
        if !caption.is_valid() {
            return Err(CommandError::InvalidCaption(
                "a caption needs text, a start at or after 0 and a positive length",
            ));
        }
        if previous_end.is_some_and(|end| caption.start < end) {
            return Err(CommandError::InvalidCaption("captions may not overlap"));
        }
        previous_end = caption.end().ok();
    }
    Ok(captions)
}

pub(super) fn apply(project: &mut Project, command: CaptionCommand) -> Result<Event, CommandError> {
    let sequence_id = match &command {
        CaptionCommand::Add { sequence_id, .. }
        | CaptionCommand::Update { sequence_id, .. }
        | CaptionCommand::Delete { sequence_id, .. }
        | CaptionCommand::Replace { sequence_id, .. }
        | CaptionCommand::SetStyle { sequence_id, .. } => *sequence_id,
    };
    if !project.sequences.contains_key(&sequence_id) {
        return Err(CommandError::SequenceNotFound);
    }
    if let CaptionCommand::SetStyle { style, .. } = command {
        if style.is_some_and(|style| !style.is_valid()) {
            return Err(CommandError::InvalidCaption(
                "caption style is out of range",
            ));
        }
        project.set_caption_style(sequence_id, style);
        return Ok(Event::CaptionChanged(CaptionEvent::Styled { sequence_id }));
    }
    let mut captions = project.captions(sequence_id).to_vec();
    let event = match command {
        CaptionCommand::Add { caption, .. } => {
            let id = caption.id;
            let in_use = project
                .all_captions()
                .values()
                .flatten()
                .any(|existing| existing.id == id);
            if in_use {
                return Err(CommandError::DuplicateId);
            }
            captions.push(caption);
            CaptionEvent::Added { id }
        }
        CaptionCommand::Update { caption, .. } => {
            let id = caption.id;
            let slot = captions
                .iter_mut()
                .find(|existing| existing.id == id)
                .ok_or(CommandError::CaptionNotFound)?;
            *slot = caption;
            CaptionEvent::Updated { id }
        }
        CaptionCommand::Delete { caption_id, .. } => {
            let before = captions.len();
            captions.retain(|existing| existing.id != caption_id);
            if captions.len() == before {
                return Err(CommandError::CaptionNotFound);
            }
            CaptionEvent::Deleted { id: caption_id }
        }
        CaptionCommand::Replace {
            captions: replacement,
            ..
        } => {
            let count = replacement.len();
            captions = replacement;
            CaptionEvent::Replaced { count }
        }
        CaptionCommand::SetStyle { sequence_id, .. } => CaptionEvent::Styled { sequence_id },
    };
    project.set_captions(sequence_id, checked(captions)?);
    Ok(Event::CaptionChanged(event))
}
