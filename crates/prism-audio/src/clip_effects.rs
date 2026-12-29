//! Audio clip effects in the mix (`docs/QUESTIONS.md`, "Audio clip
//! effects"): a high-pass filter and a three-band equalizer (RBJ biquads) and
//! a stereo-linked compressor, noise reduction ([`super::denoise`]),
//! hum removal (notches at mains frequency and its harmonics) and a
//! de-esser (a high shelf that turns down while the high band is loud) and
//! a room reverb ([`super::reverb`]) and Enhance Speech
//! ([`super::enhance`]), applied to a clip's source samples before its
//! gain and fades.
//!
//! The mix must stay pure: a sample depends only on its timeline position,
//! not on how a range is split into blocks. Effects carry state, so each
//! chain restarts from silence at fixed points every [`SEGMENT_FRAMES`] of
//! clip time, after [`PREROLL_FRAMES`] of pre-roll read from the source. A
//! cache continues a chain between back-to-back blocks, which produces the
//! same samples as starting again, so steady playback and export pay the
//! pre-roll only once per segment.

use super::denoise::Denoiser;
use super::enhance::Enhancer;
use super::mix::{GainPoint, MIX_SAMPLE_RATE, MixClip, MixSource, gain_at};
use super::plugin_stage::{PluginEffect, PluginStage};
use super::reverb::Reverb;
use std::collections::HashMap;
use std::f32::consts::PI;

/// Clip-local frames between chain restarts (2 s).
pub const SEGMENT_FRAMES: i64 = 2 * MIX_SAMPLE_RATE as i64;
/// Source frames run through a restarted chain before its output is used (1 s).
pub const PREROLL_FRAMES: i64 = MIX_SAMPLE_RATE as i64;

/// Recalculate automated coefficients on a fixed clip-local 1 ms grid.
const CONTROL_FRAMES: i64 = 48;

/// Automation for one setting of an enabled effect stage.
#[derive(Clone, Debug, PartialEq)]
pub struct EffectAutomation {
    /// Index into the clip's enabled effect stack.
    pub stage: usize,
    /// Parameter index in the effect's stored order.
    pub setting: usize,
    /// Clip-local automation points in frame order.
    pub points: Vec<GainPoint>,
}

/// One clip effect, with the parameters `prism_project::AudioEffectKind` has.
#[derive(Clone, Debug, PartialEq)]
pub enum ClipEffect {
    /// 12 dB per octave high-pass at `cutoff_hz`.
    HighPass {
        /// Cutoff in hertz.
        cutoff_hz: f32,
    },
    /// Low shelf at 120 Hz, bell at 1 kHz (Q 1), high shelf at 8 kHz.
    Equalizer {
        /// Low shelf gain in dB.
        low_db: f32,
        /// Mid bell gain in dB.
        mid_db: f32,
        /// High shelf gain in dB.
        high_db: f32,
    },
    /// Stereo-linked peak compressor with a 10 ms attack and 120 ms release.
    Compressor {
        /// Threshold in dBFS.
        threshold_db: f32,
        /// Ratio, 1 or more.
        ratio: f32,
        /// Makeup gain in dB.
        makeup_db: f32,
    },
    /// Turns down bands that sit near their noise floor.
    NoiseReduction {
        /// Most a band is turned down, in dB.
        reduction_db: f32,
        /// How far above its floor a band is still taken for noise, in dB.
        sensitivity_db: f32,
    },
    /// Narrow cuts at a mains frequency and its harmonics.
    HumRemoval {
        /// Mains frequency in hertz.
        frequency_hz: f32,
        /// Notches at the frequency and its multiples (rounded, 1 to 8).
        harmonics: f32,
        /// Cut at the centre of each notch, in dB.
        reduction_db: f32,
    },
    /// Turns down the band above a frequency while it is loud: sibilance.
    DeEsser {
        /// Where the sibilant band starts, in hertz.
        frequency_hz: f32,
        /// Band level above which it is turned down, in dBFS.
        threshold_db: f32,
        /// Most the band is turned down, in dB.
        reduction_db: f32,
    },
    /// A small to medium room under the dry sound.
    Reverb {
        /// Room size, 0 to 1.
        size: f32,
        /// High-frequency loss in the tail, 0 to 1.
        damping: f32,
        /// How much of the room is heard, 0 to 100 %.
        mix: f32,
    },
    /// Less noise, room and rumble, and speech tone and levelling, all set
    /// by one amount.
    EnhanceSpeech {
        /// How much is done, 0 to 100 %.
        amount: f32,
    },
    /// Which channel plays where (`docs/QUESTIONS.md`, "Channel effects
    /// (#706)").
    Channels(ChannelMap),
    /// A CLAP plugin, run in its own process (see [`super::plugin_stage`]).
    Plugin(PluginEffect),
}

