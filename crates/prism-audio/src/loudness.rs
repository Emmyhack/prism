//! ITU-R BS.1770 / EBU R128 integrated loudness: K-weighting, 400 ms blocks
//! every 100 ms, an absolute gate at -70 LUFS and a relative gate 10 LU
//! below the absolute-gated mean.
//!
//! [`LoudnessMeter`] takes the programme in pieces and keeps one energy per
//! 100 ms step, so an hour of audio needs about 300 KB rather than the whole
//! programme in memory.

use super::{AudioError, TruePeak};

/// Steps in a 3 s short-term window.
pub(crate) const SHORT_TERM_STEPS: usize = 30;
pub(crate) const BLOCK_STEPS: usize = 4;
pub(crate) const STEP_FRAMES: usize = 4_800;
pub(crate) const BLOCK_FRAMES: f64 = 19_200.0;
pub(crate) const ABSOLUTE_GATE: f64 = -70.0;

/// Result of an ITU-R BS.1770 / EBU R128 integrated loudness measurement.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct IntegratedLoudness {
    /// Gated programme loudness in LUFS. Digital silence is negative infinity.
    pub lufs: f64,
    /// Number of overlapping 400 ms blocks considered before gating.
    pub block_count: usize,
    /// Number of blocks retained by both the -70 LUFS absolute gate and the
    /// relative gate 10 LU below the absolute-gated mean.
    pub gated_block_count: usize,
}

/// Measures stereo programme loudness using BS.1770 K-weighting and EBU R128
/// integrated gating.
///
/// Input must be interleaved stereo at 48 kHz. The meter evaluates 400 ms
/// blocks at 100 ms intervals, applies the -70 LUFS absolute gate, then the
/// relative gate 10 LU below the remaining programme mean. A shorter final
/// fragment is intentionally excluded.
///
/// # Errors
///
/// Returns [`AudioError::UnsupportedLoudnessSampleRate`],
/// [`AudioError::OddInterleavedBuffer`], or [`AudioError::NonFiniteSample`]
/// for invalid input.
pub fn measure_integrated_loudness(
    samples: &[f32],
    sample_rate: u32,
) -> Result<IntegratedLoudness, AudioError> {
    if sample_rate != 48_000 {
        return Err(AudioError::UnsupportedLoudnessSampleRate);
    }
    let mut meter = LoudnessMeter::default();
    meter.push(samples)?;
    Ok(meter.integrated())
}

/// Integrated loudness and sample peak of 48 kHz interleaved stereo fed in
/// any number of pieces; the result does not depend on how it is split.
#[derive(Clone, Debug, Default)]
pub struct LoudnessMeter {
    left: KWeighting,
    right: KWeighting,
    /// K-weighted energy summed over the current, unfinished step.
    partial: f64,
    /// Frames in the current step.
    partial_frames: usize,
    /// Summed K-weighted energy of each whole 100 ms step.
    steps: Vec<f64>,
    peak: f32,
    true_peak: TruePeak,
}

impl LoudnessMeter {
    /// Adds interleaved stereo samples that follow those already pushed.
    ///
    /// # Errors
    ///
    /// Returns [`AudioError::OddInterleavedBuffer`] or
    /// [`AudioError::NonFiniteSample`]; the meter is unchanged then.
    pub fn push(&mut self, samples: &[f32]) -> Result<(), AudioError> {
        if !samples.len().is_multiple_of(2) {
            return Err(AudioError::OddInterleavedBuffer);
        }
        if samples.iter().any(|sample| !sample.is_finite()) {
            return Err(AudioError::NonFiniteSample);
        }
        self.true_peak.push(samples);
        for frame in samples.chunks_exact(2) {
            self.peak = self.peak.max(frame[0].abs()).max(frame[1].abs());
            let left = self.left.process(f64::from(frame[0]));
            let right = self.right.process(f64::from(frame[1]));
            self.partial += left * left + right * right;
            self.partial_frames += 1;
            if self.partial_frames == STEP_FRAMES {
                self.steps.push(self.partial);
                self.partial = 0.0;
                self.partial_frames = 0;
            }
        }
        Ok(())
    }

    /// Largest absolute sample so far (sample peak, not true peak).
    #[must_use]
    pub const fn sample_peak(&self) -> f32 {
        self.peak
    }

    /// Largest magnitude between samples so far (BS.1770 true peak, 4x
    /// oversampled), linear.
    #[must_use]
    pub const fn true_peak(&self) -> f32 {
        self.true_peak.peak()
    }

