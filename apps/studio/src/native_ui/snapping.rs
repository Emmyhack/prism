//! Timeline drag snapping (Task 7 contract item 11).
//!
//! Snapping is presentation only. A drag's moving edges are pulled to the
//! nearest exact target (sequence start, other clips' edges, markers, title
//! edges and the playhead) within a pixel tolerance converted to time.
//! Scripts never snap.

use prism_core::ClipId;
use prism_project::Sequence;
use prism_timeline::{RationalTime, snap_to_nearest};
use std::collections::BTreeSet;

/// One finished pointer drag on a timeline clip.
#[derive(Clone, Copy)]
pub(in crate::native_ui) struct Drag<'a> {
    /// Pointer travel as a share of the sequence duration.
    pub(in crate::native_ui) delta_ratio: f32,
    /// Edit kind: `move`, `in`, `out`, `slip`, `slide`, `roll_in` or `roll_out`.
    pub(in crate::native_ui) edge: &'a str,
    /// Width of the timeline lane in logical pixels; 0 when unknown.
    pub(in crate::native_ui) lane_px: f32,
}

/// Snap reach on screen, in logical pixels.
pub(super) const SNAP_PIXELS: f64 = 8.0;
/// Resolution used to express the pixel tolerance as exact time.
const TOLERANCE_TICKS_PER_SECOND: u32 = 48_000;

/// Converts [`SNAP_PIXELS`] to time for a timeline lane `lane_px` wide that
/// shows `sequence_duration`. `None` when the lane width is unknown.
pub(super) fn tolerance(sequence_duration: RationalTime, lane_px: f32) -> Option<RationalTime> {
    if !lane_px.is_finite() || lane_px <= 0.0 || !sequence_duration.is_positive() {
        return None;
    }
    let seconds = sequence_duration.as_seconds_f64() * SNAP_PIXELS / f64::from(lane_px);
    #[allow(clippy::cast_possible_truncation)] // Bounded by the sequence length.
    let ticks = (seconds * f64::from(TOLERANCE_TICKS_PER_SECOND)).round() as i64;
    RationalTime::new(ticks, TOLERANCE_TICKS_PER_SECOND).ok()
}

/// The drag delta that lands one of `edges` exactly on the nearest target
/// within `tolerance`, or `None` when no edge comes that close. Clips in
/// `exclude` (the dragged clip and the clips moving with it) are not targets.
/// When two edges are equally close, the earlier edge in `edges` wins.
pub(super) fn snapped_delta(
    sequence: &Sequence,
    exclude: &BTreeSet<ClipId>,
    playhead: RationalTime,
    edges: &[RationalTime],
    delta: RationalTime,
    tolerance: RationalTime,
) -> Option<RationalTime> {
    let mut targets = sequence.snap_targets(exclude).ok()?;
    targets.push(playhead);
    let mut best: Option<(RationalTime, RationalTime)> = None;
    for edge in edges {
        let candidate = edge.checked_add(delta).ok()?;
        let Some(target) = snap_to_nearest(candidate, &targets, tolerance).ok()? else {
            continue;
        };
        let distance = if target >= candidate {
            target.checked_sub(candidate).ok()?
        } else {
            candidate.checked_sub(target).ok()?
        };
        if best.is_none_or(|(best_distance, _)| distance < best_distance) {
            best = Some((distance, target.checked_sub(*edge).ok()?));
        }
    }
    best.map(|(_, snapped)| snapped)
}

#[cfg(test)]
mod tests {
    use super::{snapped_delta, tolerance};
    use prism_core::{ClipId, MediaAssetId, SequenceId, TrackId};
    use prism_project::{Clip, ClipTransform, Sequence, Track, TrackKind};
    use prism_timeline::RationalTime;
    use std::collections::BTreeSet;

    fn s(seconds: i64) -> RationalTime {
        RationalTime::from_integer(seconds)
    }

    fn clip(id: ClipId, start: i64, duration: i64) -> Clip {
        Clip {
            speed: prism_project::NORMAL_SPEED,
            id,
            media_id: MediaAssetId::new(),
            timeline_start: s(start),
            source_start: RationalTime::ZERO,
            source_duration: s(duration),
            transform: ClipTransform::default(),
        }
    }

    fn sequence(clips: Vec<Clip>) -> Sequence {
        Sequence {
            id: SequenceId::new(),
            name: "Main".to_owned(),
            markers: Vec::new(),
            transitions: Vec::new(),
            titles: Vec::new(),
            tracks: vec![Track {
                id: TrackId::new(),
                kind: TrackKind::Video,
                clips,
                locked: false,
                visible: true,
                muted: false,
            }],
        }
    }

    #[test]
    fn tolerance_converts_pixels_to_time() -> Result<(), prism_timeline::TimeError> {
        // 8 px of an 800 px lane showing 10 s is 0.1 s.
        assert_eq!(
            tolerance(s(10), 800.0),
            Some(RationalTime::new(4_800, 48_000)?)
        );
        assert_eq!(tolerance(s(10), 0.0), None);
        assert_eq!(tolerance(s(10), f32::NAN), None);
        Ok(())
    }

    #[test]
    fn moving_edges_snap_to_other_clips_and_the_playhead() -> Result<(), prism_timeline::TimeError>
    {
        let (dragged, other) = (ClipId::new(), ClipId::new());
        let sequence = sequence(vec![clip(dragged, 0, 2), clip(other, 5, 2)]);
        let exclude = BTreeSet::from([dragged]);
        let edges = [s(0), s(2)];
        let near = RationalTime::new(1, 10)?;
        // End (2 s) dragged +2.9 s lands at 4.9 s, near the other clip's start.
        let delta = RationalTime::new(29, 10)?;
        assert_eq!(
            snapped_delta(&sequence, &exclude, s(20), &edges, delta, near),
            Some(s(3))
        );
        // The playhead is a target too: the end lands 0.05 s short of it.
        let delta = RationalTime::new(199, 20)?;
        assert_eq!(
            snapped_delta(&sequence, &exclude, s(12), &edges, delta, near),
            Some(s(10))
        );
        // Out of reach: no snap, so the caller keeps its frame-grid delta.
        let delta = RationalTime::new(35, 10)?;
        assert_eq!(
            snapped_delta(&sequence, &exclude, s(20), &edges, delta, near),
            None
        );
        Ok(())
    }
}