/// A remapping of a stereo frame's two channels.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChannelMap {
    /// The right channel on both sides.
    FillLeft,
    /// The left channel on both sides.
    FillRight,
    /// Left and right trade places.
    Swap,
}

impl ChannelMap {
    /// Remaps one interleaved stereo `frame` in place.
    pub fn apply(self, frame: &mut [f32]) {
        let [left, right] = frame else {
            return;
        };
        match self {
            Self::FillLeft => *left = *right,
            Self::FillRight => *right = *left,
            Self::Swap => std::mem::swap(left, right),
        }
    }
}

/// Most hum notches; `ranges` in the project caps Harmonics at the same.
const HUM_NOTCHES: usize = 8;
/// Width of each hum notch in hertz, 3 dB down. Constant, since every
/// harmonic of mains hum is as steady as the fundamental.
const HUM_WIDTH_HZ: f32 = 4.0;

/// The notch for harmonic `index` (0 for the fundamental); flat past the
/// harmonics asked for.
#[allow(clippy::cast_precision_loss)]
fn hum_notch(index: usize, [frequency, harmonics, reduction]: [f32; 3]) -> Coefficients {
    let centre = frequency * (index + 1) as f32;
    let cut = if (index as f32) < harmonics.round() {
        -reduction
    } else {
        0.0
    };
    // A cut bell's poles are wider than its Q by 1 / A, so its skirts would
    // reach far past the notch. Narrowing Q by A puts the poles, and so the
    // -3 dB width, at HUM_WIDTH_HZ at any depth.
    let a = 10.0_f32.powf(cut / 40.0);
    Coefficients::bell(centre, cut, centre / HUM_WIDTH_HZ / a)
}

impl ClipEffect {
    fn values(&self) -> [f32; 3] {
        match *self {
            Self::HighPass { cutoff_hz } => [cutoff_hz, 0.0, 0.0],
            Self::Equalizer {
                low_db,
                mid_db,
                high_db,
            } => [low_db, mid_db, high_db],
            Self::Compressor {
                threshold_db,
                ratio,
                makeup_db,
            } => [threshold_db, ratio, makeup_db],
            Self::NoiseReduction {
                reduction_db,
                sensitivity_db,
            } => [reduction_db, sensitivity_db, 0.0],
            Self::HumRemoval {
                frequency_hz,
                harmonics,
                reduction_db,
            } => [frequency_hz, harmonics, reduction_db],
            Self::DeEsser {
                frequency_hz,
                threshold_db,
                reduction_db,
            } => [frequency_hz, threshold_db, reduction_db],
            Self::Reverb { size, damping, mix } => [size, damping, mix],
            Self::EnhanceSpeech { amount } => [amount, 0.0, 0.0],
            Self::Channels(_) | Self::Plugin(_) => [0.0; 3],
        }
    }
}

/// A biquad's coefficients, normalised so a0 = 1.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Coefficients {
    b0: f32,
    b1: f32,
    b2: f32,
    a1: f32,
    a2: f32,
}

#[allow(clippy::cast_precision_loss)]
pub(super) const RATE: f32 = MIX_SAMPLE_RATE as f32;

impl Coefficients {
    pub(super) fn normalised(b: [f32; 3], a: [f32; 3]) -> Self {
        Self {
            b0: b[0] / a[0],
            b1: b[1] / a[0],
            b2: b[2] / a[0],
            a1: a[1] / a[0],
            a2: a[2] / a[0],
        }
    }

    pub(super) fn high_pass(frequency: f32) -> Self {
        let w = 2.0 * PI * frequency / RATE;
        let alpha = w.sin() / (2.0 * std::f32::consts::FRAC_1_SQRT_2);
        let cos = w.cos();
        let half = f32::midpoint(1.0, cos);
        Self::normalised(
            [half, -(1.0 + cos), half],
            [1.0 + alpha, -2.0 * cos, 1.0 - alpha],
        )
    }

