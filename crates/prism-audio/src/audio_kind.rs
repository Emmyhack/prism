//! Telling what a recording holds (`docs/QUESTIONS.md`, "Automatic audio
//! types"): dialogue, music, sound effects or ambience, from how it sounds,
//! on this machine and without a trained model.
//!
//! The audio is mixed to mono at [`RATE`] Hz, for up to [`MAX_SECONDS`],
//! and cut into 20 ms frames. Each frame's level, zero crossings and pitch
//! (the strongest repeat between 70 and 500 Hz) are measured, and the
//! recording is described by how those behave over time:
//!
//! - Speech comes in syllables: its level dips many times a second and its
//!   pitch glides, voiced vowels alternating with unvoiced consonants.
//! - Music holds notes: pitch stays put for many frames, and the level is
//!   steadier. Drums repeat: the level rises and falls on a regular beat.
//! - Ambience is a steady bed: little pitch, little change in level.
//! - Sound effects are what is left: short, or bursts and silence.

use super::AudioError;

/// Rate the audio is reduced to before analysis.
const RATE: u32 = 16_000;
/// Input frames averaged into one analysed sample.
const DECIMATION: usize = (super::MIX_SAMPLE_RATE / RATE) as usize;
/// Most audio analysed.
pub const MAX_SECONDS: u32 = 30;
/// Samples in one analysed frame (20 ms).
const FRAME: usize = (RATE / 50) as usize;
/// Shortest and longest pitch period searched, in samples (500 and 70 Hz).
const PERIODS: (usize, usize) = ((RATE / 500) as usize, (RATE / 70) as usize);
/// Least repeat (normalized autocorrelation) for a frame to count as
/// pitched.
const PITCHED: f64 = 0.6;
/// Level below which a frame is silence, in dBFS.
const SILENCE_DB: f64 = -60.0;
/// How far below the loud level a frame may be and still be heard, in dB.
const RANGE_DB: f64 = 40.0;
/// How far below the typical level a dip goes, in dB.
const DIP_DB: f64 = 12.0;
/// Most change in period between frames of one held note, as a share.
const HELD: f64 = 0.012;
/// Least repeat of the level a beat later for a recording to be rhythmic.
const BEAT: f64 = 0.6;
/// How far the level's correlation must fall before a beat's peak.
const BEAT_DROP: f64 = 0.3;
/// Shortest and longest beat searched, in frames (0.3 and 1.5 seconds).
const BEATS: (usize, usize) = (15, 75);

/// How a recording behaves, measured over its heard frames.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct AudioTraits {
    /// Seconds analysed.
    pub seconds: f64,
    /// Share of frames that are heard (above the silence floor).
    pub heard: f64,
    /// Share of heard frames that are pitched.
    pub pitched: f64,
    /// Share of pitched frames whose pitch holds from the frame before.
    pub held: f64,
    /// Dips in level (a drop of [`DIP_DB`] below the typical level and back)
    /// per second.
    pub dips: f64,
    /// Spread (standard deviation) of heard frames' level, in dB.
    pub spread_db: f64,
    /// How regularly the level repeats, 0 to 1: the strongest correlation
    /// of the level with itself a beat later (0.3 to 1.5 seconds).
    pub beat: f64,
}

/// What a recording holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AudioKind {
    /// Speech.
    Dialogue,
    /// Instruments, singing or drums.
    Music,
    /// Sound effects: bursts, hits and whooshes.
    Effects,
    /// A steady background: room tone, rain, traffic.
    Ambience,
}

