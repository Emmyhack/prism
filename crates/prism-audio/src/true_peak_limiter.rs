//! A true-peak limiter for export (`docs/QUESTIONS.md`, "Limiter on
//! export"): keeps the BS.1770 true peak of 48 kHz stereo under a ceiling
//! by turning the whole signal down briefly around each peak, both
//! channels alike.
//!
//! Each frame's needed gain comes from the 4x oversampled peak
//! ([`crate::TruePeak`]). The gain is the smallest needed over the next
//! `LOOKAHEAD + 1` frames, recovering exponentially over `RELEASE_SECONDS`,
//! then averaged over `LOOKAHEAD` frames. Every frame in that average is at
//! or below the gain the peak needs, so the averaged gain is too: the peak
//! is at the ceiling when it arrives, with a smooth 2 ms fall before it.

use crate::TruePeak;

/// Frames the gain starts falling before a peak: 2 ms.
const LOOKAHEAD_FRAMES: u32 = 96;
/// [`LOOKAHEAD_FRAMES`] as an index.
const LOOKAHEAD: usize = LOOKAHEAD_FRAMES as usize;
/// Time the gain takes to recover by 1 - 1/e.
const RELEASE_SECONDS: f64 = 0.08;
/// Headroom kept under the ceiling for the gain's own smoothing, in dB.
const MARGIN_DB: f32 = 0.1;

/// Streaming true-peak limiter; output lags input by [`Self::LATENCY`]
/// frames.
#[derive(Clone, Debug)]
pub struct TruePeakLimiter {
    ceiling: f32,
    detector: TruePeak,
    release: f64,
    /// Needed gains not yet past the look-ahead, as (position, gain), with
    /// rising gains (a monotonic queue for the running minimum).
    needed: std::collections::VecDeque<(usize, f32)>,
    /// Frames whose needed gain is known.
    known: usize,
    envelope: f64,
    /// The last `LOOKAHEAD` envelope values, as a ring, and their sum.
    recent: Vec<f64>,
    sum: f64,
    /// Input frames waiting for their gain, as a ring.
    delay: Vec<[f32; 2]>,
    pushed: usize,
    lowest: f32,
}

impl TruePeakLimiter {
    /// Frames between a frame going in and the same frame coming out.
    pub const LATENCY: usize = TruePeak::LATENCY + LOOKAHEAD;

    /// A limiter holding true peaks under `ceiling_dbtp`.
    #[must_use]
    pub fn new(ceiling_dbtp: f32) -> Self {
        Self {
            ceiling: 10.0_f32.powf((ceiling_dbtp - MARGIN_DB) / 20.0),
            detector: TruePeak::default(),
            release: (-1.0 / (RELEASE_SECONDS * f64::from(crate::MIX_SAMPLE_RATE))).exp(),
            needed: std::collections::VecDeque::with_capacity(LOOKAHEAD + 2),
            known: 0,
            envelope: 1.0,
            recent: vec![1.0; LOOKAHEAD],
            sum: f64::from(LOOKAHEAD_FRAMES),
            delay: vec![[0.0; 2]; Self::LATENCY + 1],
            pushed: 0,
            lowest: 1.0,
        }
    }

    /// Limits interleaved stereo `input`, appending to `output` every frame
    /// that is ready (the first [`Self::LATENCY`] frames pushed come out
    /// later, from further input or [`Self::finish`]). A trailing half
    /// frame is ignored; non-finite samples count as silence.
    pub fn process(&mut self, input: &[f32], output: &mut Vec<f32>) {
        for frame in input.chunks_exact(2) {
            self.push([frame[0], frame[1]], output);
        }
    }

    /// Flushes the frames still inside the limiter.
    pub fn finish(&mut self, output: &mut Vec<f32>) {
        for _ in 0..Self::LATENCY {
            self.push([0.0; 2], output);
        }
    }

    /// The deepest gain reduction so far, in dB (0 when nothing was
    /// limited).
    #[must_use]
    pub fn max_reduction_db(&self) -> f32 {
        -20.0 * self.lowest.log10()
    }