    pub(super) fn shelf(frequency: f32, gain_db: f32, high: bool) -> Self {
        let a = 10.0_f32.powf(gain_db / 40.0);
        let w = 2.0 * PI * frequency / RATE;
        let (sin, cos) = w.sin_cos();
        // Shelf slope 1.
        let alpha = sin / 2.0 * 2.0_f32.sqrt();
        let root = 2.0 * a.sqrt() * alpha;
        if high {
            Self::normalised(
                [
                    a * ((a + 1.0) + (a - 1.0) * cos + root),
                    -2.0 * a * ((a - 1.0) + (a + 1.0) * cos),
                    a * ((a + 1.0) + (a - 1.0) * cos - root),
                ],
                [
                    (a + 1.0) - (a - 1.0) * cos + root,
                    2.0 * ((a - 1.0) - (a + 1.0) * cos),
                    (a + 1.0) - (a - 1.0) * cos - root,
                ],
            )
        } else {
            Self::normalised(
                [
                    a * ((a + 1.0) - (a - 1.0) * cos + root),
                    2.0 * a * ((a - 1.0) - (a + 1.0) * cos),
                    a * ((a + 1.0) - (a - 1.0) * cos - root),
                ],
                [
                    (a + 1.0) + (a - 1.0) * cos + root,
                    -2.0 * ((a - 1.0) + (a + 1.0) * cos),
                    (a + 1.0) + (a - 1.0) * cos - root,
                ],
            )
        }
    }

    pub(super) fn bell(frequency: f32, gain_db: f32, q: f32) -> Self {
        let a = 10.0_f32.powf(gain_db / 40.0);
        let w = 2.0 * PI * frequency / RATE;
        let alpha = w.sin() / (2.0 * q);
        let cos = w.cos();
        Self::normalised(
            [1.0 + alpha * a, -2.0 * cos, 1.0 - alpha * a],
            [1.0 + alpha / a, -2.0 * cos, 1.0 - alpha / a],
        )
    }
}

/// A stereo biquad: coefficients and per-channel state (direct form II
/// transposed).
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Biquad {
    pub(super) c: Coefficients,
    state: [[f32; 2]; 2],
}

impl Biquad {
    pub(super) const fn new(c: Coefficients) -> Self {
        Self {
            c,
            state: [[0.0; 2]; 2],
        }
    }

    pub(super) fn process(&mut self, frame: &mut [f32]) {
        for (sample, state) in frame.iter_mut().zip(self.state.iter_mut()) {
            let input = *sample;
            let output = self.c.b0 * input + state[0];
            state[0] = self.c.b1 * input - self.c.a1 * output + state[1];
            state[1] = self.c.b2 * input - self.c.a2 * output;
            *sample = output;
        }
    }
}

/// One effect's running state.
#[derive(Debug)]
enum Stage {
    Filters(Vec<Biquad>),
    Compressor {
        threshold_db: f32,
        slope: f32,
        makeup: f32,
        envelope: f32,
    },
    Denoise(Denoiser),
    DeEsser(DeEsser),
    Reverb(Box<Reverb>),
    Enhance(Box<Enhancer>),
    Channels(ChannelMap),
    Plugin(Box<PluginStage>),
}

const ATTACK: f32 = 0.010;
const RELEASE: f32 = 0.120;
/// De-esser timing: sibilants are short, so it acts and lets go quickly.
const DE_ESS_ATTACK: f32 = 0.001;
const DE_ESS_RELEASE: f32 = 0.060;
/// Above the threshold the band rises 1 dB for every 4 dB of input.
const DE_ESS_SLOPE: f32 = 0.75;

/// A de-esser: a high-pass filter feeds the detector, and a high shelf at
/// the same frequency turns down by the cut it computes. At no cut the
/// shelf passes the input through unchanged.
#[derive(Clone, Debug, PartialEq)]
struct DeEsser {
    detector: Biquad,
    shelf: Biquad,
    frequency: f32,
    threshold_db: f32,
    reduction_db: f32,
    envelope: f32,
    /// The cut the shelf's coefficients were made for, in dB.
    cut_db: f32,
}

impl DeEsser {
    fn new([frequency, threshold_db, reduction_db]: [f32; 3]) -> Self {
        Self {
            detector: Biquad::new(Coefficients::high_pass(frequency)),
            shelf: Biquad::new(Coefficients::shelf(frequency, 0.0, true)),
            frequency,
            threshold_db,
            reduction_db,
            envelope: 0.0,
            cut_db: 0.0,
        }
    }

