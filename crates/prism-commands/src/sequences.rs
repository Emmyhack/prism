//! Renaming and deleting sequences (`docs/QUESTIONS.md`, "Sequence tabs").

use super::{CommandError, Event};
use prism_core::SequenceId;
use prism_project::Project;

pub(super) fn rename_sequence(
    project: &mut Project,
    sequence_id: SequenceId,
    name: String,
) -> Result<Event, CommandError> {
    if name.trim().is_empty() {
        return Err(CommandError::EmptyField { field: "name" });
    }
    project
        .sequences
        .get_mut(&sequence_id)
        .ok_or(CommandError::SequenceNotFound)?
        .name = name;
    Ok(Event::SequenceRenamed { id: sequence_id })
}

pub(super) fn delete_sequence(
    project: &mut Project,
    sequence_id: SequenceId,
) -> Result<Event, CommandError> {
    let sequence = project
        .remove_sequence(sequence_id)
        .ok_or(CommandError::SequenceNotFound)?;
    Ok(Event::SequenceDeleted {
        id: sequence_id,
        clip_count: sequence.tracks.iter().map(|track| track.clips.len()).sum(),
    })
}
