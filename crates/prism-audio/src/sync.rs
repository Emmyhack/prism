//! Lining up recordings of the same moment by their sound (multicam,
//! `docs/QUESTIONS.md`, "Multicam (#508)").
//!
//! Each recording becomes an onset envelope: how sharply its loudness rises
//! in each millisecond. Onsets are the same in every microphone's recording
//! of a clap or a word, whatever its gain, tone or distance, where the
//! waveforms themselves differ. The envelopes are cross-correlated with a
//! fast Fourier transform and the strongest match within the allowed range
//! wins, if it stands clear of every other.

use thiserror::Error;

/// Envelope steps per second: the result is to the millisecond.
pub const ENVELOPE_RATE: u32 = 1_000;

/// Why two recordings could not be lined up.
#[derive(Clone, Copy, Debug, Error, Eq, PartialEq)]
pub enum SyncError {
    /// One recording has no sound to match.
    #[error("a recording is silent")]
    Silent,
    /// The sample rate cannot give millisecond steps.
    #[error("the sample rate must be a positive multiple of 1000")]
    Rate,
    /// No offset matches clearly better than the others.
    #[error("the recordings do not clearly match")]
    NoClearMatch,
}

/// A match between two recordings.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SyncMatch {
    /// Milliseconds into `reference` at which `other` starts; negative when
    /// `other` starts first.
    pub offset_ms: i64,
    /// How well the envelopes agree there, from 0 to 1.
    pub strength: f64,
}

/// The weakest agreement accepted.
const MIN_STRENGTH: f64 = 0.2;
/// How much the best match must beat the best one at least
/// [`CLEARANCE_MS`] away.
const MIN_LEAD: f64 = 1.25;
/// How far from the best match a rival must be to count.
const CLEARANCE_MS: usize = 150;

/// Finds where `other` starts in `reference`, both mono at `rate` samples a
/// second, looking up to `max_offset_ms` either way.
///
/// # Errors
///
/// [`SyncError`] when a recording is silent, the rate is not a multiple of
/// 1000, or no offset matches clearly.
pub fn find_offset(
    reference: &[f32],
    other: &[f32],
    rate: u32,
    max_offset_ms: usize,
) -> Result<SyncMatch, SyncError> {
    if rate == 0 || !rate.is_multiple_of(ENVELOPE_RATE) {
        return Err(SyncError::Rate);
    }
    let step = (rate / ENVELOPE_RATE) as usize;
    let (a, b) = (onsets(reference, step), onsets(other, step));
    let (Some(a), Some(b)) = (normalised(a), normalised(b)) else {
        return Err(SyncError::Silent);
    };
    let size = (a.len() + b.len()).next_power_of_two();
    let correlation = cross_correlate(&a, &b, size);
    // correlation[k] compares a[t + k] with b[t]: `other` starting k
    // milliseconds into `reference`. Negative k wraps to the end.
    let signed = |value: usize| i64::try_from(value).unwrap_or(i64::MAX);
    let lag = |index: usize| -> i64 {
        if index < size / 2 {
            signed(index)
        } else {
            signed(index) - signed(size)
        }
    };
    let distance = |a: i64, b: i64| usize::try_from(a.abs_diff(b)).unwrap_or(usize::MAX);
    let allowed = |index: usize| distance(lag(index), 0) <= max_offset_ms;
    let best = (0..size)
        .filter(|index| allowed(*index))
        .max_by(|x, y| correlation[*x].total_cmp(&correlation[*y]))
        .ok_or(SyncError::NoClearMatch)?;
    let offset = lag(best);
    let rival = (0..size)
        .filter(|index| allowed(*index) && distance(lag(*index), offset) >= CLEARANCE_MS)
        .map(|index| correlation[index])
        .fold(0.0_f64, f64::max);
    // Each envelope has unit energy, so a perfect match over the whole
    // overlap scores 1; scale for the part that overlaps.
    let strength = correlation[best];
    if strength < MIN_STRENGTH || strength < rival * MIN_LEAD {
        return Err(SyncError::NoClearMatch);
    }
    Ok(SyncMatch {
        offset_ms: offset,
        strength: strength.min(1.0),
    })
}

