//! Finding mains hum (`docs/QUESTIONS.md`, "Hum detection"): whether a
//! recording carries a steady 50 or 60 Hz buzz, and its exact frequency.
//!
//! The audio is mixed to mono and averaged down to [`RATE`] Hz, which keeps
//! the hum's first harmonics, for up to [`MAX_SECONDS`]. A Hann-windowed
//! Goertzel filter then reads the power at each harmonic. Hum is a line far
//! narrower than speech or music, so it is compared with the power a few
//! hertz either side: a harmonic counts when it stands at least
//! [`PROMINENCE_DB`] above its neighbours.

use super::AudioError;
use std::f64::consts::TAU;

/// Rate the audio is reduced to before analysis.
const RATE: u32 = 2_000;
/// Input frames averaged into one analysed sample.
const DECIMATION: usize = (super::MIX_SAMPLE_RATE / RATE) as usize;
/// Most audio analysed; enough for a frequency to well under 0.1 Hz.
pub const MAX_SECONDS: u32 = 30;
/// Least audio that can be judged.
const MIN_SECONDS: f64 = 1.0;
/// Harmonics read at each candidate, the fundamental first.
const HARMONICS: u32 = 4;
/// Harmonics that must stand out: one alone could be a held note.
const MIN_HARMONICS: u32 = 2;
/// How far above its neighbours a harmonic must stand, in dB.
pub const PROMINENCE_DB: f32 = 10.0;
/// Neighbours either side of each harmonic, in Hz.
const NEIGHBOURS: [f64; NEIGHBOUR_COUNT as usize] = [2.5, 3.5, 4.5];
const NEIGHBOUR_COUNT: u32 = 3;
/// How far either side of 50 or 60 Hz the frequency is searched, in Hz.
const SEARCH_HZ: f64 = 1.5;
/// Step of that search, in Hz.
const STEP_HZ: f64 = 0.05;

/// Hum found in a recording.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Hum {
    /// Fundamental frequency in Hz, within 1.5 Hz of 50 or 60.
    pub frequency_hz: f32,
    /// Harmonics that stand out from their neighbours, fundamental included.
    pub harmonics: u32,
    /// How far the strongest harmonic stands above its neighbours, in dB.
    pub prominence_db: f32,
}

/// Collects audio to look for hum in; push interleaved stereo at the mix
/// rate, then call [`HumDetector::finish`].
#[derive(Clone, Debug, Default)]
pub struct HumDetector {
    samples: Vec<f64>,
    sum: f64,
    count: usize,
}

impl HumDetector {
    /// Adds interleaved stereo samples that follow those already pushed;
    /// audio past [`MAX_SECONDS`] is ignored.
    ///
    /// # Errors
    ///
    /// Returns [`AudioError::OddInterleavedBuffer`] or
    /// [`AudioError::NonFiniteSample`]; the detector is unchanged then.
    pub fn push(&mut self, samples: &[f32]) -> Result<(), AudioError> {
        if !samples.len().is_multiple_of(2) {
            return Err(AudioError::OddInterleavedBuffer);
        }
        if samples.iter().any(|sample| !sample.is_finite()) {
            return Err(AudioError::NonFiniteSample);
        }
        for frame in samples.chunks_exact(2) {
            if self.full() {
                break;
            }
            self.sum += f64::from(frame[0]) + f64::from(frame[1]);
            self.count += 1;
            if self.count == DECIMATION {
                #[allow(clippy::cast_precision_loss)]
                self.samples.push(self.sum / (2 * DECIMATION) as f64);
                (self.sum, self.count) = (0.0, 0);
            }
        }
        Ok(())
    }

    /// Whether no more audio is needed.
    #[must_use]
    pub fn full(&self) -> bool {
        self.samples.len() >= (RATE * MAX_SECONDS) as usize
    }

    /// The hum in what was pushed, or None when there is none, or less
    /// than a second of audio.
    #[must_use]
    pub fn finish(&self) -> Option<Hum> {
        #[allow(clippy::cast_precision_loss)]
        let length = self.samples.len() as f64;
        if length < MIN_SECONDS * f64::from(RATE) {
            return None;
        }
        let windowed: Vec<f64> = self
            .samples
            .iter()
            .enumerate()
            .map(|(index, sample)| {
                #[allow(clippy::cast_precision_loss)]
                let phase = index as f64 / (length - 1.0);
                sample * 0.5 * (1.0 - (TAU * phase).cos())
            })
            .collect();
        // Each mains family's exact line is found; the one standing higher wins.
        let (frequency, decibels) = [50.0, 60.0]
            .into_iter()
            .map(|base| {
                let frequency = fine_tune(&windowed, base);
                (frequency, prominence(&windowed, frequency).0)
            })
            .max_by(|a, b| a.1.iter().sum::<f64>().total_cmp(&b.1.iter().sum::<f64>()))?;
        let standing = decibels
            .iter()
            .filter(|decibels| **decibels >= f64::from(PROMINENCE_DB))
            .count();
        #[allow(clippy::cast_possible_truncation)]
        let prominence_db = decibels.iter().copied().fold(f64::NEG_INFINITY, f64::max) as f32;
        #[allow(clippy::cast_possible_truncation)]
        let harmonics = standing as u32;
        (harmonics >= MIN_HARMONICS).then_some(Hum {
            #[allow(clippy::cast_possible_truncation)]
            frequency_hz: frequency as f32,
            harmonics,
            prominence_db,
        })
    }
}

