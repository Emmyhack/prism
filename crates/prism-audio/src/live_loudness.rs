//! Loudness of audio as it plays (`docs/QUESTIONS.md`, "Mixer loudness
//! meter"): EBU R128 momentary (400 ms), short-term (3 s) and integrated
//! loudness, loudness range (EBU Tech 3342) and the highest BS.1770 true
//! peak, updated every 100 ms without allocating.
//!
//! Integrated loudness keeps the gated 400 ms blocks, and loudness range the
//! gated 3 s windows, in histograms of 0.1 LU bins, as broadcast meters do,
//! so they need fixed memory however long playback runs. Gates and
//! percentiles are applied per bin, which keeps both within 0.1 LU of an
//! exact measurement (see the tests).

use super::TruePeak;
use super::loudness::{
    ABSOLUTE_GATE, BLOCK_FRAMES, BLOCK_STEPS, KWeighting, SHORT_TERM_STEPS, STEP_FRAMES,
    energy_to_lufs,
};
/// Histogram bins per LU.
const BINS_PER_LU: f64 = 10.0;
/// Bins from the absolute gate (-70 LUFS) to +10 LUFS.
const BINS: usize = 800;

/// Momentary, short-term and integrated loudness in LUFS (negative
/// infinity while there is not yet enough audio, or only silence), and
/// loudness range in LU.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LoudnessLevels {
    /// Mean over the last 400 ms.
    pub momentary: f32,
    /// Mean over the last 3 s, or all of it while less has played.
    pub short_term: f32,
    /// Gated loudness of everything since the start or the last reset.
    pub integrated: f32,
    /// Loudness range since the start or the last reset: the spread of 3 s
    /// loudness between its 10th and 95th percentiles; 0 until 3 s have
    /// played.
    pub range: f32,
    /// Highest BS.1770 true peak since the start or the last reset, in
    /// dBTP; negative infinity for silence.
    pub true_peak: f32,
}

impl Default for LoudnessLevels {
    fn default() -> Self {
        Self {
            momentary: f32::NEG_INFINITY,
            short_term: f32::NEG_INFINITY,
            integrated: f32::NEG_INFINITY,
            range: 0.0,
            true_peak: f32::NEG_INFINITY,
        }
    }
}

/// Gated loudness values counted in 0.1 LU bins from -70 to +10 LUFS, with
/// the energy each bin holds.
#[derive(Clone, Debug)]
struct Histogram(Box<[(u32, f64)]>);

impl Default for Histogram {
    fn default() -> Self {
        Self(vec![(0, 0.0); BINS].into_boxed_slice())
    }
}

impl Histogram {
    /// Counts `energy` when it passes the absolute gate.
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    fn add(&mut self, energy: f64) {
        let lufs = energy_to_lufs(energy);
        if lufs >= ABSOLUTE_GATE {
            let bin = ((lufs - ABSOLUTE_GATE) * BINS_PER_LU) as usize;
            let slot = &mut self.0[bin.min(BINS - 1)];
            slot.0 = slot.0.saturating_add(1);
            slot.1 += energy;
        }
    }

    fn clear(&mut self) {
        self.0.fill((0, 0.0));
    }

    /// Count and mean energy of the bins from `from`.
    fn mean(&self, from: usize) -> Option<(u64, f64)> {
        let (count, energy) = self.0[from..]
            .iter()
            .fold((0_u64, 0.0), |(count, energy), bin| {
                (count + u64::from(bin.0), energy + bin.1)
            });
        #[allow(clippy::cast_precision_loss)]
        (count > 0).then(|| (count, energy / count as f64))
    }

    /// The first bin whose centre passes a gate `below` LU under the mean
    /// of all.
    #[allow(
        clippy::cast_possible_truncation,
        clippy::cast_precision_loss,
        clippy::cast_sign_loss
    )]
    fn relative_gate(&self, below: f64) -> Option<usize> {
        let (_, absolute) = self.mean(0)?;
        let gate = energy_to_lufs(absolute) - below;
        let first = ((gate - ABSOLUTE_GATE) * BINS_PER_LU - 0.5)
            .ceil()
            .clamp(0.0, (BINS - 1) as f64) as usize;
        Some(first)
    }

    /// Gated mean loudness, with the relative gate 10 LU down (BS.1770).
    fn integrated(&self) -> f64 {
        self.relative_gate(10.0)
            .and_then(|first| self.mean(first))
            .map_or(f64::NEG_INFINITY, |(_, energy)| energy_to_lufs(energy))
    }

    /// Loudness range: the 95th minus the 10th percentile of the values at
    /// or above the relative gate 20 LU down (EBU Tech 3342).
    #[allow(clippy::cast_precision_loss)]
    fn range(&self) -> f64 {
        let Some(first) = self.relative_gate(20.0) else {
            return 0.0;
        };
        let Some((count, _)) = self.mean(first) else {
            return 0.0;
        };
        let centre = |bin: usize| ABSOLUTE_GATE + (bin as f64 + 0.5) / BINS_PER_LU;
        let percentile = |fraction: f64| -> f64 {
            let wanted = (fraction * (count - 1) as f64).round();
            let mut seen = 0_u64;
            for (index, bin) in self.0.iter().enumerate().skip(first) {
                seen += u64::from(bin.0);
                if seen as f64 > wanted {
                    return centre(index);
                }
            }
            centre(BINS - 1)
        };
        percentile(0.95) - percentile(0.10)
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
    /// The gated 400 ms blocks, for integrated loudness.
    blocks: Histogram,
    /// The gated 3 s windows, for loudness range.
    windows: Histogram,
    true_peak: TruePeak,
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
            blocks: Histogram::default(),
            windows: Histogram::default(),
            true_peak: TruePeak::default(),
            levels: LoudnessLevels::default(),
        }
    }
}

