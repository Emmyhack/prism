//! Calibrated scopes for a signal: what a frame's code values mean in
//! Rec.709 SDR, or in Rec.2100 HDR with the PQ or HLG transfer.
//!
//! [`measure`] reads 8-bit RGBA once and builds a waveform, an RGB parade, a
//! vectorscope and a luma histogram as density images, plus exposure
//! statistics. Luma and chroma use the signal's own coefficients: BT.709
//! for SDR and BT.2020 for HDR. Each pixel's display luminance in nits comes
//! from the signal's EOTF: BT.1886 at 100 nits for SDR, ST 2084 for PQ, and
//! the HLG reference display at 1000 nits. Every pixel is measured unless a
//! sample ceiling is given.

/// How a frame's code values are read.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum ScopeSignal {
    /// SDR Rec.709 (BT.1886 display, 100 nits peak).
    #[default]
    Rec709,
    /// HDR Rec.2100 with the SMPTE ST 2084 perceptual quantizer.
    Pq,
    /// HDR Rec.2100 with hybrid log-gamma, on a 1000-nit display.
    Hlg,
}

/// PQ constants from SMPTE ST 2084.
const PQ_M1: f32 = 0.159_301_76;
const PQ_M2: f32 = 78.843_75;
const PQ_C1: f32 = 0.835_937_5;
const PQ_C2: f32 = 18.851_563;
const PQ_C3: f32 = 18.6875;
/// HLG constants from ITU-R BT.2100.
const HLG_A: f32 = 0.178_832_77;
const HLG_B: f32 = 0.284_668_92;
const HLG_C: f32 = 0.559_910_7;
/// The HLG reference display's peak, and its system gamma there.
const HLG_PEAK_NITS: f32 = 1000.0;
const HLG_GAMMA: f32 = 1.2;
/// The SDR reference display's peak.
const SDR_PEAK_NITS: f32 = 100.0;

impl ScopeSignal {
    /// Luma weights for red, green and blue.
    #[must_use]
    pub const fn luma_weights(self) -> [f32; 3] {
        match self {
            Self::Rec709 => [0.2126, 0.7152, 0.0722],
            Self::Pq | Self::Hlg => [0.2627, 0.6780, 0.0593],
        }
    }

    /// Y′ of non-linear RGB.
    #[must_use]
    pub fn luma(self, rgb: [f32; 3]) -> f32 {
        let [kr, kg, kb] = self.luma_weights();
        kr * rgb[0] + kg * rgb[1] + kb * rgb[2]
    }

    /// Cb and Cr of non-linear RGB, each from -0.5 to 0.5.
    #[must_use]
    pub fn chroma(self, rgb: [f32; 3]) -> (f32, f32) {
        let [kr, _, kb] = self.luma_weights();
        let luma = self.luma(rgb);
        (
            (rgb[2] - luma) / (2.0 * (1.0 - kb)),
            (rgb[0] - luma) / (2.0 * (1.0 - kr)),
        )
    }

    /// Display light of one code value from 0 to 1, in nits, for an
    /// achromatic pixel.
    #[must_use]
    pub fn nits(self, code: f32) -> f32 {
        let code = code.clamp(0.0, 1.0);
        match self {
            Self::Rec709 => SDR_PEAK_NITS * code.powf(2.4),
            Self::Pq => pq_eotf(code),
            Self::Hlg => HLG_PEAK_NITS * hlg_scene(code).powf(HLG_GAMMA),
        }
    }

    /// The code value that gives `nits` for an achromatic pixel (the
    /// inverse of [`Self::nits`]), clamped to 0 to 1.
    #[must_use]
    pub fn code(self, nits: f32) -> f32 {
        let nits = nits.max(0.0);
        match self {
            Self::Rec709 => (nits / SDR_PEAK_NITS).min(1.0).powf(1.0 / 2.4),
            Self::Pq => {
                let y = (nits / 10_000.0).min(1.0).powf(PQ_M1);
                ((PQ_C1 + PQ_C2 * y) / (1.0 + PQ_C3 * y)).powf(PQ_M2)
            }
            Self::Hlg => hlg_oetf((nits / HLG_PEAK_NITS).min(1.0).powf(1.0 / HLG_GAMMA)),
        }
    }

    /// A pixel's display luminance in nits.
    #[must_use]
    pub fn pixel_nits(self, rgb: [f32; 3]) -> f32 {
        let [kr, kg, kb] = self.luma_weights();
        let [r, g, b] = rgb.map(|value| self.channel_light(value));
        self.light_nits(kr * r + kg * g + kb * b)
    }
}

impl ScopeSignal {
    /// One channel's light before the display's luminance step: linear
    /// light for SDR, nits for PQ, scene light for HLG.
    fn channel_light(self, code: f32) -> f32 {
        match self {
            Self::Rec709 => code.clamp(0.0, 1.0).powf(2.4),
            Self::Pq => pq_eotf(code),
            Self::Hlg => hlg_scene(code),
        }
    }

