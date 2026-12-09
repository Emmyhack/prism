//! Clip blend modes in export (`docs/QUESTIONS.md`, "Blend modes").
//!
//! A track whose clips are all Normal overlays the composite beneath exactly
//! as before. A track with blended clips also renders one branch per mode:
//! the composite and the track are blended colour against colour, the
//! track's alpha (transform, crop and opacity) is put back, and the result
//! covers the composite only while a clip with that mode is on screen. With
//! an opaque composite this is the CPU compositor's equation,
//! `(1 - a) * below + a * blend(below, clip)`.

use super::{ExportError, SequenceVideoSegment, format_timestamp};
use prism_project::{ClipBlendMode, Project};
use prism_timeline::RationalTime;
use std::fmt::Write as _;

/// Sequence time where one track's clips blend with a mode other than Normal.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct SequenceBlendWindow {
    /// The mode in effect; never Normal.
    pub mode: ClipBlendMode,
    /// Exact sequence start.
    pub timeline_start: RationalTime,
    /// Exact positive duration.
    pub duration: RationalTime,
}

/// The blended windows of a track's segments, adjacent equal modes merged. A
/// dissolve blends only when both of its clips share the mode.
pub(super) fn blend_windows(
    project: &Project,
    segments: &[SequenceVideoSegment],
) -> Result<Vec<SequenceBlendWindow>, ExportError> {
    let mut windows: Vec<SequenceBlendWindow> = Vec::new();
    for segment in segments {
        let (mode, timeline_start, duration) = match *segment {
            SequenceVideoSegment::Gap { .. } => continue,
            SequenceVideoSegment::Clip {
                clip_id,
                timeline_start,
                duration,
                ..
            } => (project.clip_blend_mode(clip_id), timeline_start, duration),
            SequenceVideoSegment::Dissolve {
                outgoing_clip,
                incoming_clip,
                timeline_start,
                duration,
                ..
            } => {
                let outgoing = project.clip_blend_mode(outgoing_clip);
                let mode = if outgoing == project.clip_blend_mode(incoming_clip) {
                    outgoing
                } else {
                    ClipBlendMode::Normal
                };
                (mode, timeline_start, duration)
            }
        };
        if mode == ClipBlendMode::Normal {
            continue;
        }
        if let Some(last) = windows.last_mut()
            && last.mode == mode
            && last.timeline_start.checked_add(last.duration)? == timeline_start
        {
            last.duration = last.duration.checked_add(duration)?;
            continue;
        }
        windows.push(SequenceBlendWindow {
            mode,
            timeline_start,
            duration,
        });
    }
    Ok(windows)
}

/// `FFmpeg`'s `blend` name for `mode`. The composite is the first input, so
/// Overlay picks multiply or screen by the colour beneath, as the CPU
/// compositor does.
const fn ffmpeg_mode(mode: ClipBlendMode) -> &'static str {
    match mode {
        ClipBlendMode::Normal => "normal",
        ClipBlendMode::Multiply => "multiply",
        ClipBlendMode::Screen => "screen",
        ClipBlendMode::Add => "addition",
        ClipBlendMode::Overlay => "overlay",
    }
}

/// An `FFmpeg` expression true at time `t` inside any of `windows`.
fn inside(windows: &[&SequenceBlendWindow]) -> Result<String, ExportError> {
    let mut terms = Vec::with_capacity(windows.len());
    for window in windows {
        let end = window.timeline_start.checked_add(window.duration)?;
        terms.push(format!(
            "gte(t\\,{})*lt(t\\,{})",
            format_timestamp(window.timeline_start)?,
            format_timestamp(end)?
        ));
    }
    Ok(terms.join("+"))
}