impl LiveLoudness {
    /// Adds interleaved stereo samples that follow those already pushed.
    /// A non-finite sample counts as silence; a trailing half frame is
    /// ignored.
    pub fn push(&mut self, samples: &[f32]) {
        self.true_peak.push(samples);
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

    /// [`Self::push`] for samples still to be scaled by `left` and `right`
    /// (a track before its pan), without allocating.
    pub fn push_scaled(&mut self, samples: &[f32], left: f32, right: f32) {
        let mut scaled = [0.0_f32; 512];
        for chunk in samples.chunks(scaled.len()) {
            let frames = chunk.len() / 2;
            for (out, frame) in scaled.chunks_exact_mut(2).zip(chunk.chunks_exact(2)) {
                out[0] = frame[0] * left;
                out[1] = frame[1] * right;
            }
            self.push(&scaled[..frames * 2]);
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
        self.blocks.clear();
        self.windows.clear();
        self.true_peak.reset();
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
        self.levels.true_peak = self.true_peak.dbtp();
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
        self.blocks.add(block);
        // Range counts only whole 3 s windows.
        if self.steps >= SHORT_TERM_STEPS {
            self.windows.add(short);
        }
        self.levels = LoudnessLevels {
            momentary: energy_to_lufs(block) as f32,
            short_term: energy_to_lufs(short) as f32,
            integrated: self.blocks.integrated() as f32,
            range: self.windows.range() as f32,
            true_peak: self.levels.true_peak,
        };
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
    fn scaled_pushes_measure_like_scaled_samples() {
        let samples = programme(5);
        let scaled: Vec<f32> = samples
            .chunks_exact(2)
            .flat_map(|frame| [frame[0] * 0.5, frame[1] * 1.5])
            .collect();
        let (mut direct, mut live) = (LiveLoudness::default(), LiveLoudness::default());
        direct.push(&scaled);
        // Odd piece sizes cross the internal 256-frame chunks.
        for piece in samples.chunks(2 * 999) {
            live.push_scaled(piece, 0.5, 1.5);
        }
        assert_eq!(live.levels(), direct.levels());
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

    /// Tech 3342 style: `seconds` of a 1 kHz-ish stereo sine at each LUFS
    /// level in turn (a stereo sine's loudness is its peak level).
    #[allow(clippy::cast_precision_loss)]
    fn steps_of(levels: &[(f32, usize)]) -> Vec<f32> {
        let mut out = Vec::new();
        let mut frame = 0_usize;
        for &(lufs, seconds) in levels {
            let amplitude = 10.0_f32.powf(lufs / 20.0);
            for _ in 0..seconds * 48_000 {
                let t = frame as f32 / 48_000.0;
                let value = amplitude * (std::f32::consts::TAU * 1000.0 * t).sin();
                out.extend([value, value]);
                frame += 1;
            }
        }
        out
    }

    #[test]
    fn true_peak_holds_the_highest_and_resets() {
        // A quarter-rate tone sampled off its crests: samples at 0.354, the
        // true peak at 0.5 (-6 dBTP). Pushed in odd-sized pieces.
        #[allow(clippy::cast_precision_loss)]
        let tone: Vec<f32> = (0..48_000)
            .flat_map(|frame| {
                let t = frame as f32 / 48_000.0;
                let value = 0.5
                    * (std::f32::consts::TAU * 12_000.0 * t + std::f32::consts::FRAC_PI_4).sin();
                [value, value]
            })
            .collect();
        let mut live = LiveLoudness::default();
        assert!(live.levels().true_peak.is_infinite());
        for piece in tone.chunks(2 * 997) {
            live.push(piece);
        }
        let held = live.levels().true_peak;
        assert!((held + 6.02).abs() < 0.3, "{held} dBTP");
        // Quieter audio afterwards keeps the highest.
        live.push(&vec![0.1; 2 * 9_600]);
        assert!((live.levels().true_peak - held).abs() < f32::EPSILON);
        live.reset();
        assert!(live.levels().true_peak.is_infinite());
        live.push(&vec![0.1; 2 * 9_600]);
        // A step from silence to 0.1 (-20 dBFS) overshoots a little
        // between samples, as a reconstructed step does.
        let after = live.levels().true_peak;
        assert!((-20.0..-18.5).contains(&after), "{after} dBTP after reset");
    }

    #[test]
    fn loudness_range_follows_tech_3342() -> Result<(), crate::AudioError> {
        // 20 s at -20 then 20 s at -30 LUFS: a range of 10 LU.
        for (levels, expected) in [
            (vec![(-20.0, 20), (-30.0, 20)], 10.0),
            // A louder second half: 5 LU; a steady level: none.
            (vec![(-20.0, 20), (-15.0, 20)], 5.0),
            (vec![(-23.0, 10)], 0.0),
        ] {
            let samples = steps_of(&levels);
            let mut exact = LoudnessMeter::default();
            exact.push(&samples)?;
            let range = exact.loudness_range();
            assert!((range - expected).abs() < 1.0, "{levels:?}: {range} LU");
            let mut live = LiveLoudness::default();
            for piece in samples.chunks(2 * 4_096) {
                live.push(piece);
            }
            let measured = f64::from(live.levels().range);
            assert!(
                (measured - range).abs() < 0.2,
                "{levels:?}: live {measured} vs {range}"
            );
        }
        let mut short = LoudnessMeter::default();
        short.push(&steps_of(&[(-20.0, 2)]))?;
        assert!(short.loudness_range().abs() < f64::EPSILON, "under 3 s");
        Ok(())
    }
}
