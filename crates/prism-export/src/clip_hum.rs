//! Mains hum in one audio clip (`docs/QUESTIONS.md`, "Hum detection"): its
//! source as the mix decodes it, before its own effects, so a Hum Removal
//! already on the clip does not hide what it is there to remove.

use super::clip_loudness::{clip_alone, neutral_faders};
use super::mix_export::render_range;
use super::{ExportCancellation, ExportError};
use prism_audio::{Hum, HumDetector};
use prism_core::{ClipId, SequenceId};
use prism_project::Project;
use std::path::Path;

/// The hum in the first 30 seconds of `clip_id`: None when it has none,
/// is shorter than a second, or is unknown or not an audio clip.
///
/// # Errors
///
/// Returns [`ExportError`] for unreadable media, decode failure or
/// cancellation.
pub fn detect_clip_hum(
    tools: (&Path, &Path),
    project: &Project,
    sequence_id: SequenceId,
    clip_id: ClipId,
    cancellation: Option<&ExportCancellation>,
) -> Result<Option<Hum>, ExportError> {
    let Some((mut alone, start, end)) = clip_alone(project, sequence_id, clip_id)? else {
        return Ok(None);
    };
    alone.set_clip_audio_effects(clip_id, Vec::new());
    let limit = start + i64::from(prism_audio::MIX_SAMPLE_RATE * prism_audio::HUM_SECONDS);
    let mut detector = HumDetector::default();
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
    Ok(detector.finish())
}
