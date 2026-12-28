//! Interpret Footage frame rates in export (#668). A source read at an
//! assumed rate plays like a clip at speed `assumed / native`: each clip
//! of it is exported from a copy whose source times and speed are scaled
//! by that ratio, so the clip speed path (picture timestamps, frame
//! sampling, `atempo` or tape pitch) plays it, on the GPU too, and its
//! length on the timeline is unchanged.

use super::ExportError;
use prism_project::Project;
use prism_timeline::RationalTime;

/// `project` with every clip of an interpreted source scaled to file
/// time, or `None` when no source is interpreted.
pub(super) fn conform(project: &Project) -> Result<Option<Project>, ExportError> {
    if project.media_frame_rates().is_empty() {
        return Ok(None);
    }
    let mut conformed = project.clone();
    let rates = project.media_frame_rates().clone();
    let mut holds = Vec::new();
    let mut remaps = Vec::new();
    for clip in conformed
        .sequences
        .values_mut()
        .flat_map(|sequence| &mut sequence.tracks)
        .flat_map(|track| &mut track.clips)
    {
        let Some(rate) = rates.get(&clip.media_id) else {
            continue;
        };
        let scale = |time: RationalTime| time.checked_mul_ratio(rate.assumed(), rate.native());
        clip.source_start = scale(clip.source_start)?;
        clip.source_duration = scale(clip.source_duration)?;
        clip.speed = scale(clip.speed)?;
        if let Some(hold) = project.clip_hold(clip.id) {
            holds.push((clip.id, scale(hold)?));
        }
        if let Some(points) = project.clip_time_remap(clip.id) {
            let mut scaled = points.to_vec();
            for point in &mut scaled {
                point.source_time = scale(point.source_time)?;
            }
            remaps.push((clip.id, scaled));
        }
    }
    for (clip_id, hold) in holds {
        conformed.set_clip_hold(clip_id, Some(hold));
    }
    for (clip_id, points) in remaps {
        conformed.set_clip_time_remap(clip_id, Some(points));
    }
    Ok(Some(conformed))
}
