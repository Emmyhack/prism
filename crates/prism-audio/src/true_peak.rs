//! ITU-R BS.1770 true peak: the signal's peak between samples, estimated by
//! 4x oversampling (Annex 2). A peak between two samples can be up to about
//! 3 dB above both, and lossy encoders and converters reproduce it, so a
//! ceiling on sample peaks alone can still clip after encoding.
//!
//! The interpolator is a windowed sinc with 12 taps per phase, as in the
//! Recommendation's example filter; phase 0 is the sample itself, so the true
//! peak is never below the sample peak.

/// Output samples per input sample.
const PHASES: usize = 4;
/// Input samples each output sample is interpolated from.
const TAPS: usize = 12;
/// Input samples between the newest sample and the one phase 0 reproduces.
const DELAY: usize = TAPS / 2 - 1;

/// Largest absolute value of 48 kHz interleaved stereo at 4x the rate.
#[derive(Clone, Debug)]
pub struct TruePeak {
    kernel: [[f32; TAPS]; PHASES],
    /// The latest `TAPS` samples of each channel, newest first.
    history: [[f32; TAPS]; 2],
    peak: f32,
}

impl Default for TruePeak {
    #[allow(clippy::cast_precision_loss)]
    fn default() -> Self {
        let mut kernel = [[0.0_f32; TAPS]; PHASES];
        for (phase, taps) in kernel.iter_mut().enumerate() {
            for (k, tap) in taps.iter_mut().enumerate() {
                // Distance, in input samples, from the tap to the output.
                let u = DELAY as f64 + phase as f64 / PHASES as f64 - k as f64;
                let sinc = if u == 0.0 {
                    1.0
                } else {
                    (std::f64::consts::PI * u).sin() / (std::f64::consts::PI * u)
                };
                let half = TAPS as f64 / 2.0;
                let window = 0.5 * (1.0 + (std::f64::consts::PI * u / half).cos());
                #[allow(clippy::cast_possible_truncation)]
                let value = (sinc * window) as f32;
                *tap = value;
            }
            // Unity gain at DC for every phase.
            let sum: f32 = taps.iter().sum();
            for tap in taps.iter_mut() {
                *tap /= sum;
            }
        }
        Self {
            kernel,
            history: [[0.0; TAPS]; 2],
            peak: 0.0,
        }
    }
}

impl TruePeak {
    /// Frames between a frame pushed and the newest one its interpolation
    /// covers: [`Self::push_frame`] reports the stretch ending this many
    /// frames back.
    pub const LATENCY: usize = DELAY;

    /// Adds interleaved stereo samples that follow those already pushed;
    /// non-finite samples count as silence and a trailing half frame is
    /// ignored.
    pub fn push(&mut self, samples: &[f32]) {
        for frame in samples.chunks_exact(2) {
            self.push_frame([frame[0], frame[1]]);
        }
    }

    /// Adds one stereo frame and returns the largest interpolated magnitude
    /// it completes: the stretch from [`Self::LATENCY`] + 1 frames back to
    /// [`Self::LATENCY`] frames back, both channels.
    pub fn push_frame(&mut self, frame: [f32; 2]) -> f32 {
        let mut largest = 0.0_f32;
        for (history, sample) in self.history.iter_mut().zip(frame) {
            history.copy_within(0..TAPS - 1, 1);
            history[0] = if sample.is_finite() { sample } else { 0.0 };
            for taps in &self.kernel {
                let value: f32 = taps.iter().zip(history.iter()).map(|(t, x)| t * x).sum();
                largest = largest.max(value.abs());
            }
        }
        self.peak = self.peak.max(largest);
        largest
    }

    /// Starts again from silence, keeping the filter.
    pub fn reset(&mut self) {
        self.history = [[0.0; TAPS]; 2];
        self.peak = 0.0;
    }

    /// The largest interpolated magnitude so far (linear). Samples still in
    /// the filter's look-ahead count once they are followed by `DELAY` more.
    #[must_use]
    pub const fn peak(&self) -> f32 {
        self.peak
    }

    /// [`Self::peak`] in dBTP; negative infinity for silence.
    #[must_use]
    pub fn dbtp(&self) -> f32 {
        if self.peak > 0.0 {
            20.0 * self.peak.log10()
        } else {
            f32::NEG_INFINITY
        }
    }
}

#[cfg(test)]
mod tests {
    use super::TruePeak;

    /// A full-scale sine at `frequency`, sampled at a phase offset, stereo.
    #[allow(clippy::cast_precision_loss)]
    fn sine(frequency: f32, phase: f32, amplitude: f32) -> Vec<f32> {
        (0..48_000)
            .flat_map(|frame| {
                let t = frame as f32 / 48_000.0;
                let value = amplitude * (std::f32::consts::TAU * frequency * t + phase).sin();
                [value, value]
            })
            .collect()
    }

    #[test]
    fn finds_the_peak_between_samples() {
        // A quarter-rate sine sampled 45 degrees off its crests: every sample
        // is at 0.707, 3 dB under the true peak of 1.
        let mut meter = TruePeak::default();
        meter.push(&sine(12_000.0, std::f32::consts::FRAC_PI_4, 1.0));
        assert!(meter.dbtp().abs() < 0.3, "{} dBTP", meter.dbtp());
        // Slow signals peak on their samples: true peak equals sample peak.
        let mut slow = TruePeak::default();
        slow.push(&sine(997.0, 0.0, 0.5));
        assert!((slow.peak() - 0.5).abs() < 0.005, "{}", slow.peak());
        // A step from silence overshoots between samples, as a reconstructed
        // step does; the peak is never below the sample peak.
        let mut step = TruePeak::default();
        step.push(&[0.25; 2 * 100]);
        assert!((0.25..0.3).contains(&step.peak()), "{}", step.peak());
        step.reset();
        assert!(step.peak().abs() < f32::EPSILON);
        step.push(&sine(997.0, 0.0, 0.5));
        assert!(
            (step.peak() - slow.peak()).abs() < 1e-6,
            "reset clears the history"
        );
        let mut silent = TruePeak::default();
        silent.push(&[0.0; 64]);
        assert!(silent.dbtp().is_infinite());
    }
}
