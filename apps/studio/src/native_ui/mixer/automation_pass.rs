//! Continuous fader automation (`docs/QUESTIONS.md`, "Continuous fader
//! automation"). While Program plays, each audio track in Touch, Latch or
//! Write mode keeps a recording pass that samples its fader on every playback
//! tick. Write records from Play to Stop. Latch records from the first touch
//! to Stop. Touch records while the fader is held and then glides back to the
//! existing curve. Each written stretch becomes one `WriteTrackGainAutomation`
//! command. Stop commits them all as one undoable edit.

use prism_effects::KeyframeInterpolation;
use prism_project::{TrackAutomationMode, TrackGainKeyframe};
use prism_timeline::RationalTime;

/// How long a stretch takes to glide back to the existing curve.
const GLIDE_MS: i64 = 250;
/// How long a +1/−1 step or a typed gain holds the fader in Touch mode.
const STEP_HOLD_MS: i64 = 500;
/// Gains closer than this count as the same fader position.
const SAME_GAIN: f32 = 1e-5;

fn millis(value: i64) -> RationalTime {
    RationalTime::new(value, 1000).unwrap_or(RationalTime::ZERO)
}

fn later(time: RationalTime, millis_later: i64) -> RationalTime {
    time.checked_add(millis(millis_later)).unwrap_or(time)
}

fn point(
    time: RationalTime,
    value: f32,
    interpolation: KeyframeInterpolation,
) -> TrackGainKeyframe {
    TrackGainKeyframe {
        time,
        value,
        interpolation,
    }
}

/// The gain a track's automation gives at `time`, as the mix engine reads it:
/// the first value before the first point, the last after the last, and
/// Hold or Linear between. Without points the static `fallback` gain applies.
pub(super) fn curve_at(points: &[TrackGainKeyframe], fallback: f32, time: RationalTime) -> f32 {
    let (Some(first), Some(last)) = (points.first(), points.last()) else {
        return fallback;
    };
    if time <= first.time {
        return first.value;
    }
    if time >= last.time {
        return last.value;
    }
    let right = points.partition_point(|point| point.time <= time);
    let (Some(left), Some(right)) = (points.get(right.wrapping_sub(1)), points.get(right)) else {
        return last.value;
    };
    if left.interpolation == KeyframeInterpolation::Hold {
        return left.value;
    }
    let span = (right.time.as_seconds_f64() - left.time.as_seconds_f64()).max(f64::EPSILON);
    #[allow(clippy::cast_possible_truncation)]
    let progress = ((time.as_seconds_f64() - left.time.as_seconds_f64()) / span) as f32;
    left.value + (right.value - left.value) * progress
}

/// The interpolation of the existing segment under `time`, so a point placed
/// on it leaves the rest of that segment unchanged.
fn shape_at(points: &[TrackGainKeyframe], time: RationalTime) -> KeyframeInterpolation {
    points
        .iter()
        .rev()
        .find(|point| point.time <= time)
        .map_or(KeyframeInterpolation::Linear, |point| point.interpolation)
}

/// One finished stretch of written automation: replace `start..=end` with
/// `points`.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Stretch {
    pub(super) start: RationalTime,
    pub(super) end: RationalTime,
    pub(super) points: Vec<TrackGainKeyframe>,
}

/// One track's recording pass over a stretch of playback.
#[derive(Clone, Debug)]
pub(super) struct Pass {
    mode: TrackAutomationMode,
    original: Vec<TrackGainKeyframe>,
    fallback: f32,
    duration: RationalTime,
    fader: f32,
    held: bool,
    release_at: Option<RationalTime>,
    glide: Option<(RationalTime, f32)>,
    open: Option<Stretch>,
    last_tick: RationalTime,
    done: Vec<Stretch>,
}

impl Pass {
    /// Starts a pass at `now`, with the fader on the existing curve. Write
    /// mode records straight away.
    pub(super) fn new(
        mode: TrackAutomationMode,
        (original, fallback): (Vec<TrackGainKeyframe>, f32),
        duration: RationalTime,
        now: RationalTime,
    ) -> Self {
        let mut pass = Self {
            mode,
            fader: curve_at(&original, fallback, now),
            original,
            fallback,
            duration,
            held: false,
            release_at: None,
            glide: None,
            open: None,
            last_tick: now,
            done: Vec::new(),
        };
        if mode == TrackAutomationMode::Write {
            pass.open_at(now);
        }
        pass
    }

    /// The fader's current gain.
    pub(super) const fn fader(&self) -> f32 {
        self.fader
    }

    fn curve(&self, time: RationalTime) -> f32 {
        curve_at(&self.original, self.fallback, time)
    }

    fn open_at(&mut self, now: RationalTime) {
        if self.open.is_none() && now < self.duration {
            self.open = Some(Stretch {
                start: now,
                end: now,
                points: vec![point(now, self.fader, KeyframeInterpolation::Linear)],
            });
        }
    }

    /// The fader is grabbed: Touch and Latch start writing here.
    pub(super) fn touch(&mut self, now: RationalTime) {
        self.held = true;
        self.release_at = None;
        if let Some((from, value)) = self.glide.take() {
            // Grabbed mid-glide: carry on from where the glide had reached.
            self.fader = self.glide_value((from, value), now);
        }
        if self.mode != TrackAutomationMode::Read {
            self.open_at(now);
        }
    }

    /// The fader moves to `gain`.
    pub(super) fn set(&mut self, gain: f32) {
        self.fader = gain;
    }

    /// The fader is let go: Touch glides back to the existing curve.
    pub(super) fn release(&mut self, now: RationalTime) {
        self.held = false;
        if self.mode == TrackAutomationMode::Touch && self.open.is_some() {
            self.glide = Some((now, self.fader));
        }
    }

