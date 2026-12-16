//! What one audio clip holds (`docs/QUESTIONS.md`, "Automatic audio
//! types"): its source as the mix decodes it, before its own effects, so
//! cleanup on the clip does not change how it is heard.

use super::clip_loudness::{clip_alone, neutral_faders};
use super::mix_export::render_range;
use super::{ExportCancellation, ExportError};
use prism_audio::{AudioKindDetector, AudioTraits};
use prism_core::{ClipId, SequenceId};
use prism_project::Project;
use std::path::Path;

/// How the first 30 seconds of `clip_id` behave: None when it is silent,
/// shorter than half a second, or unknown or not an audio clip.
///
/// # Errors
///
/// Returns [`ExportError`] for unreadable media, decode failure or
/// cancellation.
pub fn detect_clip_audio_kind(
    tools: (&Path, &Path),
    project: &Project,
    sequence_id: SequenceId,
    clip_id: ClipId,
    cancellation: Option<&ExportCancellation>,
) -> Result<Option<AudioTraits>, ExportError> {
    let Some((mut alone, start, end)) = clip_alone(project, sequence_id, clip_id)? else {
        return Ok(None);
    };
    alone.set_clip_audio_effects(clip_id, Vec::new());
    let limit = start + i64::from(prism_audio::MIX_SAMPLE_RATE * prism_audio::AUDIO_KIND_SECONDS);
    let mut detector = AudioKindDetector::default();
    render_range(
        tools,
        &alone,
        sequence_id,
        (start, end.min(limit)),
        neutral_faders,
        cancellation,
        |block| {
            detector
                .push(block)
                .map_err(|error| ExportError::AudioDecode(error.to_string()))
        },
    )?;
    Ok(detector.traits())
}
