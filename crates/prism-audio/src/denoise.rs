//! Noise reduction for audio clips (`docs/QUESTIONS.md`, "Noise
//! reduction"): an adaptive downward expander in seven bands. Each band
//! follows its own level and the noise floor under it: the lowest level it
//! has had over the last 1.5 s, as in the gaps between words (minimum
//! statistics). Where a band is no more
//! than `sensitivity` above its floor it is taken for noise and turned down
//! by `reduction`, through a shelf or bell filter on that band. Speech and
//! music stand above the floor and pass unchanged, so with no noise to find,
//! or with no reduction, the sound is untouched.
//!
//! It needs no noise profile, and its state comes only from the samples it
//! has heard, so it restarts with the rest of a clip's chain and stays pure.

use super::clip_effects::{Biquad, Coefficients, RATE};
use std::f32::consts::PI;

/// Frames between gain updates (1 ms); the chain restarts on multiples.
pub(super) const TICK: u32 = 48;

/// The bands: a low shelf, five bells an octave apart, and a high shelf.
pub(super) const CENTRES: [f32; 7] = [150.0, 300.0, 600.0, 1200.0, 2400.0, 4800.0, 9600.0];

/// Bell width, about two thirds of an octave, so a band's cut reaches
/// little into its neighbours.
const Q: f32 = 2.0;

/// The floor is the lowest level over this many spans of [`SPAN`] ticks
/// (1.5 s in all).
const SPANS: usize = 6;
const SPAN: u32 = 250;

/// Ticks before levels count toward the floor, while the follower settles.
const SETTLE: u32 = 10;

/// A band this many dB over `floor + sensitivity` is wholly open.
const KNEE_DB: f32 = 6.0;

/// Gain smoothing per tick: opening in about 5 ms, closing in about 60 ms.
const OPEN: f32 = 0.18;
const CLOSE: f32 = 0.0165;

/// How open a band is held by an open neighbour.
const SPREAD: f32 = 0.7;

/// One band's detector, follower and filter.
#[derive(Clone, Debug, PartialEq)]
struct Band {
    detector: Biquad,
    /// Mean square of the detector's output.
    power: f32,
    /// The lowest level, in dB, in each of the last spans; infinite for a
    /// span not yet heard.
    minima: [f32; SPANS],
    /// The lowest level so far in the current span.
    current: f32,
    /// Applied gain in dB, at most 0.
    gain_db: f32,
    filter: Biquad,
}

/// Band `index`'s filter at `gain_db`.
pub(super) fn filter(index: usize, gain_db: f32) -> Coefficients {
    match index {
        0 => Coefficients::shelf(CENTRES[0], gain_db, false),
        6 => Coefficients::shelf(CENTRES[6], gain_db, true),
        _ => Coefficients::bell(CENTRES[index], gain_db, Q),
    }
}

/// What band `index` listens to: below, around or above its centre.
pub(super) fn detector(index: usize) -> Coefficients {
    let w = 2.0 * PI * CENTRES[index] / RATE;
    let (sin, cos) = w.sin_cos();
    match index {
        0 | 6 => {
            let alpha = sin / (2.0 * std::f32::consts::FRAC_1_SQRT_2);
            if index == 0 {
                let half = (1.0 - cos) / 2.0;
                Coefficients::normalised(
                    [half, 1.0 - cos, half],
                    [1.0 + alpha, -2.0 * cos, 1.0 - alpha],
                )
            } else {
                Coefficients::high_pass(CENTRES[6])
            }
        }
        _ => {
            // Constant 0 dB peak band-pass.
            let alpha = sin / (2.0 * Q);
            Coefficients::normalised([alpha, 0.0, -alpha], [1.0 + alpha, -2.0 * cos, 1.0 - alpha])
        }
    }
}

/// A clip's noise reduction: settings and running state.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Denoiser {
    reduction_db: f32,
    sensitivity_db: f32,
    bands: Vec<Band>,
    /// Frames since the last gain update.
    count: u32,
    /// Gain updates so far.
    ticks: u32,
    /// Smoothing of the band power (about 10 ms).
    smoothing: f32,
}

impl Denoiser {
    pub(super) fn new(reduction_db: f32, sensitivity_db: f32) -> Self {
        Self {
            reduction_db,
            sensitivity_db,
            bands: (0..CENTRES.len())
                .map(|index| Band {
                    detector: Biquad::new(detector(index)),
                    power: 0.0,
                    minima: [f32::INFINITY; SPANS],
                    current: f32::INFINITY,
                    gain_db: 0.0,
                    filter: Biquad::new(filter(index, 0.0)),
                })
                .collect(),
            count: 0,
            ticks: 0,
            smoothing: 1.0 - (-1.0 / (0.010 * RATE)).exp(),
        }
    }

    /// New settings, as automation sets them.
    pub(super) const fn set(&mut self, reduction_db: f32, sensitivity_db: f32) {
        self.reduction_db = reduction_db;
        self.sensitivity_db = sensitivity_db;
    }

    /// One stereo (or mono) frame, in place.
    pub(super) fn process(&mut self, frame: &mut [f32]) {
        #[allow(clippy::cast_precision_loss)]
        let mid = frame.iter().sum::<f32>() / frame.len().max(1) as f32;
        for band in &mut self.bands {
            let mut heard = [mid];
            band.detector.process(&mut heard);
            band.power += self.smoothing * (heard[0] * heard[0] - band.power);
        }
        if self.count == 0 {
            self.update();
        }
        self.count = (self.count + 1) % TICK;
        for band in &mut self.bands {
            band.filter.process(frame);
        }
    }

    /// Follows each band's floor and moves its gain toward its target.
    fn update(&mut self) {
        let span = (self.ticks / SPAN) as usize % SPANS;
        let span_ends = self.ticks % SPAN == SPAN - 1;
        let counts = self.ticks >= SETTLE;
        self.ticks = self.ticks.saturating_add(1);
        let mut open = [1.0_f32; CENTRES.len()];
        for (band, open) in self.bands.iter_mut().zip(&mut open) {
            let level = 10.0 * (band.power + 1e-12).log10();
            if counts {
                band.current = band.current.min(level);
            }
            let floor = band
                .minima
                .iter()
                .fold(band.current, |low, span| low.min(*span));
            if span_ends {
                band.minima[span] = band.current;
                band.current = f32::INFINITY;
            }
            // Until a level has been heard, nothing is taken for noise.
            if floor.is_finite() {
                *open = ((level - floor - self.sensitivity_db) / KNEE_DB).clamp(0.0, 1.0);
            }
        }
        for (index, band) in self.bands.iter_mut().enumerate() {
            // A sound masks noise in the bands beside it, so they are
            // turned down less, and do not dull the sound with their skirts.
            let beside = [index.wrapping_sub(1), index + 1]
                .iter()
                .filter_map(|other| open.get(*other))
                .fold(0.0_f32, |most, other| most.max(*other));
            let open = open[index].max(SPREAD * beside);
            let target = -self.reduction_db * (1.0 - open);
            let rate = if target > band.gain_db { OPEN } else { CLOSE };
            let gain = band.gain_db + rate * (target - band.gain_db);
            if (gain - band.gain_db).abs() > 1e-4 {
                band.gain_db = gain;
                band.filter.c = filter(index, gain);
            }
        }
    }
}
