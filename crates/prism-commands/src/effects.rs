//! Video clip effects (`docs/QUESTIONS.md`, "Video effects"). One command
//! replaces a clip's whole stack, so applying, reordering, bypassing,
//! resetting and removing are each one undoable step.

use super::operations::{ensure_track_editable, find_track_mut};
use super::{CommandError, Event};
use prism_core::{ClipId, SequenceId, TrackId};
use prism_project::{MAX_CLIP_EFFECTS, Project, TrackKind, VideoEffect};

/// Replaces a video clip's effects; an empty list removes them.
pub(super) fn set_clip_effects(
    project: &mut Project,
    sequence_id: SequenceId,
    track_id: TrackId,
    clip_id: ClipId,
    effects: Vec<VideoEffect>,
) -> Result<Event, CommandError> {
    let track = find_track_mut(project, sequence_id, track_id)?;
    ensure_track_editable(track)?;
    if track.kind != TrackKind::Video {
        return Err(CommandError::InvalidClipEffects(
            "effects apply to video clips",
        ));
    }
    if !track.clips.iter().any(|clip| clip.id == clip_id) {
        return Err(CommandError::ClipNotFound);
    }
    if effects.len() > MAX_CLIP_EFFECTS {
        return Err(CommandError::InvalidClipEffects(
            "a clip can carry at most 16 effects",
        ));
    }
    if effects.iter().any(|effect| !effect.kind.is_valid()) {
        return Err(CommandError::InvalidClipEffects(
            "an effect setting is out of range",
        ));
    }
    if effects.iter().any(|effect| !effect.is_valid()) {
        return Err(CommandError::InvalidClipEffects(
            "only a Mask or Path Mask can limit the next effect",
        ));
    }
    project.set_clip_effects(clip_id, effects);
    Ok(Event::ClipEffectsChanged { id: clip_id })
}

/// Replaces an audio clip's effect stack (`docs/QUESTIONS.md`, "Audio clip
/// effects"); an empty list removes it.
pub(super) fn set_clip_audio_effects(
    project: &mut Project,
    sequence_id: SequenceId,
    track_id: TrackId,
    clip_id: ClipId,
    effects: Vec<prism_project::AudioEffect>,
) -> Result<Event, CommandError> {
    let track = find_track_mut(project, sequence_id, track_id)?;
    ensure_track_editable(track)?;
    if track.kind != TrackKind::Audio {
        return Err(CommandError::InvalidClipEffects(
            "audio effects apply to audio clips",
        ));
    }
    if !track.clips.iter().any(|clip| clip.id == clip_id) {
        return Err(CommandError::ClipNotFound);
    }
    if effects.len() > prism_project::MAX_CLIP_AUDIO_EFFECTS {
        return Err(CommandError::InvalidClipEffects(
            "a clip can carry at most 8 audio effects",
        ));
    }
    if effects.iter().any(|effect| !effect.kind.is_valid()) {
        return Err(CommandError::InvalidClipEffects(
            "an audio effect setting is out of range",
        ));
    }
    let old = project.clip_audio_effects(clip_id);
    let kept = project
        .clip_keyframes(clip_id)
        .iter()
        .copied()
        .filter(|key| {
            let prism_project::AnimatedProperty::Effect { effect, .. } = key.property else {
                return true;
            };
            let index = usize::from(effect);
            old.get(index)
                .zip(effects.get(index))
                .is_some_and(|(before, after)| {
                    std::mem::discriminant(&before.kind) == std::mem::discriminant(&after.kind)
                })
        })
        .collect();
    project.set_clip_keyframes(clip_id, kept);
    project.set_clip_audio_effects(clip_id, effects);
    Ok(Event::ClipEffectsChanged { id: clip_id })
}
