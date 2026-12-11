//! Loudness of one audio clip on its own (`docs/QUESTIONS.md`, "Match
//! loudness"): its source through its effects, gain automation and fades,
//! as the mix renders it, without track, master or ducking controls.

use super::mix_export::render_range;
use super::{ExportCancellation, ExportError};
use prism_audio::LoudnessMeter;
use prism_core::{ClipId, SequenceId};
use prism_project::{Project, TrackAudio, TrackKind};
use prism_timeline::{RationalTime, RoundingMode};
use std::path::Path;

/// Integrated loudness (LUFS) of `clip_id` as it plays on its own: None
/// when it is silent, unknown, or not an audio clip.
///
/// # Errors
///
/// Returns [`ExportError`] for unreadable media, decode failure or
/// cancellation.
pub fn measure_clip_loudness(
    tools: (&Path, &Path),
    project: &Project,
    sequence_id: SequenceId,
    clip_id: ClipId,
    cancellation: Option<&ExportCancellation>,
) -> Result<Option<f64>, ExportError> {
    let Some((alone, start, end)) = clip_alone(project, sequence_id, clip_id)? else {
        return Ok(None);
    };
    let mut meter = LoudnessMeter::default();
    let audible = render_range(
        tools,
        &alone,
        sequence_id,
        (start, end),
        neutral_faders,
        cancellation,
        |block| {
            meter
                .push(block)
                .map_err(|error| ExportError::AudioDecode(error.to_string()))
        },
    )?;
    let lufs = meter.integrated().lufs;
    Ok((audible && lufs.is_finite()).then_some(lufs))
}

/// Neutral faders: the clip as it is, before the mix.
pub(crate) fn neutral_faders(plan: &mut prism_audio::MixPlan) {
    plan.master_gain = 1.0;
    for track in &mut plan.tracks {
        track.gain = 1.0;
        track.pan = 0.0;
        track.stereo_width = 1.0;
        track.invert_polarity = false;
        track.limiter_db = None;
        track.ducking = None;
    }
}

/// A copy of `project` in which the sequence holds only `clip_id`, on an
/// unmuted track without solo, and the clip's frames on the timeline.
pub(crate) fn clip_alone(
    project: &Project,
    sequence_id: SequenceId,
    clip_id: ClipId,
) -> Result<Option<(Project, i64, i64)>, ExportError> {
    let mut alone = project.clone();
    let sequence = alone
        .sequences
        .get_mut(&sequence_id)
        .ok_or(ExportError::SequenceNotFound)?;
    let mut found = None;
    let mut tracks = Vec::new();
    for track in &mut sequence.tracks {
        tracks.push(track.id);
        track.clips.retain(|clip| clip.id == clip_id);
        if let Some(clip) = track.clips.first() {
            if track.kind != TrackKind::Audio {
                return Ok(None);
            }
            track.muted = false;
            found = Some((clip.timeline_start, clip.timeline_duration()?));
        }
    }
    let Some((start, duration)) = found else {
        return Ok(None);
    };
    for track in tracks {
        alone.set_track_audio(track, TrackAudio::default());
    }
    let frames = |time: RationalTime| {
        time.to_ticks(prism_audio::MIX_SAMPLE_RATE, RoundingMode::NearestTiesAway)
    };
    let first = frames(start)?;
    let end = frames(start.checked_add(duration)?)?;
    Ok(Some((alone, first, end)))
}
