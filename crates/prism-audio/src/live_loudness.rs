//! Loudness of audio as it plays (`docs/QUESTIONS.md`, "Mixer loudness
//! meter"): EBU R128 momentary (400 ms), short-term (3 s) and integrated
//! loudness, updated every 100 ms without allocating.
//!
//! Integrated loudness keeps the gated 400 ms blocks in a histogram of
//! 0.1 LU bins, as broadcast meters do, so it needs fixed memory however
//! long playback runs. The relative gate is applied per bin, which keeps it
//! within 0.05 LU of an exact measurement (see the tests).

use super::loudness::{
    ABSOLUTE_GATE, BLOCK_FRAMES, BLOCK_STEPS, KWeighting, STEP_FRAMES, energy_to_lufs,
};

/// Steps in the 3 s short-term window.
const SHORT_TERM_STEPS: usize = 30;
/// Histogram bins per LU.
const BINS_PER_LU: f64 = 10.0;
/// Bins from the absolute gate (-70 LUFS) to +10 LUFS.
const BINS: usize = 800;

/// Momentary, short-term and integrated loudness in LUFS; negative
/// infinity while there is not yet enough audio, or only silence.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LoudnessLevels {
    /// Mean over the last 400 ms.
    pub momentary: f32,
    /// Mean over the last 3 s, or all of it while less has played.
    pub short_term: f32,
    /// Gated loudness of everything since the start or the last reset.
    pub integrated: f32,
}

impl Default for LoudnessLevels {
    fn default() -> Self {
        Self {
            momentary: f32::NEG_INFINITY,
            short_term: f32::NEG_INFINITY,
            integrated: f32::NEG_INFINITY,
        }
    }
}

/// Measures 48 kHz interleaved stereo as it is pushed.
#[derive(Clone, Debug)]
pub struct LiveLoudness {
    left: KWeighting,
    right: KWeighting,
    partial: f64,
    partial_frames: usize,
    /// Energy of the latest whole 100 ms steps, as a ring.
    recent: [f64; SHORT_TERM_STEPS],
    /// Whole steps since the start or the last reset (capped).
    steps: usize,
    /// Where the next step goes in `recent`.
    next: usize,
    /// Count and summed energy of the gated blocks in each 0.1 LU bin.
    bins: Box<[(u32, f64)]>,
    levels: LoudnessLevels,
}

impl Default for LiveLoudness {
    fn default() -> Self {
        Self {
            left: KWeighting::default(),
            right: KWeighting::default(),
            partial: 0.0,
            partial_frames: 0,
            recent: [0.0; SHORT_TERM_STEPS],
            steps: 0,
            next: 0,
            bins: vec![(0, 0.0); BINS].into_boxed_slice(),
            levels: LoudnessLevels::default(),
        }
    }
}

impl LiveLoudness {
    /// Adds interleaved stereo samples that follow those already pushed.
    /// A non-finite sample counts as silence; a trailing half frame is
    /// ignored.
    pub fn push(&mut self, samples: &[f32]) {
        for frame in samples.chunks_exact(2) {
            let finite = |value: f32| {
                if value.is_finite() {
                    f64::from(value)
                } else {
                    0.0
                }
            };
            let left = self.left.process(finite(frame[0]));
            let right = self.right.process(finite(frame[1]));
            self.partial += left * left + right * right;
            self.partial_frames += 1;
            if self.partial_frames == STEP_FRAMES {
                self.finish_step();
            }
        }
    }

    /// Starts again from silence, as after a seek.
    pub fn reset(&mut self) {
        self.left = KWeighting::default();
        self.right = KWeighting::default();
        self.partial = 0.0;
        self.partial_frames = 0;
        self.recent = [0.0; SHORT_TERM_STEPS];
        self.steps = 0;
        self.next = 0;
        self.bins.fill((0, 0.0));
        self.levels = LoudnessLevels::default();
    }

    /// Levels as of the last whole 100 ms step.
    #[must_use]
    pub const fn levels(&self) -> LoudnessLevels {
        self.levels
    }

