//! Enhance Speech for audio clips (`docs/QUESTIONS.md`, "Enhance Speech"):
//! one Amount that makes a voice recorded in an ordinary room sound closer
//! and cleaner. It runs four steps in order, all of them set by the Amount:
//!
//! 1. A high-pass filter for rumble, from 20 Hz at 0 to 80 Hz at 100 %.
//! 2. Noise reduction ([`super::denoise`]): up to 24 dB less steady noise.
//! 3. Reverb reduction: in the noise reducer's seven bands, the room's tail
//!    is estimated as the band's power 50 ms earlier, less the 3 dB a room
//!    with a one-second reverb loses in 50 ms (the late-reverberation model
//!    of Lebart and others). What the band holds beyond that is new sound:
//!    the band is turned down by how much of it is tail, up to 15 dB, through
//!    bells wide enough that the tail cannot pass between them. A
//!    voice's onsets stand far above the tail and pass; the ring after each
//!    word is mostly tail and is turned down.
//! 4. Speech tone: up to 3 dB less mud at 250 Hz, 4 dB more presence at
//!    3 kHz and 2 dB more air above 9 kHz, then up to 3 dB of gain for the
//!    level the reverb reducer takes from held sounds.
//!
//! It does not level the voice: a compressor would lift the noise and the
//! tail the other steps lowered. Even Out Levels, after it in the stack,
//! does that.
//!
//! At 0 every step is flat (the high-pass at 20 Hz is below speech), so the
//! sound passes through. All state comes from the samples heard within the
//! last 1.5 s, so the effect restarts with the rest of a clip's chain and
//! stays pure. No model is involved: it cannot rebuild speech that the noise
//! or room has buried.

use super::clip_effects::{Biquad, Coefficients, RATE};
use super::denoise::{CENTRES, Denoiser, TICK, detector};

/// Most noise reduction, in dB, at 100 %.
const NOISE_DB: f32 = 24.0;
/// How far above its floor a band is still taken for noise.
const NOISE_SENSITIVITY_DB: f32 = 6.0;
/// Most a band is turned down for being reverb, in dB, at 100 %.
const REVERB_DB: f32 = 15.0;
/// Ticks (ms) between a sound and the tail it leaves.
const DELAY: usize = 50;
/// What the tail keeps of the sound's power after [`DELAY`]: a room with a
/// one-second reverb time loses 60 dB a second, so 3 dB in 50 ms.
const TAIL: f32 = 0.501;
/// Band power smoothing, about 5 ms.
const POWER_SECONDS: f32 = 0.005;
/// Gain smoothing per tick: opening in about 5 ms, closing in about 20 ms.
const OPEN: f32 = 0.18;
const CLOSE: f32 = 0.05;

/// Gain added at the end, in dB at 100 %: what the reverb reducer takes
/// from a held vowel, whose tail estimate is half its power, so the voice
/// keeps its level.
const MAKEUP_DB: f32 = 3.0;

/// Width of the reverb reducer's bells: wider than the noise reducer's, so
/// neighbouring cuts meet and a tail cannot pass between them.
const REVERB_Q: f32 = 1.0;

/// Band `index`'s reverb cut at `gain_db`: shelves at the ends, bells
/// between.
fn cut(index: usize, gain_db: f32) -> Coefficients {
    match index {
        0 => Coefficients::shelf(CENTRES[0], gain_db, false),
        6 => Coefficients::shelf(CENTRES[6], gain_db, true),
        _ => Coefficients::bell(CENTRES[index], gain_db, REVERB_Q),
    }
}

/// The reverb reducer: band detectors, a short history of their power and a
/// cut filter per band.
#[derive(Clone, Debug, PartialEq)]
struct Dereverb {
    most_db: f32,
    detectors: Vec<Biquad>,
    power: [f32; CENTRES.len()],
    /// Band powers at each of the last [`DELAY`] ticks; `at` is the oldest.
    history: Vec<[f32; CENTRES.len()]>,
    at: usize,
    /// Ticks heard, up to [`DELAY`]; until then there is no tail to compare.
    heard: usize,
    gains_db: [f32; CENTRES.len()],
    filters: Vec<Biquad>,
    count: u32,
    smoothing: f32,
}

impl Dereverb {
    fn new(most_db: f32) -> Self {
        Self {
            most_db,
            detectors: (0..CENTRES.len())
                .map(|index| Biquad::new(detector(index)))
                .collect(),
            power: [0.0; CENTRES.len()],
            history: vec![[0.0; CENTRES.len()]; DELAY],
            at: 0,
            heard: 0,
            gains_db: [0.0; CENTRES.len()],
            filters: (0..CENTRES.len())
                .map(|index| Biquad::new(cut(index, 0.0)))
                .collect(),
            count: 0,
            smoothing: 1.0 - (-1.0 / (POWER_SECONDS * RATE)).exp(),
        }
    }

