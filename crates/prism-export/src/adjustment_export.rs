//! Adjustment layers in sequence export (`docs/QUESTIONS.md`, "Adjustment
//! layers"). An adjustment clip draws nothing on its own track, which shows
//! a transparent gap there. Once its track is composited, each of its
//! windows takes the picture so far, applies the clip's effects to a copy of
//! that stretch, fades the copy by the clip's opacity and lays it back over,
//! so the effects reach every track beneath and none above. A clip with
//! keyframes has one window per frame, each with its values at that frame,
//! as keyframed clips are planned.

use super::{ExportError, format_timestamp};
use prism_core::{ClipId, SequenceId};
use prism_project::{Clip, Project, VideoEffect};
use prism_render::ffmpeg_effect_filters;
use prism_timeline::RationalTime;
use std::collections::BTreeMap;
use std::fmt::Write as _;

/// One stretch of an adjustment clip with fixed effects and opacity.
#[derive(Clone, Debug, PartialEq)]
pub struct AdjustmentWindow {
    /// The adjustment clip.
    pub clip_id: ClipId,
    /// Where the stretch starts on the sequence.
    pub timeline_start: RationalTime,
    /// How long it lasts.
    pub duration: RationalTime,
    /// The clip's effects over the stretch.
    pub effects: Vec<VideoEffect>,
    /// The clip's opacity over the stretch, 0 to 1.
    pub opacity: f32,
}

/// The windows of adjustment clip `clip`: one for the whole clip, or one per
/// frame when it has keyframes.
pub(super) fn adjustment_windows(
    project: &Project,
    sequence_id: SequenceId,
    clip: &Clip,
) -> Result<Vec<AdjustmentWindow>, ExportError> {
    let duration = clip.timeline_end()?.checked_sub(clip.timeline_start)?;
    if project.clip_keyframes(clip.id).is_empty() {
        return Ok(vec![AdjustmentWindow {
            clip_id: clip.id,
            timeline_start: clip.timeline_start,
            duration,
            effects: project.clip_effects(clip.id).to_vec(),
            opacity: clip.transform.opacity,
        }]);
    }
    let frame = project
        .sequence_frame_duration(sequence_id)
        .ok_or(ExportError::InvalidVideoSettings)?;
    let mut windows = Vec::new();
    let mut elapsed = RationalTime::ZERO;
    while elapsed < duration {
        let length = duration.checked_sub(elapsed)?.min(frame);
        windows.push(AdjustmentWindow {
            clip_id: clip.id,
            timeline_start: clip.timeline_start.checked_add(elapsed)?,
            duration: length,
            effects: project.evaluate_clip_effects(clip, elapsed),
            opacity: project.evaluate_clip_transform(clip, elapsed).opacity,
        });
        elapsed = elapsed.checked_add(length)?;
    }
    Ok(windows)
}

/// Whether an adjustment clip in `plan` is keyframed. Its graph then has a
/// branch per frame, each with its own scalers, and the threads `FFmpeg`
/// starts for them run out: no frame leaves the graph (#563). The export
/// then runs the graph on one thread.
pub(super) fn has_per_frame_branches(plan: &super::SequenceExportPlan) -> bool {
    plan.video_tracks.iter().any(|track| {
        track
            .adjustments
            .chunk_by(|left, right| left.clip_id == right.clip_id)
            .any(|clip| clip.len() > 1)
    })
}

/// Appends `windows` (track `track_index`'s adjustment clips) to `filter`,
/// starting from the composite `composed`; the label of the result.
///
/// Each clip takes one copy of the picture over its span and lays it back
/// once. A keyframed clip's copy is cut by frame number into its one-frame
/// windows, each with its own values, and merged again: chaining a copy and
/// an overlay per frame instead makes `FFmpeg` schedule far too much work
/// (issue #522).
pub(super) fn write_adjustments(
    filter: &mut String,
    composed: String,
    track_index: usize,
    windows: &[AdjustmentWindow],
    luts: &BTreeMap<prism_core::LutId, String>,
) -> Result<String, ExportError> {
    let mut current = composed;
    let clips = windows.chunk_by(|left, right| left.clip_id == right.clip_id);
    for (index, clip) in clips.enumerate() {
        let label = format!("aj{track_index}_{index}");
        let looks: Vec<Option<String>> = clip
            .iter()
            .enumerate()
            .map(|(window_index, window)| look(window, luts, &format!("{label}_{window_index}")))
            .collect();
        if looks.iter().all(Option::is_none) {
            continue;
        }
        let first = &clip[0];
        let last = &clip[clip.len() - 1];
        let start = format_timestamp(first.timeline_start)?;
        let duration = format_timestamp(
            last.timeline_start
                .checked_add(last.duration)?
                .checked_sub(first.timeline_start)?,
        )?;
        let _ = write!(
            filter,
            "[{current}]split=2[{label}a][{label}b];\
             [{label}b]trim=start={start}:duration={duration},setpts=PTS-STARTPTS"
        );
        if let [only] = looks.as_slice() {
            let only = only.as_deref().unwrap_or_default();
            let _ = write!(filter, "{only}[{label}c];");
        } else {
            let _ = write!(filter, ",split={}", looks.len());
            for piece in 0..looks.len() {
                let _ = write!(filter, "[{label}_{piece}i]");
            }
            filter.push(';');
            for (piece, look) in looks.iter().enumerate() {
                // A window that draws nothing keeps its frame, cleared.
                let look = look
                    .as_deref()
                    .unwrap_or(",format=rgba,colorchannelmixer=aa=0");
                let _ = write!(
                    filter,
                    "[{label}_{piece}i]trim=start_frame={piece}:end_frame={}{look}[{label}_{piece}];",
                    piece + 1
                );
            }
            for piece in 0..looks.len() {
                let _ = write!(filter, "[{label}_{piece}]");
            }
            // Each piece keeps its own time, so merging them in time order
            // puts every frame back where it was.
            let _ = write!(filter, "interleave=n={}[{label}c];", looks.len());
        }
        let _ = write!(
            filter,
            "[{label}c]setpts=PTS-STARTPTS+{start}/TB[{label}f];\
             [{label}a][{label}f]overlay=eof_action=pass:format=auto[{label}];"
        );
        current = label;
    }
    Ok(current)
}