    /// Display nits of a pixel whose weighted channel light is `light`.
    fn light_nits(self, light: f32) -> f32 {
        match self {
            Self::Rec709 => SDR_PEAK_NITS * light,
            Self::Pq => light,
            Self::Hlg => HLG_PEAK_NITS * light.max(0.0).powf(HLG_GAMMA),
        }
    }

    /// The weighted channel light that shows as `nits` (the inverse of
    /// [`Self::light_nits`]).
    fn light_for_nits(self, nits: f32) -> f32 {
        let nits = nits.max(0.0);
        match self {
            Self::Rec709 => nits / SDR_PEAK_NITS,
            Self::Pq => nits,
            Self::Hlg => (nits / HLG_PEAK_NITS).powf(1.0 / HLG_GAMMA),
        }
    }
}

fn pq_eotf(code: f32) -> f32 {
    let power = code.clamp(0.0, 1.0).powf(1.0 / PQ_M2);
    let ratio = (power - PQ_C1).max(0.0) / (PQ_C2 - PQ_C3 * power);
    10_000.0 * ratio.powf(1.0 / PQ_M1)
}

/// HLG's inverse OETF: scene light from 0 to 1.
fn hlg_scene(code: f32) -> f32 {
    let code = code.clamp(0.0, 1.0);
    if code <= 0.5 {
        code * code / 3.0
    } else {
        (((code - HLG_C) / HLG_A).exp() + HLG_B) / 12.0
    }
}

fn hlg_oetf(scene: f32) -> f32 {
    if scene <= 1.0 / 12.0 {
        (3.0 * scene).sqrt()
    } else {
        HLG_A * (12.0 * scene - HLG_B).ln() + HLG_C
    }
}

/// How finely to measure.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ScopeSettings {
    /// Waveform and parade columns across the picture, at most its width.
    pub columns: usize,
    /// Levels from code value 0 to 1 in the waveform, parade and histogram.
    pub levels: usize,
    /// Vectorscope bins per axis.
    pub vector_bins: usize,
    /// At most this many pixels, evenly spread; None measures every one.
    pub sample_ceiling: Option<usize>,
    /// Pixels brighter than this many nits are counted as over the limit.
    pub nits_limit: f32,
}

impl Default for ScopeSettings {
    fn default() -> Self {
        Self {
            columns: 128,
            levels: 128,
            vector_bins: 64,
            sample_ceiling: None,
            nits_limit: 1000.0,
        }
    }
}

/// Exposure facts about the measured pixels.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ScopeStats {
    /// Pixels measured.
    pub samples: u64,
    /// Share of pixels with every channel at code 0.
    pub crushed: f32,
    /// Share of pixels with any channel at the top code.
    pub clipped: f32,
    /// The highest Y′, 0 to 1.
    pub peak_luma: f32,
    /// The brightest pixel's display luminance, in nits.
    pub peak_nits: f32,
    /// Share of pixels brighter than the settings' nits limit.
    pub over_limit: f32,
}

/// One frame's scopes. Density images are row-major with the top row
/// first, scaled by `ln(1 + count)` against the busiest cell so sparse
/// detail shows, and run from 0 to 1.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ScopeFrame {
    /// The signal the frame was read as.
    pub signal: ScopeSignal,
    /// Waveform and parade columns.
    pub columns: usize,
    /// Code-value levels, bottom (0) to top (1).
    pub levels: usize,
    /// Vectorscope bins per axis.
    pub vector_bins: usize,
    /// Y′ density, `levels` rows of `columns`.
    pub waveform: Vec<f32>,
    /// Red, green, then blue density, each `levels` rows of `columns`.
    pub parade: Vec<f32>,
    /// Cb (left to right) against Cr (bottom to top), `vector_bins` square.
    pub vectorscope: Vec<f32>,
    /// Y′ histogram over `levels` bins from 0 to 1, against its busiest bin.
    pub histogram: Vec<f32>,
    /// Exposure facts.
    pub stats: ScopeStats,
}

#[allow(
    clippy::cast_possible_truncation,
    clippy::cast_precision_loss,
    clippy::cast_sign_loss
)]
fn bin(value: f32, bins: usize) -> usize {
    ((value.clamp(0.0, 1.0) * bins as f32) as usize).min(bins.saturating_sub(1))
}

/// Normalises counts by `ln(1 + count)` against the busiest.
#[allow(clippy::cast_precision_loss)]
fn density(counts: &[u32]) -> Vec<f32> {
    let peak = counts.iter().copied().max().unwrap_or(0);
    if peak == 0 {
        return vec![0.0; counts.len()];
    }
    let scale = (peak as f32).ln_1p();
    counts
        .iter()
        .map(|count| (*count as f32).ln_1p() / scale)
        .collect()
}