    /// Loudness range in LU (EBU Tech 3342): 3 s windows every 100 ms,
    /// gated at -70 LUFS and 20 LU under their mean, then the 95th minus
    /// the 10th percentile; 0 for less than 3 s or silence.
    #[must_use]
    pub fn loudness_range(&self) -> f64 {
        #[allow(clippy::cast_precision_loss)]
        let window_frames = (SHORT_TERM_STEPS * STEP_FRAMES) as f64;
        let windows: Vec<f64> = self
            .steps
            .windows(SHORT_TERM_STEPS)
            .map(|window| window.iter().sum::<f64>() / window_frames)
            .filter(|energy| energy_to_lufs(*energy) >= ABSOLUTE_GATE)
            .collect();
        if windows.is_empty() {
            return 0.0;
        }
        #[allow(clippy::cast_precision_loss)]
        let mean = windows.iter().sum::<f64>() / windows.len() as f64;
        let gate = energy_to_lufs(mean) - 20.0;
        let mut kept: Vec<f64> = windows
            .into_iter()
            .map(energy_to_lufs)
            .filter(|lufs| *lufs >= gate)
            .collect();
        kept.sort_by(f64::total_cmp);
        #[allow(
            clippy::cast_possible_truncation,
            clippy::cast_precision_loss,
            clippy::cast_sign_loss
        )]
        let at = |fraction: f64| kept[(fraction * (kept.len() - 1) as f64).round() as usize];
        at(0.95) - at(0.10)
    }

    /// Gated loudness of everything pushed so far.
    #[must_use]
    pub fn integrated(&self) -> IntegratedLoudness {
        let energies: Vec<f64> = self
            .steps
            .windows(BLOCK_STEPS)
            .map(|block| block.iter().sum::<f64>() / BLOCK_FRAMES)
            .collect();
        let absolute: Vec<f64> = energies
            .iter()
            .copied()
            .filter(|energy| energy_to_lufs(*energy) >= ABSOLUTE_GATE)
            .collect();
        if absolute.is_empty() {
            return IntegratedLoudness {
                lufs: f64::NEG_INFINITY,
                block_count: energies.len(),
                gated_block_count: 0,
            };
        }
        #[allow(clippy::cast_precision_loss)]
        let absolute_mean = absolute.iter().sum::<f64>() / absolute.len() as f64;
        let relative_gate = energy_to_lufs(absolute_mean) - 10.0;
        let gated: Vec<f64> = absolute
            .into_iter()
            .filter(|energy| energy_to_lufs(*energy) >= relative_gate)
            .collect();
        #[allow(clippy::cast_precision_loss)]
        let mean = gated.iter().sum::<f64>() / gated.len() as f64;
        IntegratedLoudness {
            lufs: energy_to_lufs(mean),
            block_count: energies.len(),
            gated_block_count: gated.len(),
        }
    }
}

pub(crate) fn energy_to_lufs(energy: f64) -> f64 {
    if energy == 0.0 {
        f64::NEG_INFINITY
    } else {
        -0.691 + 10.0 * energy.log10()
    }
}

#[derive(Clone, Copy, Debug, Default)]
struct BiquadState {
    input_1: f64,
    input_2: f64,
    output_1: f64,
    output_2: f64,
}

impl BiquadState {
    fn process(&mut self, input: f64, numerator: [f64; 3], denominator: [f64; 2]) -> f64 {
        let output =
            numerator[0] * input + numerator[1] * self.input_1 + numerator[2] * self.input_2
                - denominator[0] * self.output_1
                - denominator[1] * self.output_2;
        self.input_2 = self.input_1;
        self.input_1 = input;
        self.output_2 = self.output_1;
        self.output_1 = output;
        output
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct KWeighting {
    shelf: BiquadState,
    high_pass: BiquadState,
}

impl KWeighting {
    pub(crate) fn process(&mut self, input: f64) -> f64 {
        // BS.1770 reference coefficients for 48 kHz.
        let shelved = self.shelf.process(
            input,
            [
                1.535_124_859_586_97,
                -2.691_696_189_406_38,
                1.198_392_810_852_85,
            ],
            [-1.690_659_293_182_41, 0.732_480_774_215_85],
        );
        self.high_pass.process(
            shelved,
            [1.0, -2.0, 1.0],
            [-1.990_047_454_833_98, 0.990_072_250_366_21],
        )
    }
}

#[cfg(test)]
mod tests {
    use super::{LoudnessMeter, measure_integrated_loudness};

    #[test]
    fn pieces_measure_like_the_whole() -> Result<(), super::AudioError> {
        #[allow(clippy::cast_precision_loss)]
        let samples: Vec<f32> = (0..3 * 48_000)
            .flat_map(|frame| {
                let t = frame as f32 / 48_000.0;
                let value = 0.3 * (std::f32::consts::TAU * 997.0 * t).sin() * (1.0 + t).recip();
                [value, -0.5 * value]
            })
            .collect();
        let whole = measure_integrated_loudness(&samples, 48_000)?;
        let mut meter = LoudnessMeter::default();
        for piece in samples.chunks(2 * 1_237) {
            meter.push(piece)?;
        }
        let pieces = meter.integrated();
        assert_eq!(pieces, whole);
        assert!((meter.sample_peak() - 0.3).abs() < 1e-3);
        assert_eq!(whole.block_count, 27);
        Ok(())
    }
}