/// Writes track `track_index` (`[vt{track_index}]`) over `composed` into
/// `[{next}]`, honouring `windows`.
pub(super) fn write_track_composite(
    filter: &mut String,
    composed: &str,
    track_index: usize,
    windows: &[SequenceBlendWindow],
    next: &str,
) -> Result<(), ExportError> {
    let track = format!("vt{track_index}");
    if windows.is_empty() {
        let _ = write!(
            filter,
            "[{composed}][{track}]overlay=shortest=1:format=auto[{next}];"
        );
        return Ok(());
    }
    let mut modes: Vec<ClipBlendMode> = windows.iter().map(|window| window.mode).collect();
    modes.sort_unstable();
    modes.dedup();
    let all: Vec<&SequenceBlendWindow> = windows.iter().collect();
    let prefix = format!("bl{track_index}");
    let _ = write!(filter, "[{track}]split={}[{prefix}n]", 1 + 2 * modes.len());
    for index in 0..modes.len() {
        let _ = write!(filter, "[{prefix}c{index}][{prefix}a{index}]");
    }
    let _ = write!(filter, ";[{composed}]split={}[{prefix}bn]", 1 + modes.len());
    for index in 0..modes.len() {
        let _ = write!(filter, "[{prefix}b{index}]");
    }
    let _ = write!(
        filter,
        ";[{prefix}bn][{prefix}n]overlay=shortest=1:format=auto:enable='not({})'[{prefix}o];",
        inside(&all)?
    );
    let mut current = format!("{prefix}o");
    for (index, mode) in modes.iter().enumerate() {
        let selected: Vec<&SequenceBlendWindow> = windows
            .iter()
            .filter(|window| window.mode == *mode)
            .collect();
        let output = if index + 1 == modes.len() {
            next.to_owned()
        } else {
            format!("{prefix}o{index}")
        };
        let _ = write!(
            filter,
            "[{prefix}b{index}]format=gbrp[{prefix}g{index}];\
             [{prefix}c{index}]format=gbrp[{prefix}f{index}];\
             [{prefix}g{index}][{prefix}f{index}]blend=all_mode={}:shortest=1[{prefix}m{index}];\
             [{prefix}a{index}]alphaextract[{prefix}k{index}];\
             [{prefix}m{index}][{prefix}k{index}]alphamerge,format=rgba[{prefix}l{index}];\
             [{current}][{prefix}l{index}]overlay=shortest=1:format=auto:enable='{}'[{output}];",
            ffmpeg_mode(*mode),
            inside(&selected)?
        );
        current = output;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{SequenceBlendWindow, write_track_composite};
    use prism_project::ClipBlendMode;
    use prism_timeline::RationalTime;

    fn window(mode: ClipBlendMode, start: i64, duration: i64) -> SequenceBlendWindow {
        SequenceBlendWindow {
            mode,
            timeline_start: RationalTime::from_integer(start),
            duration: RationalTime::from_integer(duration),
        }
    }

    #[test]
    fn an_all_normal_track_overlays_as_before() -> Result<(), super::ExportError> {
        let mut filter = String::new();
        write_track_composite(&mut filter, "base", 0, &[], "comp0")?;
        assert_eq!(filter, "[base][vt0]overlay=shortest=1:format=auto[comp0];");
        Ok(())
    }

    #[test]
    fn blended_windows_get_their_own_branch() -> Result<(), super::ExportError> {
        let mut filter = String::new();
        let windows = [
            window(ClipBlendMode::Multiply, 1, 1),
            window(ClipBlendMode::Overlay, 2, 1),
            window(ClipBlendMode::Multiply, 4, 2),
        ];
        write_track_composite(&mut filter, "comp0", 1, &windows, "comp1")?;
        assert!(filter.starts_with("[vt1]split=5[bl1n][bl1c0][bl1a0][bl1c1][bl1a1];"));
        assert!(filter.contains("[comp0]split=3[bl1bn][bl1b0][bl1b1];"));
        assert!(filter.contains(
            "enable='not(gte(t\\,1.000000000)*lt(t\\,2.000000000)+gte(t\\,2.000000000)*lt(t\\,3.000000000)+gte(t\\,4.000000000)*lt(t\\,6.000000000))'"
        ));
        assert!(filter.contains("[bl1g0][bl1f0]blend=all_mode=multiply:shortest=1[bl1m0]"));
        assert!(filter.contains("[bl1g1][bl1f1]blend=all_mode=overlay:shortest=1[bl1m1]"));
        assert!(filter.contains(
            "[bl1o][bl1l0]overlay=shortest=1:format=auto:enable='gte(t\\,1.000000000)*lt(t\\,2.000000000)+gte(t\\,4.000000000)*lt(t\\,6.000000000)'[bl1o0];"
        ));
        assert!(filter.ends_with("[bl1o0][bl1l1]overlay=shortest=1:format=auto:enable='gte(t\\,2.000000000)*lt(t\\,3.000000000)'[comp1];"));
        Ok(())
    }
}
