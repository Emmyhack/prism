//! Telling speakers apart on this machine (`docs/QUESTIONS.md`, "Speaker
//! identification (#720)"): each stretch of speech is summarised by its
//! voice's spectral shape (the average and spread of its mel-frequency
//! cepstrum), and stretches that sound alike are grouped by agglomerative
//! clustering. No model or network is involved, so it is approximate: it
//! separates clearly different voices, and the user names and corrects
//! the speakers.

use crate::MediaError;
use crate::speech::read_wav16;
use std::path::Path;

/// Analysis frame and hop, in samples at 16 kHz (25 ms and 10 ms).
const FRAME: usize = 400;
const HOP: usize = 160;
/// FFT length, the next power of two above [`FRAME`].
const FFT: usize = 512;
/// Mel bands, and cepstral coefficients kept (c1 to c12).
const BANDS: usize = 26;
const CEPSTRA: usize = 12;
/// Frames quieter than this (RMS, dBFS) are not voice.
const VOICED_DBFS: f32 = -40.0;
/// Fewest voiced frames a stretch needs to be judged on its own.
const FEWEST_FRAMES: usize = 15;
/// Stretches closer than this (in frame standard deviations per
/// coefficient, averaged) are the same voice. Measured on synthesised
/// speech: one voice's sentences sit 0.1 to 0.25 apart, two voices' 0.5
/// or more.
const SAME_VOICE: f32 = 0.38;

/// In-place iterative radix-2 FFT of `re` and `im` (equal power-of-two
/// lengths).
fn fft(re: &mut [f32], im: &mut [f32]) {
    let n = re.len();
    let mut j = 0;
    for i in 1..n {
        let mut bit = n >> 1;
        while j & bit != 0 {
            j ^= bit;
            bit >>= 1;
        }
        j |= bit;
        if i < j {
            re.swap(i, j);
            im.swap(i, j);
        }
    }
    let mut length = 2;
    while length <= n {
        #[allow(clippy::cast_precision_loss)]
        let angle = -2.0 * std::f32::consts::PI / length as f32;
        for start in (0..n).step_by(length) {
            for k in 0..length / 2 {
                #[allow(clippy::cast_precision_loss)]
                let (sin, cos) = (angle * k as f32).sin_cos();
                let (a, b) = (start + k, start + k + length / 2);
                let (xr, xi) = (re[b] * cos - im[b] * sin, re[b] * sin + im[b] * cos);
                re[b] = re[a] - xr;
                im[b] = im[a] - xi;
                re[a] += xr;
                im[a] += xi;
            }
        }
        length <<= 1;
    }
}

fn mel(hz: f32) -> f32 {
    2595.0 * (1.0 + hz / 700.0).log10()
}

fn hz(mel: f32) -> f32 {
    700.0 * (10_f32.powf(mel / 2595.0) - 1.0)
}

/// Triangular mel filters over the FFT bins at 16 kHz, 100 Hz to 7.6 kHz.
fn filters() -> Vec<Vec<(usize, f32)>> {
    let (low, high) = (mel(100.0), mel(7600.0));
    #[allow(clippy::cast_precision_loss)]
    let edges: Vec<f32> = (0..BANDS + 2)
        .map(|index| hz(low + (high - low) * index as f32 / (BANDS + 1) as f32))
        .collect();
    #[allow(clippy::cast_precision_loss)]
    let bin_hz = 16_000.0 / FFT as f32;
    (0..BANDS)
        .map(|band| {
            let (left, centre, right) = (edges[band], edges[band + 1], edges[band + 2]);
            (0..=FFT / 2)
                .filter_map(|bin| {
                    #[allow(clippy::cast_precision_loss)]
                    let at = bin as f32 * bin_hz;
                    let weight = if at > left && at <= centre {
                        (at - left) / (centre - left)
                    } else if at > centre && at < right {
                        (right - at) / (right - centre)
                    } else {
                        0.0
                    };
                    (weight > 0.0).then_some((bin, weight))
                })
                .collect()
        })
        .collect()
}