    fn process(&mut self, frame: &mut [f32]) {
        #[allow(clippy::cast_precision_loss)]
        let mid = frame.iter().sum::<f32>() / frame.len().max(1) as f32;
        for (detector, power) in self.detectors.iter_mut().zip(&mut self.power) {
            let mut heard = [mid];
            detector.process(&mut heard);
            *power += self.smoothing * (heard[0] * heard[0] - *power);
        }
        if self.count == 0 {
            self.update();
        }
        self.count = (self.count + 1) % TICK;
        for band in &mut self.filters {
            band.process(frame);
        }
    }

    /// Compares each band with its tail and moves its cut toward the share
    /// of tail.
    fn update(&mut self) {
        let earlier = self.history[self.at];
        self.history[self.at] = self.power;
        self.at = (self.at + 1) % DELAY;
        let ready = self.heard >= DELAY;
        self.heard = (self.heard + 1).min(DELAY);
        for (index, gain_db) in self.gains_db.iter_mut().enumerate() {
            let target = if ready && self.power[index] > 1e-12 {
                // The share of the band's power that is new sound.
                let direct = 1.0 - TAIL * earlier[index] / self.power[index];
                (10.0 * direct.max(1e-6).log10()).max(-self.most_db)
            } else {
                0.0
            };
            let rate = if target > *gain_db { OPEN } else { CLOSE };
            let gain = *gain_db + rate * (target - *gain_db);
            if (gain - *gain_db).abs() > 1e-4 || (target == 0.0 && *gain_db != 0.0) {
                *gain_db = if target == 0.0 && gain.abs() < 1e-3 {
                    0.0
                } else {
                    gain
                };
                self.filters[index].c = cut(index, *gain_db);
            }
        }
    }
}

/// A clip's Enhance Speech: settings and running state.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Enhancer {
    rumble: Biquad,
    denoiser: Denoiser,
    dereverb: Dereverb,
    tone: [Biquad; 3],
    makeup: f32,
}

/// The makeup gain at `amount` (0 to 1): [`MAKEUP_DB`] at the most.
fn makeup(amount: f32) -> f32 {
    10.0_f32.powf(MAKEUP_DB * amount / 20.0)
}

/// The high-pass cutoff at `amount` (0 to 1).
fn rumble(amount: f32) -> Coefficients {
    Coefficients::high_pass(20.0 + 60.0 * amount)
}

/// The speech tone filters at `amount` (0 to 1).
fn tone(amount: f32) -> [Coefficients; 3] {
    [
        Coefficients::bell(250.0, -3.0 * amount, 1.0),
        Coefficients::bell(3000.0, 4.0 * amount, 0.8),
        Coefficients::shelf(9000.0, 2.0 * amount, true),
    ]
}

impl Enhancer {
    /// Enhance Speech at `amount`, 0 to 100 %.
    pub(super) fn new(amount: f32) -> Self {
        let share = (amount / 100.0).clamp(0.0, 1.0);
        let [mud, presence, air] = tone(share);
        Self {
            rumble: Biquad::new(rumble(share)),
            denoiser: Denoiser::new(NOISE_DB * share, NOISE_SENSITIVITY_DB),
            dereverb: Dereverb::new(REVERB_DB * share),
            tone: [Biquad::new(mud), Biquad::new(presence), Biquad::new(air)],
            makeup: makeup(share),
        }
    }

    /// A new Amount, as automation sets it.
    pub(super) fn set(&mut self, amount: f32) {
        let share = (amount / 100.0).clamp(0.0, 1.0);
        self.rumble.c = rumble(share);
        self.denoiser.set(NOISE_DB * share, NOISE_SENSITIVITY_DB);
        self.dereverb.most_db = REVERB_DB * share;
        for (biquad, c) in self.tone.iter_mut().zip(tone(share)) {
            biquad.c = c;
        }
        self.makeup = makeup(share);
    }

    /// One stereo (or mono) frame, in place.
    pub(super) fn process(&mut self, frame: &mut [f32]) {
        self.rumble.process(frame);
        self.denoiser.process(frame);
        self.dereverb.process(frame);
        for biquad in &mut self.tone {
            biquad.process(frame);
        }
        for sample in frame.iter_mut() {
            *sample *= self.makeup;
        }
    }
}
