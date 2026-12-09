//! The track limiter (`docs/QUESTIONS.md`, "Track peak ceiling"): a
//! look-ahead peak limiter with linear attack and release. The gain at each
//! frame depends only on the track's signal from `RELEASE_FRAMES` before it
//! to `LOOKAHEAD_FRAMES` after it, so playback and export agree wherever a
//! render window starts, with no state beyond a cache of that signal.

/// Frames the limiter looks ahead: 5 ms. The gain starts falling this long
/// before a peak, so the peak itself is already at the ceiling.
pub(super) const LOOKAHEAD_FRAMES: i64 = 240;
/// Frames the gain takes to recover from full attenuation: 100 ms.
pub(super) const RELEASE_FRAMES: i64 = 4_800;

/// A track's signal before the limiter, for frames `start` onwards.
#[derive(Debug, Default)]
pub(super) struct History {
    pub(super) start: i64,
    pub(super) samples: Vec<f32>,
}

impl History {
    /// The frame after the last stored one.
    pub(super) fn end(&self) -> i64 {
        self.start + i64::try_from(self.samples.len() / 2).unwrap_or(0)
    }

    /// Keeps frames from `from` on, when the history reaches back that far
    /// and no further than `to`; otherwise empties it to start at `from`.
    /// Returns the first frame that still needs rendering.
    pub(super) fn keep_from(&mut self, from: i64, to: i64) -> i64 {
        let end = self.end();
        if self.start <= from && from <= end && end <= to {
            #[allow(clippy::cast_sign_loss, clippy::cast_possible_truncation)]
            let drop = ((from - self.start) * 2) as usize;
            self.samples.drain(..drop);
            self.start = from;
            end
        } else {
            self.samples.clear();
            self.start = from;
            from
        }
    }
}

/// The largest gain at each frame that keeps every later frame within
/// `horizon` frames under its own target: `gain(f) = min over t of
/// target(t) + distance(f, t) / horizon`, never above 1. `order` visits the
/// frames in the direction the constraint travels. Each value is computed
/// from the constraining frame directly, so it does not depend on where the
/// pass started.
#[allow(clippy::cast_precision_loss)]
fn ramp(values: &mut [f32], horizon: i64, order: impl Iterator<Item = usize>) {
    let slope = 1.0 / horizon as f32;
    let mut best: Option<(f32, usize)> = None;
    for (step, index) in order.enumerate() {
        let carried = best.map_or(1.0, |(value, at)| {
            let distance = step - at;
            if i64::try_from(distance).unwrap_or(i64::MAX) >= horizon {
                1.0
            } else {
                (value + distance as f32 * slope).min(1.0)
            }
        });
        if values[index] <= carried {
            best = Some((values[index], step));
        } else {
            values[index] = carried;
        }
    }
}

/// Limits `block` (interleaved stereo) to `ceiling`. `window` holds the same
/// track's signal from `RELEASE_FRAMES` before the block to
/// `LOOKAHEAD_FRAMES` after it; `gains` is scratch space.
pub(super) fn limit(window: &[f32], ceiling: f32, block: &mut [f32], gains: &mut Vec<f32>) {
    gains.clear();
    gains.extend(window.chunks_exact(2).map(|frame| {
        let peak = frame[0].abs().max(frame[1].abs());
        if peak > ceiling { ceiling / peak } else { 1.0 }
    }));
    let frames = gains.len();
    ramp(gains, RELEASE_FRAMES, 0..frames);
    ramp(gains, LOOKAHEAD_FRAMES, (0..frames).rev());
    #[allow(clippy::cast_sign_loss, clippy::cast_possible_truncation)]
    let offset = RELEASE_FRAMES as usize;
    for (frame, gain) in block.chunks_exact_mut(2).zip(&gains[offset..]) {
        // Both channels take the same gain, so the stereo image holds.
        frame[0] *= gain;
        frame[1] *= gain;
    }
}

#[cfg(test)]
mod tests {
    use super::{LOOKAHEAD_FRAMES, RELEASE_FRAMES, limit};

    #[test]
    fn the_gain_falls_before_a_peak_and_recovers_after_it() {
        let (lookahead, release) = (
            usize::try_from(LOOKAHEAD_FRAMES).unwrap_or(0),
            usize::try_from(RELEASE_FRAMES).unwrap_or(0),
        );
        let (block_frames, spike) = (4 * release, 1_000);
        let window_frames = release + block_frames + lookahead;
        let mut window = vec![0.1_f32; window_frames * 2];
        window[(release + spike) * 2] = 1.0;
        window[(release + spike) * 2 + 1] = -0.5;
        let mut block = window[release * 2..(release + block_frames) * 2].to_vec();
        limit(&window, 0.5, &mut block, &mut Vec::new());
        let left = |frame: usize| block[frame * 2];
        assert!(
            (left(spike) - 0.5).abs() < 1e-6,
            "the peak sits at the ceiling"
        );
        assert!(
            (block[spike * 2 + 1] + 0.25).abs() < 1e-6,
            "both channels alike"
        );
        assert!((left(spike - lookahead / 4) - 0.075).abs() < 1e-4, "attack");
        assert!(
            (left(spike - lookahead - 1) - 0.1).abs() < 1e-6,
            "before the attack"
        );
        assert!((left(spike + release / 4) - 0.075).abs() < 1e-4, "release");
        assert!((left(spike + release + 1) - 0.1).abs() < 1e-6, "recovered");
    }
}