/// The cepstrum (c1 to c12) of every voiced frame starting in
/// `from..to` (samples).
#[allow(clippy::cast_precision_loss)]
fn voiced_cepstra(samples: &[i16], (from, to): (usize, usize)) -> Vec<[f32; CEPSTRA]> {
    let filters = filters();
    let threshold = 10_f32.powf(VOICED_DBFS / 20.0);
    let window: Vec<f32> = (0..FRAME)
        .map(|n| 0.5 - 0.5 * (2.0 * std::f32::consts::PI * n as f32 / (FRAME - 1) as f32).cos())
        .collect();
    let mut found = Vec::new();
    let mut start = from;
    while start + FRAME <= to.min(samples.len()) {
        let frame: Vec<f32> = samples[start..start + FRAME]
            .iter()
            .map(|&sample| f32::from(sample) / f32::from(i16::MAX))
            .collect();
        start += HOP;
        let rms = (frame.iter().map(|value| value * value).sum::<f32>() / FRAME as f32).sqrt();
        if rms < threshold {
            continue;
        }
        let mut re = vec![0.0; FFT];
        let mut im = vec![0.0; FFT];
        for (index, value) in frame.iter().enumerate() {
            re[index] = value * window[index];
        }
        fft(&mut re, &mut im);
        let energies: Vec<f32> = filters
            .iter()
            .map(|filter| {
                let power: f32 = filter
                    .iter()
                    .map(|&(bin, weight)| weight * (re[bin] * re[bin] + im[bin] * im[bin]))
                    .sum();
                (power + 1e-10).ln()
            })
            .collect();
        let mut cepstrum = [0.0; CEPSTRA];
        for (index, coefficient) in cepstrum.iter_mut().enumerate() {
            let order = (index + 1) as f32;
            *coefficient = energies
                .iter()
                .enumerate()
                .map(|(band, energy)| {
                    let band = band as f32;
                    energy * (std::f32::consts::PI * order * (band + 0.5) / BANDS as f32).cos()
                })
                .sum();
        }
        found.push(cepstrum);
    }
    found
}

/// The average and spread of `frames`' cepstra.
#[allow(clippy::cast_precision_loss)]
fn summary(frames: &[[f32; CEPSTRA]]) -> [f32; CEPSTRA * 2] {
    let count = frames.len().max(1) as f32;
    let mut summary = [0.0; CEPSTRA * 2];
    for index in 0..CEPSTRA {
        let mean = frames.iter().map(|frame| frame[index]).sum::<f32>() / count;
        let spread = (frames
            .iter()
            .map(|frame| (frame[index] - mean).powi(2))
            .sum::<f32>()
            / count)
            .sqrt();
        summary[index] = mean;
        summary[CEPSTRA + index] = spread;
    }
    summary
}

/// How far apart two summaries are, scaled per coefficient by `scale`.
fn distance(a: &[f32], b: &[f32], scale: &[f32]) -> f32 {
    #[allow(clippy::cast_precision_loss)]
    let dimensions = a.len() as f32;
    (a.iter()
        .zip(b)
        .zip(scale)
        .map(|((a, b), scale)| ((a - b) / scale).powi(2))
        .sum::<f32>()
        / dimensions)
        .sqrt()
}

/// Groups `points` by average-linkage clustering, merging while the
/// closest groups are nearer than `limit`; returns each point's group.
fn cluster(points: &[Vec<f32>], scale: &[f32], limit: f32) -> Vec<usize> {
    let mut groups: Vec<Vec<usize>> = (0..points.len()).map(|index| vec![index]).collect();
    loop {
        let mut best: Option<(usize, usize, f32)> = None;
        for first in 0..groups.len() {
            for second in first + 1..groups.len() {
                let mut total = 0.0;
                for &a in &groups[first] {
                    for &b in &groups[second] {
                        total += distance(&points[a], &points[b], scale);
                    }
                }
                #[allow(clippy::cast_precision_loss)]
                let average = total / (groups[first].len() * groups[second].len()) as f32;
                if best.is_none_or(|(_, _, nearest)| average < nearest) {
                    best = Some((first, second, average));
                }
            }
        }
        match best {
            Some((first, second, nearest)) if nearest < limit => {
                let merged = groups.remove(second);
                groups[first].extend(merged);
            }
            _ => break,
        }
    }
    let mut labels = vec![0; points.len()];
    for (group, members) in groups.iter().enumerate() {
        for &member in members {
            labels[member] = group;
        }
    }
    labels
}

/// Which speaker says each of `stretches` (seconds) of the 16 kHz mono
/// 16-bit WAV at `path`: speakers numbered from 0 in order of first
/// appearance. A stretch too short to judge takes the voice it is
/// closest to, else the speaker before it.
///
/// # Errors
///
/// Returns [`MediaError`] when the file is not 16 kHz mono 16-bit WAV.
pub fn identify_speakers(path: &Path, stretches: &[(f64, f64)]) -> Result<Vec<usize>, MediaError> {
    let (rate, samples) = read_wav16(path)?;
    if rate != 16_000 {
        return Err(MediaError::Transcription {
            message: "speaker identification needs 16 kHz speech".to_owned(),
        });
    }
    Ok(speakers_of(&samples, stretches))
}