/// The filters `window` applies to its copy of the picture, or `None` when
/// it changes nothing (no enabled effect, or fully transparent).
fn look(
    window: &AdjustmentWindow,
    luts: &BTreeMap<prism_core::LutId, String>,
    label: &str,
) -> Option<String> {
    let enabled: Vec<VideoEffect> = window
        .effects
        .iter()
        .filter(|effect| effect.enabled)
        .copied()
        .collect();
    if enabled.is_empty() || window.opacity <= 0.0 {
        return None;
    }
    let effects = ffmpeg_effect_filters(&enabled, 1.0, luts, label);
    let fade = if window.opacity < 1.0 {
        format!(",colorchannelmixer=aa={:.6}", window.opacity)
    } else {
        String::new()
    };
    Some(format!(",format=rgba{effects},format=rgba{fade}"))
}

#[cfg(test)]
mod tests {
    use super::{adjustment_windows, write_adjustments};
    use prism_commands::{Command, CommandEngine};
    use prism_core::{ClipId, MediaAssetId, SequenceId, TrackId};
    use prism_project::{
        AnimatedProperty, KeyframeInterpolation, Project, PropertyKeyframe, TrackKind, VideoEffect,
        VideoEffectKind,
    };
    use prism_timeline::RationalTime;

    type TestResult = Result<(), Box<dyn std::error::Error>>;

    #[test]
    fn a_keyframed_layer_has_a_window_per_frame() -> TestResult {
        let mut project = Project::new("Adjust");
        let (layer, sequence_id, track_id, clip_id) = (
            MediaAssetId::new(),
            SequenceId::new(),
            TrackId::new(),
            ClipId::new(),
        );
        CommandEngine::execute_transaction(
            &mut project,
            "Build",
            vec![
                Command::AddAdjustmentLayer { id: layer },
                Command::CreateSequence {
                    id: sequence_id,
                    name: "Main".to_owned(),
                },
                Command::CreateTrack {
                    sequence_id,
                    id: track_id,
                    kind: TrackKind::Video,
                },
                Command::InsertClip {
                    sequence_id,
                    track_id,
                    id: clip_id,
                    media_id: layer,
                    timeline_start: RationalTime::from_integer(1),
                    source_start: RationalTime::ZERO,
                    source_duration: RationalTime::from_integer(1),
                },
                Command::SetClipEffects {
                    sequence_id,
                    track_id,
                    clip_id,
                    effects: vec![VideoEffect::new(VideoEffectKind::BlackAndWhite)],
                },
            ],
        )?;
        let clip = project.sequences[&sequence_id].tracks[0].clips[0].clone();
        let still = adjustment_windows(&project, sequence_id, &clip)?;
        assert_eq!(still.len(), 1);
        assert_eq!(still[0].timeline_start, RationalTime::from_integer(1));
        let mut filter = String::new();
        let label = write_adjustments(
            &mut filter,
            "comp0".to_owned(),
            0,
            &still,
            &std::collections::BTreeMap::default(),
        )?;
        assert_eq!(label, "aj0_0");
        assert!(filter.contains("trim=start=1.000000000:duration=1.000000000"));
        assert!(filter.contains("hue=s=0"));
        assert!(!filter.contains("colorchannelmixer"), "fully opaque");
        // Opacity keyframed from 0 to 1 over the clip: a window per frame,
        // fading in.
        let fade = |seconds: i64, value: f32| PropertyKeyframe {
            property: AnimatedProperty::Opacity,
            time: RationalTime::from_integer(seconds),
            value,
            interpolation: KeyframeInterpolation::Linear,
        };
        project.set_clip_keyframes(clip_id, vec![fade(0, 0.0), fade(1, 1.0)]);
        let frames = adjustment_windows(&project, sequence_id, &clip)?;
        let frame = project
            .sequence_frame_duration(sequence_id)
            .ok_or("no frame rate")?;
        // A second of frames of length value/timescale.
        assert_eq!(
            i64::try_from(frames.len())?,
            i64::from(frame.timescale()) / frame.value()
        );
        assert!(frames[0].opacity <= 0.0 && frames[frames.len() - 1].opacity > 0.9);
        let mut filter = String::new();
        let label = write_adjustments(
            &mut filter,
            "comp0".to_owned(),
            0,
            &frames,
            &std::collections::BTreeMap::default(),
        )?;
        assert_eq!(label, "aj0_0");
        assert_eq!(
            filter.matches("overlay=").count(),
            1,
            "one overlay per clip"
        );
        assert!(filter.contains(&format!("split={}", frames.len())));
        assert!(
            filter.contains("[aj0_0_0i]trim=start_frame=0:end_frame=1,format=rgba,colorchannelmixer=aa=0[aj0_0_0]"),
            "a clear frame draws nothing"
        );
        Ok(())
    }
}
