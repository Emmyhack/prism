//! Nested sequences (`docs/QUESTIONS.md`, "Nested sequences").

use super::{CommandError, Event};
use prism_core::{MediaAssetId, SequenceId};
use prism_project::{
    ADJUSTMENT_LAYER_SCHEME, MediaAsset, NESTED_SEQUENCE_SCHEME, Project, adjustment_layer_path,
    nested_sequence_path,
};

/// Adds the media asset that lets clips show `sequence_id` inside other
/// sequences. Each sequence has at most one.
pub(super) fn nest_sequence(
    project: &mut Project,
    id: MediaAssetId,
    sequence_id: SequenceId,
) -> Result<Event, CommandError> {
    if !project.sequences.contains_key(&sequence_id) {
        return Err(CommandError::SequenceNotFound);
    }
    if project.media.contains_key(&id) {
        return Err(CommandError::DuplicateId);
    }
    if project.nest_of_sequence(sequence_id).is_some() {
        return Err(CommandError::DuplicateMediaPath);
    }
    project.media.insert(
        id,
        MediaAsset {
            id,
            source_path: nested_sequence_path(sequence_id),
            proxy_path: None,
            proxy_source_fingerprint: None,
        },
    );
    Ok(Event::SequenceNested { id, sequence_id })
}

/// Refuses a media path in the nested-sequence or adjustment-layer form:
/// those are made with `NestSequence` and `AddAdjustmentLayer`, never
/// imported or relinked.
pub(super) fn refuse_nest_path(path: &str) -> Result<(), CommandError> {
    if path.starts_with(NESTED_SEQUENCE_SCHEME) {
        return Err(CommandError::InvalidNest(
            "nested sequences are made with NestSequence, not imported",
        ));
    }
    if path.starts_with(ADJUSTMENT_LAYER_SCHEME) {
        return Err(CommandError::InvalidAdjustmentLayer(
            "adjustment layers are made with AddAdjustmentLayer, not imported",
        ));
    }
    Ok(())
}

/// Adds an adjustment layer asset (`docs/QUESTIONS.md`, "Adjustment
/// layers"): media with no picture whose clips apply their effects to the
/// tracks beneath.
pub(super) fn add_adjustment_layer(
    project: &mut Project,
    id: MediaAssetId,
) -> Result<Event, CommandError> {
    if project.media.contains_key(&id) {
        return Err(CommandError::DuplicateId);
    }
    project.media.insert(
        id,
        MediaAsset {
            id,
            source_path: adjustment_layer_path(id),
            proxy_path: None,
            proxy_source_fingerprint: None,
        },
    );
    Ok(Event::AdjustmentLayerAdded { id })
}

/// Refuses to relink or proxy a nested sequence or an adjustment layer.
pub(super) fn refuse_nest_media(
    project: &Project,
    media_id: MediaAssetId,
) -> Result<(), CommandError> {
    if project.is_adjustment_media(media_id) {
        return Err(CommandError::InvalidAdjustmentLayer(
            "an adjustment layer has no file to relink or proxy",
        ));
    }
    if project
        .media
        .get(&media_id)
        .is_some_and(MediaAsset::is_nested_sequence)
    {
        return Err(CommandError::InvalidNest(
            "a nested sequence has no file to relink or proxy",
        ));
    }
    Ok(())
}

/// Before a sequence is deleted: refuses while clips nest it, and otherwise
/// removes its unused nest asset.
pub(super) fn release_nest(
    project: &mut Project,
    sequence_id: SequenceId,
) -> Result<(), CommandError> {
    if let Some(nest) = project.nest_of_sequence(sequence_id) {
        if project.media_in_use(nest) {
            return Err(CommandError::InvalidNest(
                "the sequence is nested in another; remove those clips first",
            ));
        }
        project.media.remove(&nest);
    }
    Ok(())
}