/// A length as a float: lengths here stay far below 2^52.
#[allow(clippy::cast_precision_loss)]
const fn count(length: usize) -> f64 {
    length as f64
}

/// The rise in log loudness from each millisecond to the next, zero where
/// it falls.
fn onsets(samples: &[f32], step: usize) -> Vec<f64> {
    let loudness: Vec<f64> = samples
        .chunks(step)
        .map(|chunk| {
            let energy = chunk
                .iter()
                .map(|sample| f64::from(*sample).powi(2))
                .sum::<f64>()
                / count(chunk.len());
            (energy + 1e-10).ln()
        })
        .collect();
    let mut rises = vec![0.0; loudness.len()];
    for index in 1..loudness.len() {
        rises[index] = (loudness[index] - loudness[index - 1]).max(0.0);
    }
    rises
}

/// Removes the mean and scales to unit energy; `None` for no variation.
fn normalised(mut values: Vec<f64>) -> Option<Vec<f64>> {
    let mean = values.iter().sum::<f64>() / count(values.len().max(1));
    for value in &mut values {
        *value -= mean;
    }
    let energy = values.iter().map(|value| value * value).sum::<f64>().sqrt();
    (energy > 1e-9).then(|| values.into_iter().map(|value| value / energy).collect())
}

/// `result[k] = Σ a[t + k] · b[t]`, circular over `size`.
fn cross_correlate(a: &[f64], b: &[f64], size: usize) -> Vec<f64> {
    let mut fa = vec![(0.0, 0.0); size];
    let mut fb = vec![(0.0, 0.0); size];
    for (slot, value) in fa.iter_mut().zip(a) {
        slot.0 = *value;
    }
    for (slot, value) in fb.iter_mut().zip(b) {
        slot.0 = *value;
    }
    fft(&mut fa, false);
    fft(&mut fb, false);
    for (x, y) in fa.iter_mut().zip(&fb) {
        // a × conj(b)
        *x = (x.0 * y.0 + x.1 * y.1, x.1 * y.0 - x.0 * y.1);
    }
    fft(&mut fa, true);
    fa.into_iter().map(|value| value.0 / count(size)).collect()
}

/// In-place radix-2 FFT of a power-of-two length; `inverse` leaves the
/// result unscaled.
fn fft(values: &mut [(f64, f64)], inverse: bool) {
    let size = values.len();
    let mut j = 0;
    for i in 1..size {
        let mut bit = size >> 1;
        while j & bit != 0 {
            j ^= bit;
            bit >>= 1;
        }
        j |= bit;
        if i < j {
            values.swap(i, j);
        }
    }
    let sign = if inverse { 1.0 } else { -1.0 };
    let mut length = 2;
    while length <= size {
        let angle = sign * 2.0 * std::f64::consts::PI / count(length);
        let step = (angle.cos(), angle.sin());
        for start in (0..size).step_by(length) {
            let mut twiddle = (1.0, 0.0);
            for offset in 0..length / 2 {
                let (even, odd) = (values[start + offset], values[start + offset + length / 2]);
                let turned = (
                    odd.0 * twiddle.0 - odd.1 * twiddle.1,
                    odd.0 * twiddle.1 + odd.1 * twiddle.0,
                );
                values[start + offset] = (even.0 + turned.0, even.1 + turned.1);
                values[start + offset + length / 2] = (even.0 - turned.0, even.1 - turned.1);
                twiddle = (
                    twiddle.0 * step.0 - twiddle.1 * step.1,
                    twiddle.0 * step.1 + twiddle.1 * step.0,
                );
            }
        }
        length <<= 1;
    }
}

#[cfg(test)]
#[path = "sync_tests.rs"]
mod tests;
