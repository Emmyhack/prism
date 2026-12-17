//! Caption edits (`docs/QUESTIONS.md`, "Captions"): add, update, delete and
//! replace a sequence's captions, each undoable. Captions on a sequence may
//! not overlap. Caption edits change the active caption track; the track
//! commands add, choose, rename and remove tracks ("Caption tracks").

use super::{CommandError, Event};
use prism_core::{CaptionId, SequenceId};
use prism_project::{Caption, CaptionStyle, CaptionTrackError, Project};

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
    /// Adds an empty caption track after the others and makes it active.
    AddTrack {
        /// Owning sequence.
        sequence_id: SequenceId,
        /// Its name, unique within the sequence.
        name: String,
    },
    /// Makes a caption track active.
    SelectTrack {
        /// Owning sequence.
        sequence_id: SequenceId,
        /// Position of the track.
        index: usize,
    },
    /// Renames a caption track.
    RenameTrack {
        /// Owning sequence.
        sequence_id: SequenceId,
        /// Position of the track.
        index: usize,
        /// The new name, unique within the sequence.
        name: String,
    },
    /// Replaces every caption of one track, active or not, in one step
    /// (a text-based cut applied to every track).
    ReplaceTrack {
        /// Owning sequence.
        sequence_id: SequenceId,
        /// Position of the track.
        index: usize,
        /// The new captions, in any order.
        captions: Vec<Caption>,
    },
    /// Shows a second caption track with the active one in Program and
    /// burn-in, or none.
    ShowTrackWith {
        /// Owning sequence.
        sequence_id: SequenceId,
        /// Position of the track, or none.
        index: Option<usize>,
    },
    /// Sets or clears a caption track's language, an ISO 639-2 code.
    SetTrackLanguage {
        /// Owning sequence.
        sequence_id: SequenceId,
        /// Position of the track.
        index: usize,
        /// Three lowercase letters, such as `eng`, or none.
        language: Option<String>,
    },
    /// Gives a caption track its own style, or `None` to use the
    /// sequence's again.
    SetTrackStyle {
        /// Owning sequence.
        sequence_id: SequenceId,
        /// Position of the track.
        index: usize,
        /// The track's own style, or none.
        style: Option<CaptionStyle>,
    },
    /// Removes a caption track and its captions; a sequence keeps one.
    RemoveTrack {
        /// Owning sequence.
        sequence_id: SequenceId,
        /// Position of the track.
        index: usize,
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
    /// A sequence's caption tracks were added, chosen, renamed, given a
    /// language or style, or removed.
    TracksChanged {
        /// The sequence.
        sequence_id: SequenceId,
        /// Position of the active track afterwards.
        active: usize,
    },
}

fn track_error(error: CaptionTrackError) -> CommandError {
    match error {
        CaptionTrackError::BadName => CommandError::InvalidCaption(
            "a caption track needs a name of its own, up to 60 characters",
        ),
        CaptionTrackError::NotFound => CommandError::InvalidCaption("no such caption track"),
        CaptionTrackError::LastTrack => {
            CommandError::InvalidCaption("a sequence keeps at least one caption track")
        }
        CaptionTrackError::BadStyle => {
            CommandError::InvalidCaption("caption style is out of range")
        }
        CaptionTrackError::BadLanguage => CommandError::InvalidCaption(
            "a caption track language is a three-letter ISO 639-2 code, such as eng",
        ),
    }
}

/// Applies a track command; `None` for caption commands.
fn apply_track(
    project: &mut Project,
    command: &CaptionCommand,
) -> Option<Result<Event, CommandError>> {
    let (sequence_id, result) = match command {
        CaptionCommand::AddTrack { sequence_id, name } => (
            *sequence_id,
            project.add_caption_track(*sequence_id, name).map(|_| ()),
        ),
        CaptionCommand::SelectTrack { sequence_id, index } => (
            *sequence_id,
            project.select_caption_track(*sequence_id, *index),
        ),
        CaptionCommand::RenameTrack {
            sequence_id,
            index,
            name,
        } => (
            *sequence_id,
            project.rename_caption_track(*sequence_id, *index, name),
        ),
        CaptionCommand::RemoveTrack { sequence_id, index } => (
            *sequence_id,
            project.remove_caption_track(*sequence_id, *index),
        ),
        CaptionCommand::ShowTrackWith { sequence_id, index } => (
            *sequence_id,
            project.show_caption_track_with(*sequence_id, *index),
        ),
        CaptionCommand::SetTrackStyle {
            sequence_id,
            index,
            style,
        } => (
            *sequence_id,
            project.set_caption_track_style(*sequence_id, *index, *style),
        ),
        CaptionCommand::SetTrackLanguage {
            sequence_id,
            index,
            language,
        } => (
            *sequence_id,
            project.set_caption_track_language(*sequence_id, *index, language.as_deref()),
        ),
        CaptionCommand::ReplaceTrack {
            sequence_id,
            index,
            captions,
        } => match checked(captions.clone()) {
            Ok(captions) => (
                *sequence_id,
                project.set_track_captions(*sequence_id, *index, captions),
            ),
            Err(error) => return Some(Err(error)),
        },
        _ => return None,
    };
    Some(result.map_err(track_error).map(|()| {
        Event::CaptionChanged(CaptionEvent::TracksChanged {
            sequence_id,
            active: project.caption_track_names(sequence_id).1,
        })
    }))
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
        | CaptionCommand::SetStyle { sequence_id, .. }
        | CaptionCommand::AddTrack { sequence_id, .. }
        | CaptionCommand::SelectTrack { sequence_id, .. }
        | CaptionCommand::RenameTrack { sequence_id, .. }
        | CaptionCommand::RemoveTrack { sequence_id, .. }
        | CaptionCommand::ReplaceTrack { sequence_id, .. }
        | CaptionCommand::ShowTrackWith { sequence_id, .. }
        | CaptionCommand::SetTrackLanguage { sequence_id, .. }
        | CaptionCommand::SetTrackStyle { sequence_id, .. } => *sequence_id,
    };
    if !project.sequences.contains_key(&sequence_id) {
        return Err(CommandError::SequenceNotFound);
    }
    if let Some(result) = apply_track(project, &command) {
        return result;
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
                .chain(project.other_track_captions())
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
        CaptionCommand::AddTrack { .. }
        | CaptionCommand::SelectTrack { .. }
        | CaptionCommand::RenameTrack { .. }
        | CaptionCommand::RemoveTrack { .. }
        | CaptionCommand::ReplaceTrack { .. }
        | CaptionCommand::ShowTrackWith { .. }
        | CaptionCommand::SetTrackLanguage { .. }
        | CaptionCommand::SetTrackStyle { .. } => return Err(CommandError::SequenceNotFound),
    };
    project.set_captions(sequence_id, checked(captions)?);
    Ok(Event::CaptionChanged(event))
}