/// Power of `samples` at `frequency` Hz (Goertzel).
fn power(samples: &[f64], frequency: f64) -> f64 {
    let coefficient = 2.0 * (TAU * frequency / f64::from(RATE)).cos();
    let (mut previous, mut before) = (0.0, 0.0);
    for sample in samples {
        let current = sample + coefficient * previous - before;
        before = previous;
        previous = current;
    }
    (previous * previous + before * before - coefficient * previous * before).max(f64::MIN_POSITIVE)
}

/// How far each harmonic of `fundamental` stands above its neighbours in
/// dB, and the neighbours' mean power at each.
fn prominence(
    samples: &[f64],
    fundamental: f64,
) -> ([f64; HARMONICS as usize], [f64; HARMONICS as usize]) {
    let mut decibels = [0.0; HARMONICS as usize];
    let mut levels = [0.0; HARMONICS as usize];
    for (index, harmonic) in (1..=HARMONICS).enumerate() {
        let centre = fundamental * f64::from(harmonic);
        let around = NEIGHBOURS
            .iter()
            .flat_map(|offset| [centre - offset, centre + offset])
            .map(|frequency| power(samples, frequency))
            .sum::<f64>()
            / f64::from(2 * NEIGHBOUR_COUNT);
        decibels[index] = 10.0 * (power(samples, centre) / around).log10();
        levels[index] = around;
    }
    (decibels, levels)
}

/// The frequency near `base` whose harmonics stand highest above the
/// neighbourhood level at `base`'s harmonics.
fn fine_tune(samples: &[f64], base: f64) -> f64 {
    let (_, levels) = prominence(samples, base);
    #[allow(clippy::cast_possible_truncation)]
    let steps = (2.0 * SEARCH_HZ / STEP_HZ).round() as i32;
    (0..=steps)
        .map(|step| base - SEARCH_HZ + f64::from(step) * STEP_HZ)
        .map(|frequency| {
            let total = (1..=HARMONICS)
                .zip(levels)
                .map(|(harmonic, level)| power(samples, frequency * f64::from(harmonic)) / level)
                .sum::<f64>();
            (frequency, total)
        })
        .max_by(|a, b| a.1.total_cmp(&b.1))
        .map_or(base, |(frequency, _)| frequency)
}

#[cfg(test)]
mod tests {
    use super::{HumDetector, MAX_SECONDS};
    use std::f64::consts::TAU;

    /// `seconds` of stereo: a hum at `hum` Hz with three harmonics (or
    /// none), under noise and a wandering tone like speech.
    fn recording(seconds: f64, hum: Option<f64>) -> Vec<f32> {
        let rate = f64::from(crate::MIX_SAMPLE_RATE);
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let frames = (seconds * rate) as usize;
        let mut seed = 0x2545_f491_u32;
        let mut noise = move || {
            seed ^= seed << 13;
            seed ^= seed >> 17;
            seed ^= seed << 5;
            f64::from(seed) / f64::from(u32::MAX) - 0.5
        };
        let mut smooth = 0.0;
        (0..frames)
            .flat_map(|frame| {
                #[allow(clippy::cast_precision_loss)]
                let time = frame as f64 / rate;
                // Low, rumbling noise in syllables, like speech.
                smooth += 0.05 * (noise() - smooth);
                let voice = 3.0 * smooth * (0.5 + 0.5 * (TAU * 3.3 * time).sin()).powi(2);
                let buzz = hum.map_or(0.0, |hum| {
                    (1..=4)
                        .map(|harmonic| {
                            let harmonic = f64::from(harmonic);
                            0.02 / harmonic * (TAU * hum * harmonic * time).sin()
                        })
                        .sum()
                });
                #[allow(clippy::cast_possible_truncation)]
                let sample = (voice + buzz + 0.1 * noise()) as f32;
                [sample, sample]
            })
            .collect()
    }

    fn detect(samples: &[f32]) -> Option<super::Hum> {
        let mut detector = HumDetector::default();
        for block in samples.chunks(1_024) {
            detector.push(block).ok()?;
        }
        detector.finish()
    }

    #[test]
    fn finds_the_mains_family_and_its_exact_frequency() -> Result<(), String> {
        for hum in [50.0, 60.0, 49.6, 60.4] {
            let Some(found) = detect(&recording(6.0, Some(hum))) else {
                return Err(format!("no hum found at {hum} Hz"));
            };
            assert!(
                (f64::from(found.frequency_hz) - hum).abs() < 0.06,
                "{hum} Hz found as {found:?}"
            );
            assert!(found.harmonics >= 2, "{found:?}");
        }
        Ok(())
    }

    #[test]
    fn clean_short_and_bad_audio_have_no_hum() {
        assert_eq!(detect(&recording(6.0, None)), None);
        assert_eq!(detect(&recording(0.5, Some(50.0))), None);
        let mut detector = HumDetector::default();
        assert!(detector.push(&[0.0]).is_err());
        assert!(detector.push(&[0.0, f32::NAN]).is_err());
        let silent = vec![0.0; 48_000 * 2 * (MAX_SECONDS as usize + 1)];
        for block in silent.chunks(48_000) {
            assert!(detector.push(block).is_ok());
        }
        assert!(detector.full());
        assert_eq!(detector.finish(), None, "silence");
    }
}
