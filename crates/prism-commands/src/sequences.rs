//! Renaming, duplicating and deleting sequences (`docs/QUESTIONS.md`, "Sequence tabs").

use super::{CommandError, Event};
use prism_core::SequenceId;
use prism_project::{DuplicateSequenceError, Project};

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
    super::nesting::release_nest(project, sequence_id)?;
    let sequence = project
        .remove_sequence(sequence_id)
        .ok_or(CommandError::SequenceNotFound)?;
    Ok(Event::SequenceDeleted {
        id: sequence_id,
        clip_count: sequence.tracks.iter().map(|track| track.clips.len()).sum(),
    })
}

pub(super) fn duplicate_sequence(
    project: &mut Project,
    sequence_id: SequenceId,
    id: SequenceId,
    name: String,
) -> Result<Event, CommandError> {
    if name.trim().is_empty() {
        return Err(CommandError::EmptyField { field: "name" });
    }
    let clip_count =
        project
            .duplicate_sequence(sequence_id, id, name)
            .map_err(|error| match error {
                DuplicateSequenceError::NotFound => CommandError::SequenceNotFound,
                DuplicateSequenceError::IdTaken => CommandError::DuplicateId,
            })?;
    Ok(Event::SequenceDuplicated {
        source_id: sequence_id,
        id,
        clip_count,
    })
}