impl AudioTraits {
    /// What these traits sound like.
    #[must_use]
    pub fn kind(&self) -> AudioKind {
        let speech =
            self.beat < BEAT && self.dips >= 1.0 && self.pitched >= 0.2 && self.held < 0.55;
        let music = (self.pitched >= 0.3 && self.held >= 0.55)
            || (self.beat >= BEAT && self.seconds >= 3.0);
        let steady = self.heard >= 0.9 && self.spread_db < 6.0 && self.dips < 0.5;
        if speech {
            AudioKind::Dialogue
        } else if music {
            AudioKind::Music
        } else if steady && self.seconds >= 3.0 {
            if self.pitched >= 0.3 {
                AudioKind::Music
            } else {
                AudioKind::Ambience
            }
        } else {
            AudioKind::Effects
        }
    }
}

/// Collects audio to tell what it holds; push interleaved stereo at the
/// mix rate, then call [`AudioKindDetector::finish`].
#[derive(Clone, Debug, Default)]
pub struct AudioKindDetector {
    samples: Vec<f64>,
    sum: f64,
    count: usize,
}

/// One frame's measurements: level in dBFS, and pitch period in samples
/// when it is pitched.
#[derive(Clone, Copy, Debug)]
struct Frame {
    level_db: f64,
    period: Option<f64>,
}

impl AudioKindDetector {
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

    /// How what was pushed behaves, or None for less than half a second or
    /// silence.
    #[must_use]
    pub fn traits(&self) -> Option<AudioTraits> {
        let frames: Vec<Frame> = self.samples.chunks_exact(FRAME).map(measure).collect();
        if frames.len() < 25 {
            return None;
        }
        let loud = percentile(frames.iter().map(|frame| frame.level_db), 0.95);
        let floor = (loud - RANGE_DB).max(SILENCE_DB);
        if loud <= SILENCE_DB {
            return None;
        }
        let heard: Vec<&Frame> = frames
            .iter()
            .filter(|frame| frame.level_db > floor)
            .collect();
        #[allow(clippy::cast_precision_loss)]
        let (total, count) = (frames.len() as f64, heard.len().max(1) as f64);
        let pitched: Vec<f64> = heard.iter().filter_map(|frame| frame.period).collect();
        let held = frames
            .windows(2)
            .filter_map(|pair| Some((pair[0].period?, pair[1].period?)))
            .filter(|(before, after)| (after - before).abs() <= HELD * before)
            .count();
        let typical = percentile(heard.iter().map(|frame| frame.level_db), 0.5);
        let mean = heard.iter().map(|frame| frame.level_db).sum::<f64>() / count;
        let spread = (heard
            .iter()
            .map(|frame| (frame.level_db - mean).powi(2))
            .sum::<f64>()
            / count)
            .sqrt();
        // A dip: down past the dip line, counted when the level comes back.
        let (mut dips, mut low) = (0_u32, false);
        for frame in &frames {
            if frame.level_db < typical - DIP_DB {
                low = true;
            } else if low && frame.level_db >= typical - DIP_DB / 2.0 {
                dips += 1;
                low = false;
            }
        }
        let seconds = total / 50.0;
        let levels: Vec<f64> = frames
            .iter()
            .map(|frame| frame.level_db.max(floor))
            .collect();
        #[allow(clippy::cast_precision_loss)]
        Some(AudioTraits {
            seconds,
            heard: heard.len() as f64 / total,
            pitched: pitched.len() as f64 / count,
            held: held as f64 / pitched.len().max(1) as f64,
            dips: f64::from(dips) / seconds,
            spread_db: spread,
            beat: beat(&levels),
        })
    }

    /// What was pushed holds, or None when it is too short or silent.
    #[must_use]
    pub fn finish(&self) -> Option<AudioKind> {
        self.traits().map(|traits| traits.kind())
    }
}

/// The value `share` of the way up `values` (0 the least, 1 the most).
fn percentile(values: impl Iterator<Item = f64>, share: f64) -> f64 {
    let mut values: Vec<f64> = values.collect();
    values.sort_by(f64::total_cmp);
    #[allow(
        clippy::cast_precision_loss,
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss
    )]
    let index = ((values.len().saturating_sub(1)) as f64 * share).round() as usize;
    values.get(index).copied().unwrap_or(f64::NEG_INFINITY)
}

