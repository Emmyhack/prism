//! The caption lane's edits (`docs/QUESTIONS.md`, "Caption lane"): move a
//! caption, or change where it starts or ends, from a drag on the timeline.
//! Times land on frames and stop at the neighbouring captions, so a drag
//! never makes captions overlap. With snapping on, a moving edge is pulled
//! to the playhead, clip edges, markers and titles as clip drags are.

use super::{NativeExportRuntime, PrismStudio};
use crate::native_ui::active_sequence::ActiveSequence as _;
use prism_commands::{CaptionCommand, Command};
use prism_core::SequenceId;
use prism_project::Caption;
use prism_timeline::RationalTime;

/// The new start and duration of `captions[index]` after a lane drag to
/// `at`, kept on frames and between its neighbours; `None` when nothing
/// changes or there is no room.
pub(super) fn lane_retime(
    captions: &[Caption],
    index: usize,
    kind: &str,
    at: RationalTime,
    frame: RationalTime,
) -> Option<(RationalTime, RationalTime)> {
    let caption = captions.get(index)?;
    let end = caption.end().ok()?;
    let earliest = match index.checked_sub(1) {
        Some(previous) => captions.get(previous)?.end().ok()?,
        None => RationalTime::ZERO,
    };
    let latest = captions.get(index + 1).map(|next| next.start);
    let (start, finish) = match kind {
        "caption.lane_move" => {
            let mut start = at.max(earliest);
            if let Some(latest) = latest {
                start = start.min(latest.checked_sub(caption.duration).ok()?);
            }
            (start, start.checked_add(caption.duration).ok()?)
        }
        "caption.lane_in" => (at.max(earliest).min(end.checked_sub(frame).ok()?), end),
        "caption.lane_out" => {
            let mut finish = at.max(caption.start.checked_add(frame).ok()?);
            if let Some(latest) = latest {
                finish = finish.min(latest);
            }
            (caption.start, finish)
        }
        _ => return None,
    };
    let duration = finish.checked_sub(start).ok()?;
    let changed = start != caption.start || duration != caption.duration;
    (changed && start >= earliest && duration > RationalTime::ZERO).then_some((start, duration))
}

impl NativeExportRuntime {
    /// Where a lane drag lands with snapping: `at` pulled so the dragged
    /// edge (both edges for a move) meets the nearest target within the
    /// snap reach of a lane `lane_px` wide. `None` when nothing is close.
    fn snap_lane(
        &self,
        caption: &Caption,
        kind: &str,
        at: RationalTime,
        lane_px: f32,
    ) -> Option<RationalTime> {
        let project = self.project.borrow();
        let sequence = project.as_ref()?.active_sequence()?;
        let tolerance = super::snapping::tolerance(sequence.duration().ok()?, lane_px)?;
        let end = caption.end().ok()?;
        let (anchor, edges) = match kind {
            "caption.lane_move" => (caption.start, vec![caption.start, end]),
            "caption.lane_in" => (caption.start, vec![caption.start]),
            "caption.lane_out" => (end, vec![end]),
            _ => return None,
        };
        let delta = at.checked_sub(anchor).ok()?;
        let snapped = super::snapping::snapped_delta(
            sequence,
            &std::collections::BTreeSet::new(),
            self.playhead.get(),
            &edges,
            delta,
            tolerance,
        )?;
        anchor.checked_add(snapped).ok()
    }