/// [`identify_speakers`] over 16 kHz `samples`.
#[must_use]
pub fn speakers_of(samples: &[i16], stretches: &[(f64, f64)]) -> Vec<usize> {
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let at = |seconds: f64| (seconds.max(0.0) * 16_000.0) as usize;
    let frames: Vec<Vec<[f32; CEPSTRA]>> = stretches
        .iter()
        .map(|&(start, end)| voiced_cepstra(samples, (at(start), at(end))))
        .collect();
    // Each coefficient's spread over every voiced frame sets its scale, so
    // the ordinary variation of one voice counts for little.
    let all: Vec<[f32; CEPSTRA]> = frames.iter().flatten().copied().collect();
    let overall = summary(&all);
    let spread = &overall[CEPSTRA..];
    let scale: Vec<f32> = spread
        .iter()
        .chain(spread)
        .map(|value| value.max(1e-3))
        .collect();
    let judged: Vec<usize> = (0..stretches.len())
        .filter(|&index| frames[index].len() >= FEWEST_FRAMES)
        .collect();
    let points: Vec<Vec<f32>> = judged
        .iter()
        .map(|&index| summary(&frames[index]).to_vec())
        .collect();
    let groups = cluster(&points, &scale, SAME_VOICE);
    let mut raw: Vec<Option<usize>> = vec![None; stretches.len()];
    for (place, &index) in judged.iter().enumerate() {
        raw[index] = Some(groups[place]);
    }
    // Too short to judge: the nearest judged voice, else the one before.
    for index in 0..stretches.len() {
        if raw[index].is_some() || frames[index].is_empty() || points.is_empty() {
            continue;
        }
        let own = summary(&frames[index]);
        raw[index] = points
            .iter()
            .enumerate()
            .map(|(place, point)| (groups[place], distance(&own, point, &scale)))
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(group, _)| group);
    }
    let mut previous = None;
    for label in &mut raw {
        if label.is_none() {
            *label = previous;
        }
        previous = *label;
    }
    // Number speakers in order of first appearance.
    let mut order: Vec<usize> = Vec::new();
    raw.iter()
        .map(|label| {
            let group = label.unwrap_or(0);
            order
                .iter()
                .position(|&seen| seen == group)
                .unwrap_or_else(|| {
                    order.push(group);
                    order.len() - 1
                })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::{fft, speakers_of};

    /// `seconds` of a voice-like tone: harmonics of `pitch` Hz shaped by
    /// formants at `formants` Hz.
    #[allow(
        clippy::cast_possible_truncation,
        clippy::cast_precision_loss,
        clippy::cast_sign_loss
    )]
    fn voice(pitch: f32, formants: [f32; 2], seconds: f32) -> Vec<i16> {
        let count = (seconds * 16_000.0) as usize;
        (0..count)
            .map(|n| {
                let t = n as f32 / 16_000.0;
                let mut value = 0.0;
                let mut harmonic = pitch;
                while harmonic < 7000.0 {
                    let gain: f32 = formants
                        .iter()
                        .map(|formant| 1.0 / (1.0 + ((harmonic - formant) / 150.0).powi(2)))
                        .sum();
                    value += gain * (2.0 * std::f32::consts::PI * harmonic * t).sin();
                    harmonic += pitch;
                }
                (value * 2500.0).clamp(-32_000.0, 32_000.0) as i16
            })
            .collect()
    }

    #[test]
    fn the_fft_finds_a_tone() {
        let mut re: Vec<f32> = (0..512)
            .map(|n| {
                #[allow(clippy::cast_precision_loss)]
                let n = n as f32;
                (2.0 * std::f32::consts::PI * 32.0 * n / 512.0).sin()
            })
            .collect();
        let mut im = vec![0.0; 512];
        fft(&mut re, &mut im);
        let peak = (0..256)
            .max_by(|&a, &b| (re[a].hypot(im[a])).total_cmp(&re[b].hypot(im[b])))
            .unwrap_or(0);
        assert_eq!(peak, 32);
    }

    #[test]
    fn two_voices_alternate_and_one_voice_stays_one() {
        let (low, high) = (
            voice(110.0, [500.0, 1500.0], 1.0),
            voice(220.0, [800.0, 2400.0], 1.0),
        );
        let gap = vec![0_i16; 8000];
        let mut samples = Vec::new();
        let mut stretches = Vec::new();
        for part in [&low, &high, &low, &high] {
            #[allow(clippy::cast_precision_loss)]
            let start = samples.len() as f64 / 16_000.0;
            samples.extend_from_slice(part);
            stretches.push((start, start + 1.0));
            samples.extend_from_slice(&gap);
        }
        assert_eq!(speakers_of(&samples, &stretches), vec![0, 1, 0, 1]);
        let only: Vec<i16> = [&low, &gap, &low, &gap, &low]
            .into_iter()
            .flatten()
            .copied()
            .collect();
        assert_eq!(
            speakers_of(&only, &[(0.0, 1.0), (1.5, 2.5), (3.0, 4.0)]),
            vec![0, 0, 0]
        );
        // Silence takes the speaker before it.
        assert_eq!(speakers_of(&only, &[(0.0, 1.0), (1.1, 1.4)]), vec![0, 0]);
    }
}