/// How strongly `levels` repeat on a beat: the normalized correlation of
/// the level with itself at the strongest peak between [`BEATS`] frames
/// later, counted only when the correlation fell at least [`BEAT_DROP`]
/// below it at a shorter lag first, so a slow swell or a single burst,
/// whose correlation only falls away, is not taken for a beat. 0 when too
/// short or flat.
fn beat(levels: &[f64]) -> f64 {
    #[allow(clippy::cast_precision_loss)]
    let mean = levels.iter().sum::<f64>() / levels.len().max(1) as f64;
    let centred: Vec<f64> = levels.iter().map(|level| level - mean).collect();
    let longest = (BEATS.1 + 1).min(centred.len() / 2);
    let correlation: Vec<f64> = (0..=longest)
        .map(|lag| {
            let (mut product, mut first, mut second) = (0.0, 0.0, 0.0);
            for (a, b) in centred.iter().zip(&centred[lag..]) {
                product += a * b;
                first += a * a;
                second += b * b;
            }
            let scale = (first * second).sqrt();
            if scale > 1e-9 { product / scale } else { 0.0 }
        })
        .collect();
    let mut trough = f64::INFINITY;
    let mut best: f64 = 0.0;
    for lag in 1..longest {
        let here = correlation[lag];
        trough = trough.min(here);
        let peak = here >= correlation[lag - 1] && here >= correlation[lag + 1];
        if lag >= BEATS.0 && peak && here - trough >= BEAT_DROP {
            best = best.max(here);
        }
    }
    best
}

/// A frame's level, and its pitch period when it repeats strongly.
fn measure(samples: &[f64]) -> Frame {
    #[allow(clippy::cast_precision_loss)]
    let length = samples.len() as f64;
    let mean = samples.iter().sum::<f64>() / length;
    let centred: Vec<f64> = samples.iter().map(|sample| sample - mean).collect();
    let energy = centred.iter().map(|sample| sample * sample).sum::<f64>();
    let level_db = 10.0 * (energy / length).max(1e-12).log10();
    Frame {
        level_db,
        period: if level_db > SILENCE_DB {
            period(&centred)
        } else {
            None
        },
    }
}

/// The pitch period of `samples` in (fractional) samples: the lag of the
/// strongest normalized autocorrelation in the pitch range, when it is at
/// least [`PITCHED`]. The shortest lag near the best is taken, so an octave
/// below is not mistaken for the pitch.
fn period(samples: &[f64]) -> Option<f64> {
    let longest = PERIODS.1.min(samples.len() / 2);
    let correlation = |lag: usize| {
        let (mut product, mut first, mut second) = (0.0, 0.0, 0.0);
        for (a, b) in samples.iter().zip(&samples[lag..]) {
            product += a * b;
            first += a * a;
            second += b * b;
        }
        let scale = (first * second).sqrt();
        if scale > 0.0 { product / scale } else { 0.0 }
    };
    let values: Vec<f64> = (PERIODS.0 - 1..=longest + 1).map(correlation).collect();
    let best = values.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    if best < PITCHED {
        return None;
    }
    // The first local peak within 10% of the best.
    let index = (1..values.len() - 1).find(|index| {
        let value = values[*index];
        value >= best * 0.9 && value >= values[index - 1] && value >= values[index + 1]
    })?;
    let (before, here, after) = (values[index - 1], values[index], values[index + 1]);
    let bend = before - 2.0 * here + after;
    let offset = if bend.abs() > 1e-12 {
        (0.5 * (before - after) / bend).clamp(-0.5, 0.5)
    } else {
        0.0
    };
    #[allow(clippy::cast_precision_loss)]
    let lag = (index + PERIODS.0 - 1) as f64 + offset;
    Some(lag)
}

#[cfg(test)]
#[path = "audio_kind_tests.rs"]
mod tests;
