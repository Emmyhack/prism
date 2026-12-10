//! Auto-ducking (`docs/QUESTIONS.md`, "Auto-ducking"): tracks with ducking
//! settings turn down while any voice track is speaking.
//!
//! Speech is measured on the summed voice tracks, before their faders, as
//! mean power over 10 ms ticks aligned to absolute timeline frames. A frame
//! ducks fully inside a speaking tick, starts falling `fade` frames before
//! one and holds for [`HOLD_FRAMES`] after one before rising over `fade`
//! frames. The attenuation in dB follows that amount linearly. So each
//! frame's gain depends only on voice signal from `HOLD_FRAMES + fade`
//! before it to `fade` after it, and playback and export agree wherever a
//! render window starts.

use super::limiter::History;

/// Frames in one speech measurement: 10 ms.
pub(super) const TICK_FRAMES: i64 = 480;
/// Frames the duck holds after speech before it starts to rise: 250 ms,
/// which keeps pauses between words from pumping the bed.
pub(super) const HOLD_FRAMES: i64 = 12_000;

/// How one track ducks under the voice tracks.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MixDucking {
    /// Attenuation while speech plays, in dB (positive).
    pub depth_db: f32,
    /// Voice level in dBFS (RMS over a tick) that counts as speech.
    pub threshold_db: f32,
    /// Frames the level takes to fall before speech and to rise after the
    /// hold.
    pub fade_frames: i64,
}

/// First tick at or before `frame`, as a frame.
pub(super) const fn tick_floor(frame: i64) -> i64 {
    frame.div_euclid(TICK_FRAMES) * TICK_FRAMES
}

/// First tick boundary at or after `frame`.
pub(super) const fn tick_ceil(frame: i64) -> i64 {
    tick_floor(frame + TICK_FRAMES - 1)
}

/// How far before and after a block the voice signal must reach, or None
/// when nothing ducks or nothing is voice.
pub(super) fn reach(tracks: &[super::MixTrack]) -> Option<(i64, i64)> {
    if !tracks.iter().any(|track| track.voice) {
        return None;
    }
    let fade = tracks
        .iter()
        .filter_map(|track| track.ducking)
        .map(|ducking| ducking.fade_frames.max(1))
        .max()?;
    Some((HOLD_FRAMES + fade, fade))
}

/// Voice power per tick around one block.
#[derive(Debug, Default)]
pub(super) struct Speech {
    /// First frame of the first measured tick.
    start: i64,
    /// Mean power of the summed voice tracks per tick.
    power: Vec<f64>,
    /// Ticks, as first frames, whose power passes the current threshold.
    active: Vec<i64>,
}

impl Speech {
    /// Measures ticks from `start` to `end` (both tick boundaries) over the
    /// voice tracks' histories, which must cover that range.
    #[allow(clippy::cast_precision_loss)]
    pub(super) fn measure<'a>(
        &mut self,
        (start, end): (i64, i64),
        voices: impl Iterator<Item = &'a History>,
    ) {
        let ticks = usize::try_from((end - start) / TICK_FRAMES).unwrap_or(0);
        self.start = start;
        self.power.clear();
        self.power.resize(ticks, 0.0);
        let tick_len = usize::try_from(TICK_FRAMES).unwrap_or(1);
        for history in voices {
            let offset = usize::try_from(start - history.start).unwrap_or(usize::MAX);
            for (tick, power) in self.power.iter_mut().enumerate() {
                let from = (offset + tick * tick_len) * 2;
                let Some(samples) = history.samples.get(from..from + tick_len * 2) else {
                    continue;
                };
                let sum: f64 = samples
                    .iter()
                    .map(|&sample| f64::from(sample) * f64::from(sample))
                    .sum();
                *power += sum / (tick_len * 2) as f64;
            }
        }
    }

    /// Ducks `block` (interleaved stereo, timeline frames from `start`).
    #[allow(clippy::cast_precision_loss, clippy::cast_possible_truncation)]
    pub(super) fn apply(&mut self, ducking: MixDucking, start: i64, block: &mut [f32]) {
        let threshold = 10.0_f64.powf(f64::from(ducking.threshold_db) / 10.0);
        self.active.clear();
        let first = self.start;
        self.active.extend(
            (first..)
                .step_by(usize::try_from(TICK_FRAMES).unwrap_or(1))
                .zip(&self.power)
                .filter(|&(_, &power)| power > threshold)
                .map(|(tick, _)| tick),
        );
        if self.active.is_empty() {
            return;
        }
        let fade = ducking.fade_frames.max(1) as f64;
        let mut next = 0_usize;
        for (frame, samples) in (start..).zip(block.chunks_exact_mut(2)) {
            while next < self.active.len() && self.active[next] <= frame {
                next += 1;
            }
            let after = next.checked_sub(1).map_or(0.0, |previous| {
                let since = frame - (self.active[previous] + TICK_FRAMES);
                if since < HOLD_FRAMES {
                    1.0
                } else {
                    (1.0 - (since - HOLD_FRAMES) as f64 / fade).max(0.0)
                }
            });
            let before = self
                .active
                .get(next)
                .map_or(0.0, |&tick| (1.0 - (tick - frame) as f64 / fade).max(0.0));
            let amount = after.max(before);
            if amount > 0.0 {
                let gain = 10.0_f64.powf(-f64::from(ducking.depth_db) * amount / 20.0) as f32;
                samples[0] *= gain;
                samples[1] *= gain;
            }
        }
    }
}