    fn set(&mut self, [frequency, threshold_db, reduction_db]: [f32; 3]) {
        self.detector.c = Coefficients::high_pass(frequency);
        self.shelf.c = Coefficients::shelf(frequency, -self.cut_db, true);
        self.frequency = frequency;
        self.threshold_db = threshold_db;
        self.reduction_db = reduction_db;
    }

    fn process(&mut self, frame: &mut [f32]) {
        let mut band = [0.0_f32; 2];
        for (band, sample) in band.iter_mut().zip(frame.iter()) {
            *band = *sample;
        }
        self.detector.process(&mut band);
        let level = band
            .iter()
            .fold(0.0_f32, |peak, sample| peak.max(sample.abs()));
        let time = if level > self.envelope {
            DE_ESS_ATTACK
        } else {
            DE_ESS_RELEASE
        };
        let coefficient = (-1.0 / (time * RATE)).exp();
        self.envelope = coefficient * self.envelope + (1.0 - coefficient) * level;
        let over = 20.0 * self.envelope.max(1e-9).log10() - self.threshold_db;
        let cut = (over * DE_ESS_SLOPE).clamp(0.0, self.reduction_db);
        // New coefficients only when the cut moves audibly, or reaches 0.
        if (cut - self.cut_db).abs() > 0.01 || (cut == 0.0 && self.cut_db != 0.0) {
            self.cut_db = cut;
            self.shelf.c = Coefficients::shelf(self.frequency, -cut, true);
        }
        self.shelf.process(frame);
    }
}

impl Stage {
    fn new(effect: &ClipEffect, animated: bool) -> Self {
        match effect.clone() {
            ClipEffect::HighPass { cutoff_hz } => {
                Self::Filters(vec![Biquad::new(Coefficients::high_pass(cutoff_hz))])
            }
            ClipEffect::Equalizer {
                low_db,
                mid_db,
                high_db,
            } => Self::Filters(
                [
                    (low_db, Coefficients::shelf(120.0, low_db, false)),
                    (mid_db, Coefficients::bell(1000.0, mid_db, 1.0)),
                    (high_db, Coefficients::shelf(8000.0, high_db, true)),
                ]
                .into_iter()
                .filter(|(gain, _)| animated || *gain != 0.0)
                .map(|(_, c)| Biquad::new(c))
                .collect(),
            ),
            ClipEffect::Compressor {
                threshold_db,
                ratio,
                makeup_db,
            } => Self::Compressor {
                threshold_db,
                slope: 1.0 - 1.0 / ratio.max(1.0),
                makeup: 10.0_f32.powf(makeup_db / 20.0),
                envelope: 0.0,
            },
            ClipEffect::NoiseReduction {
                reduction_db,
                sensitivity_db,
            } => Self::Denoise(Denoiser::new(reduction_db, sensitivity_db)),
            ClipEffect::HumRemoval { harmonics, .. } => {
                // A fixed stack needs only the notches in use; an automated
                // one keeps all, since the count may change.
                let count = if animated {
                    HUM_NOTCHES
                } else {
                    (0_u8..8)
                        .take_while(|&index| f32::from(index) < harmonics.round())
                        .count()
                };
                Self::Filters(
                    (0..count)
                        .map(|index| Biquad::new(hum_notch(index, effect.values())))
                        .collect(),
                )
            }
            ClipEffect::DeEsser { .. } => Self::DeEsser(DeEsser::new(effect.values())),
            ClipEffect::Reverb { .. } => Self::Reverb(Box::new(Reverb::new(effect.values()))),
            ClipEffect::EnhanceSpeech { amount } => Self::Enhance(Box::new(Enhancer::new(amount))),
            ClipEffect::Channels(map) => Self::Channels(map),
            ClipEffect::Plugin(plugin) => Self::Plugin(Box::new(PluginStage::new(&plugin))),
        }
    }

