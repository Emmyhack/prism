//! Time remapping (`docs/QUESTIONS.md`, "Time remapping"): a video clip may
//! carry control points that reshape how source time flows inside it (speed
//! ramps and freeze frames) without changing its length or source range.
//! Like holds, the points live beside the clip, keyed by its ID.

use super::{Clip, Project, ProjectError, ProjectValidationError, TrackKind};
use prism_core::ClipId;
use prism_timeline::{RationalTime, RetimePoint, TimeMap};
use std::collections::{BTreeMap, BTreeSet};

/// The most control points one clip's remap may have.
pub const MAX_TIME_REMAP_POINTS: usize = 64;

/// Why a remap does not fit its clip, or `None` when it does.
///
/// Points relate clip-local timeline time to source time measured from the
/// clip's source start. The first point is at (0, 0) and the last at (the
/// clip's timeline length, its source length), so the clip keeps its length
/// and footage. Timeline times increase; source times never go back. Between
/// two points the source plays at 10% to 1000% speed, or holds a frame.
#[must_use]
pub fn time_remap_problem(clip: &Clip, points: &[RetimePoint]) -> Option<&'static str> {
    if points.len() < 2 || points.len() > MAX_TIME_REMAP_POINTS {
        return Some("a time remap has 2 to 64 points");
    }
    let Ok(length) = clip.timeline_duration() else {
        return Some("the clip has no timeline length");
    };
    let (first, last) = (points[0], points[points.len() - 1]);
    if !first.timeline_time.is_zero() || !first.source_time.is_zero() {
        return Some("a time remap starts at the clip's first frame");
    }
    if last.timeline_time != length || last.source_time != clip.source_duration {
        return Some("a time remap ends at the clip's last frame");
    }
    for pair in points.windows(2) {
        let (Ok(dt), Ok(ds)) = (
            pair[1].timeline_time.checked_sub(pair[0].timeline_time),
            pair[1].source_time.checked_sub(pair[0].source_time),
        ) else {
            return Some("a time remap point is out of range");
        };
        if !dt.is_positive() {
            return Some("time remap points must move forward in time");
        }
        if ds.is_negative() {
            return Some("a time remap never plays backwards; use Reverse");
        }
        if ds.is_zero() {
            continue;
        }
        // ds / dt within 1/10 to 10, compared without dividing.
        let in_range = ds.checked_mul_i64(10).is_ok_and(|tenfold| tenfold >= dt)
            && dt.checked_mul_i64(10).is_ok_and(|tenfold| ds <= tenfold);
        if !in_range {
            return Some("a time remap plays between 10% and 1000% speed");
        }
    }
    None
}

impl Project {
    /// A clip's time remap points, if it has one.
    #[must_use]
    pub fn clip_time_remap(&self, clip_id: ClipId) -> Option<&[RetimePoint]> {
        self.clip_time_remaps.get(&clip_id).map(Vec::as_slice)
    }

    /// Every remapped clip, for persistence and inspection.
    #[must_use]
    pub const fn clip_time_remaps(&self) -> &BTreeMap<ClipId, Vec<RetimePoint>> {
        &self.clip_time_remaps
    }

    /// Sets or removes a clip's remap. Commands validate before commit.
    pub fn set_clip_time_remap(&mut self, clip_id: ClipId, points: Option<Vec<RetimePoint>>) {
        match points {
            Some(points) => self.clip_time_remaps.insert(clip_id, points),
            None => self.clip_time_remaps.remove(&clip_id),
        };
    }

    /// Gives `to` the same remap as `from` (a copy of the same length).
    pub fn copy_clip_time_remap(&mut self, from: ClipId, to: ClipId) {
        let points = self.clip_time_remap(from).map(<[RetimePoint]>::to_vec);
        self.set_clip_time_remap(to, points);
    }

    /// The source time, from the clip's source start, that clip-local
    /// timeline time `local` plays: through the remap if there is one, else
    /// at the clip's constant speed. `None` outside the clip.
    #[must_use]
    pub fn clip_source_offset(&self, clip: &Clip, local: RationalTime) -> Option<RationalTime> {
        if let Some(points) = self.clip_time_remap(clip.id) {
            return TimeMap::new(points.to_vec()).ok()?.map_time(local).ok();
        }
        let length = clip.timeline_duration().ok()?;
        (local.is_non_negative() && local <= length)
            .then(|| clip.source_span(local).ok())
            .flatten()
    }

    /// The source speed at clip-local time `local`: the remap's speed there
    /// (zero inside a freeze), or the clip's constant speed.
    #[must_use]
    pub fn clip_speed_at(&self, clip: &Clip, local: RationalTime) -> RationalTime {
        let Some(points) = self.clip_time_remap(clip.id) else {
            return clip.speed;
        };
        points
            .windows(2)
            .find(|pair| local < pair[1].timeline_time)
            .or_else(|| points.windows(2).last())
            .and_then(|pair| {
                let ds = pair[1].source_time.checked_sub(pair[0].source_time).ok()?;
                let dt = pair[1]
                    .timeline_time
                    .checked_sub(pair[0].timeline_time)
                    .ok()?;
                RationalTime::from_integer(1).checked_mul_ratio(ds, dt).ok()
            })
            .unwrap_or(clip.speed)
    }

    /// Drops remaps of clips that left the timeline, or whose length or
    /// source range changed (a trim, split or speed change), since the
    /// points no longer fit. The command engine calls this before
    /// validating each transaction; Undo brings a dropped remap back.
    pub fn retain_matching_time_remaps(&mut self) {
        let clips: BTreeMap<ClipId, &Clip> = self
            .sequences
            .values()
            .flat_map(|sequence| &sequence.tracks)
            .flat_map(|track| &track.clips)
            .map(|clip| (clip.id, clip))
            .collect();
        let stale: Vec<ClipId> = self
            .clip_time_remaps
            .iter()
            .filter(|(clip_id, points)| {
                clips
                    .get(clip_id)
                    .is_none_or(|clip| time_remap_problem(clip, points).is_some())
            })
            .map(|(clip_id, _)| *clip_id)
            .collect();
        for clip_id in stale {
            self.clip_time_remaps.remove(&clip_id);
        }
    }

    pub(super) fn validate_time_remaps(&self) -> Result<(), ProjectError> {
        let fail =
            |reason| -> ProjectError { ProjectValidationError::InvalidTimeRemap { reason }.into() };
        let video: BTreeMap<ClipId, &Clip> = self
            .sequences
            .values()
            .flat_map(|sequence| &sequence.tracks)
            .filter(|track| track.kind == TrackKind::Video)
            .flat_map(|track| &track.clips)
            .map(|clip| (clip.id, clip))
            .collect();
        let held: BTreeSet<ClipId> = self.clip_holds().keys().copied().collect();
        for (clip_id, points) in &self.clip_time_remaps {
            let clip = video
                .get(clip_id)
                .ok_or_else(|| fail("a time remap references a missing or non-video clip"))?;
            if held.contains(clip_id) {
                return Err(fail(
                    "a clip cannot both hold a frame and have a time remap",
                ));
            }
            if let Some(reason) = time_remap_problem(clip, points) {
                return Err(fail(reason));
            }
        }
        Ok(())
    }
}