    fn push(&mut self, frame: [f32; 2], output: &mut Vec<f32>) {
        let clean = frame.map(|sample| if sample.is_finite() { sample } else { 0.0 });
        let slot = self.pushed % self.delay.len();
        self.delay[slot] = clean;
        self.pushed += 1;
        let peak = self.detector.push_frame(clean);
        // The peak covers the stretch ending LATENCY frames back; its gain
        // belongs to that frame (and, through the extra look-ahead frame,
        // the one before it).
        if self.pushed <= TruePeak::LATENCY {
            return;
        }
        let position = self.known;
        self.known += 1;
        let gain = if peak > self.ceiling {
            self.ceiling / peak
        } else {
            1.0
        };
        while self.needed.back().is_some_and(|&(_, value)| value >= gain) {
            self.needed.pop_back();
        }
        self.needed.push_back((position, gain));
        // The frame whose look-ahead window [frame, frame + LOOKAHEAD] is
        // now complete.
        let Some(frame_index) = position.checked_sub(LOOKAHEAD) else {
            return;
        };
        while self.needed.front().is_some_and(|&(at, _)| at < frame_index) {
            self.needed.pop_front();
        }
        let held = self.needed.front().map_or(1.0, |&(_, value)| value);
        let recovered = self.envelope + (1.0 - self.envelope) * (1.0 - self.release);
        self.envelope = recovered.min(f64::from(held));
        let ring = frame_index % LOOKAHEAD;
        self.sum += self.envelope - self.recent[ring];
        self.recent[ring] = self.envelope;
        #[allow(clippy::cast_possible_truncation)]
        let applied = ((self.sum / f64::from(LOOKAHEAD_FRAMES)) as f32).min(1.0);
        self.lowest = self.lowest.min(applied);
        let delayed = self.delay[frame_index % self.delay.len()];
        output.extend(delayed.map(|sample| sample * applied));
    }
}

#[cfg(test)]
mod tests {
    use super::TruePeakLimiter;
    use crate::TruePeak;

    /// A tone at `amplitude` with a louder burst in the middle, stereo.
    #[allow(clippy::cast_precision_loss)]
    fn tone_with_burst(amplitude: f32, burst: f32) -> Vec<f32> {
        (0..48_000)
            .flat_map(|frame| {
                let t = frame as f32 / 48_000.0;
                let level = if (20_000..22_400).contains(&frame) {
                    burst
                } else {
                    amplitude
                };
                let value = level * (std::f32::consts::TAU * 3_000.0 * t + 0.4).sin();
                [value, -value]
            })
            .collect()
    }

    fn limited(input: &[f32], ceiling: f32) -> (Vec<f32>, TruePeakLimiter) {
        let mut limiter = TruePeakLimiter::new(ceiling);
        let mut output = Vec::new();
        // Odd-sized pieces: the result does not depend on how input arrives.
        for piece in input.chunks(2 * 331) {
            limiter.process(piece, &mut output);
        }
        limiter.finish(&mut output);
        (output, limiter)
    }

    #[test]
    fn holds_the_true_peak_under_the_ceiling() {
        let input = tone_with_burst(0.25, 1.4);
        let (output, limiter) = limited(&input, -1.0);
        assert_eq!(output.len(), input.len(), "every frame comes out once");
        let mut peak = TruePeak::default();
        peak.push(&output);
        assert!(peak.dbtp() <= -1.0, "{} dBTP", peak.dbtp());
        assert!(peak.dbtp() > -1.5, "{} dBTP: barely under", peak.dbtp());
        // About 20 * log10(1.4 / 0.891) = 3.9 dB of reduction on the burst.
        let reduction = limiter.max_reduction_db();
        assert!((3.5..4.5).contains(&reduction), "{reduction} dB");
        // Away from the burst (past the release) the tone is untouched.
        let quiet = 2 * 10_000;
        for (a, b) in input[..quiet].iter().zip(&output[..quiet]) {
            assert!((a - b).abs() < 1e-6);
        }
        let after = 2 * 40_000;
        for (a, b) in input[after..].iter().zip(&output[after..]) {
            assert!((a - b).abs() < 2e-3, "{a} vs {b}");
        }
    }

    #[test]
    fn leaves_quiet_audio_alone_and_splits_identically() {
        let input = tone_with_burst(0.25, 0.5);
        let (output, limiter) = limited(&input, -1.0);
        assert!(limiter.max_reduction_db().abs() < f32::EPSILON);
        assert_eq!(output, input);
        let loud = tone_with_burst(0.5, 2.0);
        let (pieces, _) = limited(&loud, -3.0);
        let mut whole = TruePeakLimiter::new(-3.0);
        let mut once = Vec::new();
        whole.process(&loud, &mut once);
        whole.finish(&mut once);
        assert_eq!(pieces, once);
    }
}