    fn update(&mut self, effect: &ClipEffect, values: [f32; 3]) {
        match (self, effect, values) {
            (Self::Filters(filters), ClipEffect::HighPass { .. }, [cutoff, _, _]) => {
                filters[0].c = Coefficients::high_pass(cutoff);
            }
            (Self::Filters(filters), ClipEffect::Equalizer { .. }, [low, mid, high]) => {
                filters[0].c = Coefficients::shelf(120.0, low, false);
                filters[1].c = Coefficients::bell(1000.0, mid, 1.0);
                filters[2].c = Coefficients::shelf(8000.0, high, true);
            }
            (
                Self::Compressor {
                    threshold_db,
                    slope,
                    makeup,
                    ..
                },
                ClipEffect::Compressor { .. },
                [threshold, ratio, makeup_db],
            ) => {
                *threshold_db = threshold;
                *slope = 1.0 - 1.0 / ratio.max(1.0);
                *makeup = 10.0_f32.powf(makeup_db / 20.0);
            }
            (
                Self::Denoise(denoiser),
                ClipEffect::NoiseReduction { .. },
                [reduction, sensitivity, _],
            ) => denoiser.set(reduction, sensitivity),
            (Self::Filters(filters), ClipEffect::HumRemoval { .. }, values) => {
                for (index, filter) in filters.iter_mut().enumerate() {
                    filter.c = hum_notch(index, values);
                }
            }
            (Self::DeEsser(de_esser), ClipEffect::DeEsser { .. }, values) => de_esser.set(values),
            (Self::Reverb(reverb), ClipEffect::Reverb { .. }, values) => reverb.set(values),
            (Self::Enhance(enhancer), ClipEffect::EnhanceSpeech { .. }, [amount, _, _]) => {
                enhancer.set(amount);
            }
            _ => {}
        }
    }

    fn process(&mut self, frame: &mut [f32]) {
        match self {
            Self::Filters(filters) => {
                for filter in filters {
                    filter.process(frame);
                }
            }
            Self::Compressor {
                threshold_db,
                slope,
                makeup,
                envelope,
            } => {
                let level = frame
                    .iter()
                    .fold(0.0_f32, |peak, sample| peak.max(sample.abs()));
                let time = if level > *envelope { ATTACK } else { RELEASE };
                let coefficient = (-1.0 / (time * RATE)).exp();
                *envelope = coefficient * *envelope + (1.0 - coefficient) * level;
                let over = 20.0 * envelope.max(1e-9).log10() - *threshold_db;
                let gain = if over > 0.0 {
                    10.0_f32.powf(-over * *slope / 20.0)
                } else {
                    1.0
                } * *makeup;
                for sample in frame.iter_mut() {
                    *sample *= gain;
                }
            }
            Self::Denoise(denoiser) => denoiser.process(frame),
            Self::DeEsser(de_esser) => de_esser.process(frame),
            Self::Reverb(reverb) => reverb.process(frame),
            Self::Enhance(enhancer) => enhancer.process(frame),
            Self::Channels(map) => map.apply(frame),
            // Plugins take whole blocks, in `process_block`.
            Self::Plugin(_) => {}
        }
    }

    /// Runs interleaved stereo `samples` through this stage.
    fn process_block(&mut self, samples: &mut [f32]) {
        if let Self::Plugin(plugin) = self {
            plugin.process(samples);
        } else {
            for frame in samples.chunks_exact_mut(2) {
                self.process(frame);
            }
        }
    }
}

/// A chain of stages, in order: a clip's effects, or a track's inserts.
#[derive(Debug)]
pub(super) struct Chain(Vec<Stage>);

/// A chain's effects and the curves that automate them.
pub(super) type Settings<'a> = (&'a [ClipEffect], &'a [EffectAutomation]);

impl Chain {
    pub(super) fn new((effects, automation): Settings<'_>) -> Self {
        Self(
            effects
                .iter()
                .enumerate()
                .map(|(index, effect)| {
                    Stage::new(effect, automation.iter().any(|curve| curve.stage == index))
                })
                .collect(),
        )
    }

    #[allow(clippy::cast_precision_loss)]
    fn update(&mut self, (effects, automation): Settings<'_>, frame: i64) {
        let at = (frame - frame.rem_euclid(CONTROL_FRAMES)) as f64;
        for (index, (stage, effect)) in self.0.iter_mut().zip(effects).enumerate() {
            let mut values = effect.values();
            let mut changed = false;
            for curve in automation.iter().filter(|curve| curve.stage == index) {
                if let Some(value) = values.get_mut(curve.setting)
                    && !curve.points.is_empty()
                {
                    *value = gain_at(&curve.points, at);
                    changed = true;
                }
            }
            if changed {
                stage.update(effect, values);
            }
        }
    }