    /// A +1/−1 step or a typed gain: a touch that holds briefly in Touch mode.
    pub(super) fn step(&mut self, gain: f32, now: RationalTime) {
        self.touch(now);
        self.set(gain);
        self.record(now);
        self.held = false;
        if self.mode == TrackAutomationMode::Touch {
            self.release_at = Some(later(now, STEP_HOLD_MS));
        }
    }

    fn glide_value(&self, (from, value): (RationalTime, f32), now: RationalTime) -> f32 {
        let elapsed = now.as_seconds_f64() - from.as_seconds_f64();
        #[allow(clippy::cast_possible_truncation, clippy::cast_precision_loss)]
        let progress = (elapsed * 1000.0 / GLIDE_MS as f64).clamp(0.0, 1.0) as f32;
        value + (self.curve(now) - value) * progress
    }

    /// Writes the fader value at `now`: when it changed, the old value is
    /// kept up to the previous tick so steps stay steps.
    fn record(&mut self, now: RationalTime) {
        let (fader, previous) = (self.fader, self.last_tick);
        let Some(open) = self.open.as_mut() else {
            return;
        };
        let Some(&last) = open.points.last() else {
            return;
        };
        if now <= last.time || (last.value - fader).abs() <= SAME_GAIN {
            return;
        }
        if previous > last.time && previous < now {
            open.points
                .push(point(previous, last.value, KeyframeInterpolation::Linear));
        }
        open.points
            .push(point(now, fader, KeyframeInterpolation::Linear));
    }

    /// Advances the pass to the playhead at `now`.
    pub(super) fn tick(&mut self, now: RationalTime) {
        let now = now.min(self.duration);
        if now < self.last_tick {
            // The playhead jumped back: close what was written and carry on.
            self.close(self.last_tick);
            self.last_tick = now;
            self.fader = self.curve(now);
            if self.mode == TrackAutomationMode::Write
                || (self.mode == TrackAutomationMode::Latch && self.held)
                || (self.mode == TrackAutomationMode::Touch && self.held)
            {
                self.open_at(now);
            }
            return;
        }
        if let Some(release_at) = self.release_at
            && !self.held
            && release_at <= now
        {
            self.release_at = None;
            self.glide = Some((release_at, self.fader));
        }
        if let Some((from, value)) = self.glide {
            let end = later(from, GLIDE_MS);
            if now >= end {
                self.glide = None;
                self.land(end.min(self.duration));
            } else {
                self.fader = self.glide_value((from, value), now);
                self.record(now);
            }
        } else if self.open.is_some() {
            self.record(now);
        } else {
            self.fader = self.curve(now);
        }
        self.last_tick = now;
    }

    /// Ends a Touch glide on the existing curve at `end`.
    fn land(&mut self, end: RationalTime) {
        let Some(mut open) = self.open.take() else {
            return;
        };
        self.fader = self.curve(end);
        if open.points.last().is_some_and(|last| last.time < end) {
            open.points
                .push(point(end, self.fader, shape_at(&self.original, end)));
        }
        open.end = end;
        self.done.push(open);
    }

    /// Closes the stretch being written at `end`. If existing automation
    /// follows, the stretch glides back to it so the rest is unchanged.
    fn close(&mut self, end: RationalTime) {
        let end = end.min(self.duration);
        self.glide = None;
        self.release_at = None;
        let Some(mut open) = self.open.take() else {
            return;
        };
        if open.points.last().is_some_and(|last| last.time < end) {
            open.points
                .push(point(end, self.fader, KeyframeInterpolation::Linear));
        }
        open.end = end;
        let back = later(end, GLIDE_MS).min(self.duration);
        if self.original.iter().any(|point| point.time > end) && back > end {
            open.points.push(point(
                back,
                self.curve(back),
                shape_at(&self.original, back),
            ));
            open.end = back;
        }
        self.done.push(open);
    }

    /// Ends the pass at `now` and returns its stretches, thinned.
    pub(super) fn finish(mut self, now: RationalTime) -> Vec<Stretch> {
        if now >= self.last_tick {
            self.tick(now);
        }
        self.close(self.last_tick);
        self.done
            .into_iter()
            .map(|mut stretch| {
                stretch.points = thin(&stretch.points);
                stretch
            })
            .collect()
    }

    /// What the mix should play now: the existing curve with every stretch
    /// so far applied, and the fader held from `now` while still writing.
    pub(super) fn preview(&self, now: RationalTime) -> Vec<Stretch> {
        let mut stretches = self.done.clone();
        if let Some(open) = &self.open {
            let mut points = open.points.clone();
            if points.last().is_some_and(|last| last.time < now) {
                points.push(point(now, self.fader, KeyframeInterpolation::Hold));
            }
            stretches.push(Stretch {
                start: open.start,
                end: self.duration,
                points,
            });
        }
        stretches
    }
}

/// Drops interior points that sit between two of the same value.
fn thin(points: &[TrackGainKeyframe]) -> Vec<TrackGainKeyframe> {
    let mut kept: Vec<TrackGainKeyframe> = Vec::with_capacity(points.len());
    for (index, current) in points.iter().enumerate() {
        let next = points.get(index + 1);
        let redundant = kept.last().zip(next).is_some_and(|(previous, next)| {
            (previous.value - current.value).abs() <= SAME_GAIN
                && (next.value - current.value).abs() <= SAME_GAIN
                && previous.interpolation == current.interpolation
        });
        if !redundant {
            kept.push(*current);
        }
    }
    kept
}

#[cfg(test)]
#[path = "automation_pass_tests.rs"]
mod tests;