/// Measures `rgba` (8-bit, `width` × `height`) read as `signal`.
/// Returns an empty frame for a zero-sized or short buffer.
#[must_use]
#[allow(clippy::cast_precision_loss)]
pub fn measure(
    rgba: &[u8],
    (width, height): (usize, usize),
    signal: ScopeSignal,
    settings: ScopeSettings,
) -> ScopeFrame {
    let ScopeSettings {
        levels,
        vector_bins,
        ..
    } = settings;
    // No more columns than the picture has, so none is left empty.
    let columns = settings.columns.min(width);
    let pixels = width.saturating_mul(height);
    if pixels == 0 || columns == 0 || levels == 0 || vector_bins == 0 || rgba.len() < pixels * 4 {
        return ScopeFrame {
            signal,
            ..ScopeFrame::default()
        };
    }
    let stride = settings
        .sample_ceiling
        .map_or(1, |ceiling| pixels.div_ceil(ceiling.max(1)).max(1));
    let plane = columns * levels;
    let mut waveform = vec![0_u32; plane];
    let mut parade = vec![0_u32; plane * 3];
    let mut vectors = vec![0_u32; vector_bins * vector_bins];
    let mut histogram = vec![0_u32; levels];
    let (mut samples, mut crushed, mut clipped, mut over) = (0_u64, 0_u64, 0_u64, 0_u64);
    // Linear light per code value, so the loop needs no powers.
    let light: Vec<f32> = (0..=255_u8)
        .map(|code| signal.channel_light(f32::from(code) / 255.0))
        .collect();
    let [kr, kg, kb] = signal.luma_weights();
    let limit = signal.light_for_nits(settings.nits_limit);
    let (mut peak_luma, mut peak_light) = (0.0_f32, 0.0_f32);
    for index in (0..pixels).step_by(stride) {
        let at = index * 4;
        let code = [rgba[at], rgba[at + 1], rgba[at + 2]];
        let rgb = code.map(|value| f32::from(value) / 255.0);
        let column = (index % width) * columns / width;
        let luma = signal.luma(rgb);
        let row = |value: f32| levels - 1 - bin(value, levels);
        waveform[row(luma) * columns + column] += 1;
        for (channel, value) in rgb.iter().enumerate() {
            parade[channel * plane + row(*value) * columns + column] += 1;
        }
        let (cb, cr) = signal.chroma(rgb);
        vectors[bin(0.5 - cr, vector_bins) * vector_bins + bin(cb + 0.5, vector_bins)] += 1;
        histogram[bin(luma, levels)] += 1;
        let [r, g, b] = code.map(|value| light[usize::from(value)]);
        let lit = kr * r + kg * g + kb * b;
        samples += 1;
        crushed += u64::from(code == [0, 0, 0]);
        clipped += u64::from(code.contains(&255));
        over += u64::from(lit > limit);
        peak_luma = peak_luma.max(luma);
        peak_light = peak_light.max(lit);
    }
    let peak_nits = signal.light_nits(peak_light);
    let share = |count: u64| count as f32 / samples.max(1) as f32;
    ScopeFrame {
        signal,
        columns,
        levels,
        vector_bins,
        waveform: density(&waveform),
        parade: density(&parade),
        vectorscope: density(&vectors),
        histogram: {
            let peak = histogram.iter().copied().max().unwrap_or(0).max(1) as f32;
            histogram.iter().map(|count| *count as f32 / peak).collect()
        },
        stats: ScopeStats {
            samples,
            crushed: share(crushed),
            clipped: share(clipped),
            peak_luma,
            peak_nits,
            over_limit: share(over),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::{ScopeSettings, ScopeSignal, measure};

    fn close(a: f32, b: f32, tolerance: f32) -> bool {
        (a - b).abs() <= tolerance
    }

    #[test]
    fn transfers_round_trip_and_hit_their_reference_points() {
        // PQ: 100 nits sits near code 0.508, 1000 near 0.752, 10 000 at 1.
        assert!(close(ScopeSignal::Pq.code(100.0), 0.508, 0.002));
        assert!(close(ScopeSignal::Pq.code(1000.0), 0.752, 0.002));
        assert!(close(ScopeSignal::Pq.nits(1.0), 10_000.0, 1.0));
        // HLG: reference white (203 nits) at 75% signal, peak 1000 at 100%.
        assert!(close(ScopeSignal::Hlg.code(203.0), 0.75, 0.01));
        assert!(close(ScopeSignal::Hlg.nits(1.0), 1000.0, 0.5));
        // SDR: 100 nits at full code.
        assert!(close(ScopeSignal::Rec709.nits(1.0), 100.0, 1e-3));
        for signal in [ScopeSignal::Rec709, ScopeSignal::Pq, ScopeSignal::Hlg] {
            for code in [0.1_f32, 0.3, 0.5, 0.7, 0.9] {
                let back = signal.code(signal.nits(code));
                assert!(close(back, code, 1e-3), "{signal:?} {code} -> {back}");
            }
        }
    }

    #[test]
    fn colour_bars_land_on_their_targets() {
        // 100% red in Rec.709: Cb -0.1146, Cr 0.5.
        let (cb, cr) = ScopeSignal::Rec709.chroma([1.0, 0.0, 0.0]);
        assert!(close(cb, -0.1146, 1e-3) && close(cr, 0.5, 1e-4));
        // Rec.2020 weights differ: 100% blue has Cb 0.5, Cr -0.0402.
        let (cb, cr) = ScopeSignal::Pq.chroma([0.0, 0.0, 1.0]);
        assert!(close(cb, 0.5, 1e-4) && close(cr, -0.0402, 1e-3));
        // Grey sits in the centre.
        let (cb, cr) = ScopeSignal::Hlg.chroma([0.4, 0.4, 0.4]);
        assert!(close(cb, 0.0, 1e-6) && close(cr, 0.0, 1e-6));
    }

    /// A 4 × 2 frame: black, white, mid grey and red on top; two PQ
    /// highlights below.
    fn frame() -> Vec<u8> {
        [
            [0, 0, 0],
            [255, 255, 255],
            [128, 128, 128],
            [255, 0, 0],
            [192, 192, 192],
            [192, 192, 192],
            [64, 64, 64],
            [64, 64, 64],
        ]
        .iter()
        .flat_map(|[r, g, b]| [*r, *g, *b, 255])
        .collect()
    }

    #[test]
    fn every_pixel_is_counted_where_it_belongs() {
        let settings = ScopeSettings {
            columns: 4,
            levels: 4,
            vector_bins: 8,
            sample_ceiling: None,
            nits_limit: 1000.0,
        };
        let scope = measure(&frame(), (4, 2), ScopeSignal::Rec709, settings);
        assert_eq!(scope.stats.samples, 8);
        assert!(close(scope.stats.crushed, 1.0 / 8.0, 1e-6));
        assert!(close(scope.stats.clipped, 2.0 / 8.0, 1e-6));
        assert!(close(scope.stats.peak_luma, 1.0, 1e-6));
        assert!(close(scope.stats.peak_nits, 100.0, 1e-3));
        // Column 1 holds white and 192 grey, both in the top quarter; 64 grey
        // (column 2) sits in the second quarter from the bottom.
        let cell = |row: usize, column: usize| scope.waveform[row * 4 + column];
        assert!(cell(0, 1) > 0.0 && cell(0, 1) <= 1.0);
        assert!(cell(2, 2) > 0.0 && cell(1, 2) > 0.0, "64 and 128 grey");
        // Column 0: black at the bottom, 192 grey at the top, nothing between.
        assert!(cell(3, 0) > 0.0 && cell(0, 0) > 0.0);
        assert!(cell(1, 0) + cell(2, 0) == 0.0, "nothing between");
        // The parade's red block has red at the top of column 3; green's
        // block does not.
        assert!(scope.parade[3] > 0.0);
        assert!(scope.parade[16 + 3].abs() < f32::EPSILON);
        // Six of eight pixels are grey: the centre bin is the busiest.
        let centre = 4 * 8 + 4;
        assert!(close(scope.vectorscope[centre], 1.0, 1e-6));
        assert!(close(
            scope.histogram.iter().copied().fold(0.0, f32::max),
            1.0,
            1e-6
        ));
    }

    #[test]
    fn pq_counts_highlights_over_the_limit_and_sampling_spreads_out() {
        let settings = ScopeSettings {
            columns: 4,
            levels: 4,
            vector_bins: 8,
            sample_ceiling: None,
            nits_limit: 1000.0,
        };
        let scope = measure(&frame(), (4, 2), ScopeSignal::Pq, settings);
        // Codes 192 (about 1000 nits+) and 255 (10 000) pass 1000 nits; the
        // red pixel is 26% of 10 000 nits too.
        let over = [255_u8, 192, 192]
            .iter()
            .filter(|code| ScopeSignal::Pq.nits(f32::from(**code) / 255.0) > 1000.0)
            .count();
        assert!(over >= 1);
        assert!(scope.stats.over_limit > 0.0);
        assert!(close(scope.stats.peak_nits, 10_000.0, 2.0));
        let sampled = measure(
            &frame(),
            (4, 2),
            ScopeSignal::Pq,
            ScopeSettings {
                sample_ceiling: Some(4),
                ..settings
            },
        );
        assert_eq!(sampled.stats.samples, 4);
        assert!(
            measure(&[], (0, 0), ScopeSignal::Pq, settings)
                .waveform
                .is_empty()
        );
    }
}