    /// Runs `samples`, which start at frame `start` of the chain's own time
    /// (clip-local for a clip, the timeline for a track).
    ///
    /// Each stage runs over a whole piece before the next: the same samples
    /// as running every stage frame by frame, since a stage's output
    /// depends only on what came in before, and it lets a plugin take
    /// blocks. Automated settings change at the same frames as before:
    /// pieces then end at every control point.
    pub(super) fn process(&mut self, settings: Settings<'_>, start: i64, samples: &mut [f32]) {
        if settings.1.is_empty() {
            for stage in &mut self.0 {
                stage.process_block(samples);
            }
            return;
        }
        let frames = i64::try_from(samples.len() / 2).unwrap_or(i64::MAX);
        let mut done = 0_i64;
        while done < frames {
            let frame = start + done;
            self.update(settings, frame);
            let next = (frame.div_euclid(CONTROL_FRAMES) + 1) * CONTROL_FRAMES;
            let count = (frames - done).min(next - frame);
            #[allow(clippy::cast_sign_loss, clippy::cast_possible_truncation)]
            let piece = &mut samples[(done as usize * 2)..((done + count) as usize * 2)];
            for stage in &mut self.0 {
                stage.process_block(piece);
            }
            done += count;
        }
    }
}

/// Where a cached chain stopped.
#[derive(Debug)]
struct Cached {
    effects: Vec<ClipEffect>,
    automation: Vec<EffectAutomation>,
    segment: i64,
    next_local: i64,
    chain: Chain,
}

/// Chains kept between blocks, keyed by track and clip placement.
#[derive(Debug, Default)]
pub struct EffectCache {
    chains: HashMap<(usize, usize, i64, i64), Cached>,
    preroll: Vec<f32>,
}

impl EffectCache {
    /// Applies `clip`'s effects to `samples`, the clip's source frames from
    /// clip-local frame `local_start` on.
    pub(super) fn apply(
        &mut self,
        track: usize,
        clip: &MixClip,
        source: &mut impl MixSource,
        local_start: i64,
        samples: &mut [f32],
    ) {
        if clip.effects.is_empty() {
            return;
        }
        let key = (track, clip.source, clip.timeline_start, clip.source_start);
        let frames = i64::try_from(samples.len() / 2).unwrap_or(i64::MAX);
        let mut done = 0_i64;
        while done < frames {
            let position = local_start + done;
            let segment = position.div_euclid(SEGMENT_FRAMES);
            let segment_end = (segment + 1) * SEGMENT_FRAMES;
            let count = (frames - done).min(segment_end - position);
            let mut chain = match self.chains.remove(&key) {
                Some(cached)
                    if cached.segment == segment
                        && cached.next_local == position
                        && cached.effects == clip.effects
                        && cached.automation == clip.effect_automation =>
                {
                    cached.chain
                }
                _ => self.fresh_chain(clip, source, segment, position),
            };
            #[allow(clippy::cast_sign_loss, clippy::cast_possible_truncation)]
            let range = (done as usize * 2)..((done + count) as usize * 2);
            chain.process(
                (&clip.effects, &clip.effect_automation),
                position,
                &mut samples[range],
            );
            done += count;
            self.chains.insert(
                key,
                Cached {
                    effects: clip.effects.clone(),
                    automation: clip.effect_automation.clone(),
                    segment,
                    next_local: position + count,
                    chain,
                },
            );
        }
    }

    /// A chain restarted for `segment` and run up to clip-local `position`:
    /// through the pre-roll before the segment, then the segment so far.
    fn fresh_chain(
        &mut self,
        clip: &MixClip,
        source: &mut impl MixSource,
        segment: i64,
        position: i64,
    ) -> Chain {
        let mut chain = Chain::new((&clip.effects, &clip.effect_automation));
        let from = (segment * SEGMENT_FRAMES - PREROLL_FRAMES).max(0);
        // Read in bounded pieces so a late start does not allocate much.
        let mut at = from;
        while at < position {
            let count = (position - at).min(PREROLL_FRAMES);
            #[allow(clippy::cast_sign_loss, clippy::cast_possible_truncation)]
            self.preroll.resize(count as usize * 2, 0.0);
            self.preroll.fill(0.0);
            source.read(
                clip.source,
                clip.source_start.saturating_add(at),
                &mut self.preroll,
            );
            chain.process(
                (&clip.effects, &clip.effect_automation),
                at,
                &mut self.preroll,
            );
            at += count;
        }
        chain
    }
}