    /// Runs `caption.lane_move N RATIO [LANE_PX]`, `caption.lane_in …` and
    /// `caption.lane_out …`: caption `N` of the active track moved, or its
    /// start or end set, to `RATIO` of the sequence; `LANE_PX` is how wide
    /// the whole sequence is drawn, for snapping.
    pub(super) fn caption_lane_command(
        &self,
        ui: &PrismStudio,
        sequence_id: SequenceId,
        command: &str,
    ) -> Result<(), String> {
        let mut parts = command.split_whitespace();
        let kind = parts.next().unwrap_or_default();
        let index: usize = parts
            .next()
            .and_then(|index| index.parse().ok())
            .ok_or("Unknown caption")?;
        let ratio: f64 = parts
            .next()
            .and_then(|ratio| ratio.parse().ok())
            .filter(|ratio: &f64| ratio.is_finite())
            .ok_or("Unknown caption position")?;
        let lane_px: f32 = parts
            .next()
            .and_then(|width| width.parse().ok())
            .unwrap_or(0.0);
        let (captions, total) = {
            let project = self.project.borrow();
            let project = project.as_ref().ok_or("Open a project first")?;
            let total = project
                .active_sequence()
                .and_then(|sequence| sequence.duration().ok())
                .ok_or("The sequence is empty")?;
            (project.captions(sequence_id).to_vec(), total)
        };
        let frame = self.frame_duration();
        let frames = (total.as_seconds_f64() * ratio.max(0.0) / frame.as_seconds_f64()).round();
        #[allow(clippy::cast_possible_truncation)]
        let at = frame
            .checked_mul_i64(frames as i64)
            .map_err(|error| error.to_string())?;
        let at = captions
            .get(index)
            .filter(|_| ui.get_snap_enabled())
            .and_then(|caption| self.snap_lane(caption, kind, at, lane_px))
            .unwrap_or(at);
        let Some((start, duration)) = lane_retime(&captions, index, kind, at, frame) else {
            return Ok(());
        };
        let caption = captions
            .get(index)
            .cloned()
            .ok_or("Unknown caption")?
            .retimed(start, duration);
        let label = if kind == "caption.lane_move" {
            "Move caption"
        } else {
            "Trim caption"
        };
        self.commit(
            ui,
            Command::Caption(CaptionCommand::Update {
                sequence_id,
                caption,
            }),
            label,
        )
        .map_err(|error| error.replace("invalid caption: ", ""))?;
        ui.set_selected_caption(i32::try_from(index).unwrap_or(-1));
        ui.set_feedback(format!("{label}: starts {}", self.display_timecode(start)).into());
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::lane_retime;
    use prism_core::CaptionId;
    use prism_project::Caption;
    use prism_timeline::RationalTime;

    fn caption(start: i64, duration: i64) -> Caption {
        Caption {
            id: CaptionId::new(),
            start: RationalTime::from_integer(start),
            duration: RationalTime::from_integer(duration),
            text: "x".to_owned(),
            words: Vec::new(),
            style: None,
            speaker: None,
        }
    }

    #[test]
    fn lane_drags_stay_on_frames_and_between_neighbours() {
        let captions = [caption(0, 2), caption(4, 2), caption(9, 1)];
        let second = RationalTime::from_integer;
        let frame = second(1);
        let retime = |kind, at| lane_retime(&captions, 1, kind, second(at), frame);
        assert_eq!(retime("caption.lane_move", 5), Some((second(5), second(2))));
        assert_eq!(
            retime("caption.lane_move", 1),
            Some((second(2), second(2))),
            "stops at the previous"
        );
        assert_eq!(
            retime("caption.lane_move", 8),
            Some((second(7), second(2))),
            "stops at the next"
        );
        assert_eq!(retime("caption.lane_in", 3), Some((second(3), second(3))));
        assert_eq!(
            retime("caption.lane_in", 9),
            Some((second(5), second(1))),
            "keeps a frame"
        );
        assert_eq!(
            retime("caption.lane_out", 12),
            Some((second(4), second(5))),
            "stops at the next"
        );
        assert_eq!(retime("caption.lane_out", 4), Some((second(4), second(1))));
        assert_eq!(retime("caption.lane_move", 4), None, "nothing changes");
        assert_eq!(retime("caption.lane_spin", 5), None);
        assert_eq!(
            lane_retime(&captions, 3, "caption.lane_move", second(1), frame),
            None
        );
    }
}