    #[allow(
        clippy::cast_possible_truncation,
        clippy::cast_precision_loss,
        clippy::cast_sign_loss
    )]
    fn finish_step(&mut self) {
        self.recent[self.next] = self.partial;
        self.next = (self.next + 1) % SHORT_TERM_STEPS;
        self.steps = (self.steps + 1).min(SHORT_TERM_STEPS * 2);
        self.partial = 0.0;
        self.partial_frames = 0;
        let latest = |count: usize| -> f64 {
            (1..=count)
                .map(|back| self.recent[(self.next + SHORT_TERM_STEPS - back) % SHORT_TERM_STEPS])
                .sum()
        };
        if self.steps < BLOCK_STEPS {
            return;
        }
        let block = latest(BLOCK_STEPS) / BLOCK_FRAMES;
        let held = self.steps.min(SHORT_TERM_STEPS);
        let short = latest(held) / (held * STEP_FRAMES) as f64;
        let momentary = energy_to_lufs(block);
        if momentary >= ABSOLUTE_GATE {
            let bin = ((momentary - ABSOLUTE_GATE) * BINS_PER_LU) as usize;
            let slot = &mut self.bins[bin.min(BINS - 1)];
            slot.0 = slot.0.saturating_add(1);
            slot.1 += block;
        }
        self.levels = LoudnessLevels {
            momentary: momentary as f32,
            short_term: energy_to_lufs(short) as f32,
            integrated: self.integrated() as f32,
        };
    }

    /// Gated mean of the histogram: the absolute-gated mean, then the mean
    /// of the bins at or above 10 LU below it.
    fn integrated(&self) -> f64 {
        let mean = |from: usize| -> Option<f64> {
            let (count, energy) = self.bins[from..]
                .iter()
                .fold((0_u64, 0.0), |(count, energy), bin| {
                    (count + u64::from(bin.0), energy + bin.1)
                });
            #[allow(clippy::cast_precision_loss)]
            (count > 0).then(|| energy / count as f64)
        };
        let Some(absolute) = mean(0) else {
            return f64::NEG_INFINITY;
        };
        let gate = energy_to_lufs(absolute) - 10.0;
        // A bin is kept when its centre passes the gate.
        #[allow(
            clippy::cast_possible_truncation,
            clippy::cast_precision_loss,
            clippy::cast_sign_loss
        )]
        let first = ((gate - ABSOLUTE_GATE) * BINS_PER_LU - 0.5)
            .ceil()
            .clamp(0.0, BINS as f64) as usize;
        mean(first.min(BINS - 1)).map_or(f64::NEG_INFINITY, energy_to_lufs)
    }
}

#[cfg(test)]
mod tests {
    use super::LiveLoudness;
    use crate::LoudnessMeter;

    /// A tone whose level steps every half second, stereo.
    #[allow(clippy::cast_precision_loss)]
    fn programme(seconds: usize) -> Vec<f32> {
        (0..seconds * 48_000)
            .flat_map(|frame| {
                let t = frame as f32 / 48_000.0;
                let level = [0.02, 0.3, 0.1, 0.0005, 0.25, 0.05][(frame / 24_000) % 6];
                let value = level * (std::f32::consts::TAU * 997.0 * t).sin();
                [value, 0.7 * value]
            })
            .collect()
    }

    #[test]
    fn integrated_matches_the_exact_meter() -> Result<(), crate::AudioError> {
        let samples = programme(20);
        let mut exact = LoudnessMeter::default();
        exact.push(&samples)?;
        let mut live = LiveLoudness::default();
        for piece in samples.chunks(2 * 1_024) {
            live.push(piece);
        }
        let expected = exact.integrated().lufs;
        let measured = f64::from(live.levels().integrated);
        assert!(
            (measured - expected).abs() < 0.05,
            "{measured} vs {expected}"
        );
        Ok(())
    }

    #[test]
    fn momentary_and_short_term_follow_the_windows() {
        // 4 s of a steady 1 kHz-ish sine at 0.1: about -20 LUFS throughout.
        #[allow(clippy::cast_precision_loss)]
        let steady: Vec<f32> = (0..4 * 48_000)
            .flat_map(|frame| {
                let value = 0.1 * (std::f32::consts::TAU * 997.0 * frame as f32 / 48_000.0).sin();
                [value, value]
            })
            .collect();
        let mut live = LiveLoudness::default();
        assert!(live.levels().momentary.is_infinite());
        live.push(&steady);
        let levels = live.levels();
        assert!((levels.momentary - levels.short_term).abs() < 0.05);
        assert!((levels.integrated - levels.short_term).abs() < 0.05);
        assert!(
            (levels.momentary + 20.0).abs() < 0.3,
            "{}",
            levels.momentary
        );
        // Half a second of silence: momentary falls away, short-term less.
        live.push(&vec![0.0; 48_000]);
        let quiet = live.levels();
        assert!(quiet.momentary < -70.0);
        assert!(
            (quiet.short_term - (levels.short_term + 10.0 * (2.5_f32 / 3.0).log10())).abs() < 0.1
        );
        // Blocks spanning the change pass the relative gate and pull it down a
        // little; the silent ones are gated out.
        assert!(quiet.integrated <= levels.integrated);
        assert!(levels.integrated - quiet.integrated < 0.5);
        live.reset();
        assert!(live.levels().integrated.is_infinite());
    }
}
