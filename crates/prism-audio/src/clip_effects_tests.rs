//! Clip effects in the mix: block splits stay bit-identical, and each effect
//! does what it says on real signals.

use super::{
    ClipEffect, MixClip, MixPlan, MixScratch, MixSource, MixTrack, PREROLL_FRAMES, SEGMENT_FRAMES,
    render_mix,
};
use std::f32::consts::TAU;

/// Sources of sines: `(frequency, amplitude)` per source, stereo.
struct Sines(Vec<Vec<(f32, f32)>>);

impl MixSource for Sines {
    fn read(&mut self, source: usize, start_frame: i64, out: &mut [f32]) -> usize {
        for (index, frame) in out.chunks_exact_mut(2).enumerate() {
            #[allow(clippy::cast_precision_loss, clippy::cast_possible_wrap)]
            let time = (start_frame + index as i64) as f32 / 48_000.0;
            let value: f32 = self.0[source]
                .iter()
                .map(|(frequency, amplitude)| amplitude * (TAU * frequency * time).sin())
                .sum();
            frame[0] = value;
            frame[1] = value;
        }
        out.len() / 2
    }
}

fn plan(effects: Vec<ClipEffect>, frames: i64) -> MixPlan {
    MixPlan {
        tracks: vec![MixTrack {
            gain: 1.0,
            pan: 0.0,
            stereo_width: 1.0,
            invert_polarity: false,
            limiter_db: None,
            voice: false,
            ducking: None,
            automation: Vec::new(),
            effects: Vec::new(),
            clips: vec![MixClip {
                source: 0,
                timeline_start: 0,
                source_start: 0,
                frames,
                gain: Vec::new(),
                fade_in: 0,
                fade_out: 0,
                crossfade_in: None,
                crossfade_out: None,
                effects,
                effect_automation: Vec::new(),
            }],
        }],
        master_gain: 1.0,
    }
}

/// Renders `frames` from `start` in blocks of `block` frames.
fn render(
    plan: &MixPlan,
    sines: &mut impl MixSource,
    start: i64,
    frames: usize,
    block: usize,
) -> Result<Vec<f32>, Box<dyn std::error::Error>> {
    let mut scratch = MixScratch::default();
    let mut out = vec![0.0; frames * 2];
    let mut done = 0;
    while done < frames {
        let count = block.min(frames - done);
        let at = start + i64::try_from(done)?;
        render_mix(
            plan,
            sines,
            at,
            &mut out[done * 2..(done + count) * 2],
            &mut scratch,
        )?;
        done += count;
    }
    Ok(out)
}

fn rms(samples: &[f32]) -> f32 {
    #[allow(clippy::cast_precision_loss)]
    let count = samples.len() as f32;
    (samples.iter().map(|sample| sample * sample).sum::<f32>() / count).sqrt()
}

fn all_three() -> Vec<ClipEffect> {
    vec![
        ClipEffect::HighPass { cutoff_hz: 100.0 },
        ClipEffect::Equalizer {
            low_db: 6.0,
            mid_db: -4.0,
            high_db: 3.0,
        },
        ClipEffect::Compressor {
            threshold_db: -20.0,
            ratio: 4.0,
            makeup_db: 6.0,
        },
        ClipEffect::NoiseReduction {
            reduction_db: 18.0,
            sensitivity_db: 6.0,
        },
        ClipEffect::HumRemoval {
            frequency_hz: 60.0,
            harmonics: 3.0,
            reduction_db: 30.0,
        },
        // Over its threshold on the 5 kHz tone, so its shelf keeps moving.
        ClipEffect::DeEsser {
            frequency_hz: 4000.0,
            threshold_db: -40.0,
            reduction_db: 10.0,
        },
        // The largest room: its tail is the longest state a restart drops.
        ClipEffect::Reverb {
            size: 1.0,
            damping: 0.3,
            mix: 40.0,
        },
        // After the reverb: its own noise reduction, ahead of the reverb,
        // would leave the reverb's loud start the largest thing a restart
        // drops.
        ClipEffect::EnhanceSpeech { amount: 80.0 },
    ]
}

#[test]
fn any_block_split_and_any_start_give_identical_samples() -> Result<(), Box<dyn std::error::Error>>
{
    let plan = plan(all_three(), 10 * 48_000);
    let mut sines = Sines(vec![vec![(60.0, 0.4), (440.0, 0.3), (5000.0, 0.1)]]);
    // Five seconds across two restarts, rendered whole and in odd blocks.
    let whole = render(&plan, &mut sines, 0, 5 * 48_000, 5 * 48_000)?;
    for block in [1, 333, 1024, 47_999] {
        assert_eq!(
            render(&plan, &mut sines, 0, 5 * 48_000, block)?,
            whole,
            "block {block}"
        );
    }
    // Starting late (a seek) gives the same samples as getting there.
    let late = usize::try_from(SEGMENT_FRAMES + 12_345)?;
    let sought = render(&plan, &mut sines, i64::try_from(late)?, 48_000, 512)?;
    assert_eq!(sought, whole[late * 2..(late + 48_000) * 2]);
    Ok(())
}

/// The change in level, in dB, that `effects` make to `signal` (after the
/// first `skip` frames), against the same signal with no effects, so the
/// pan law cancels. `peak` measures peaks, otherwise RMS.
fn change_db(
    effects: Vec<ClipEffect>,
    signal: Vec<(f32, f32)>,
    skip: usize,
    peak: bool,
) -> Result<f32, Box<dyn std::error::Error>> {
    let mut sines = Sines(vec![signal]);
    let wet = render(&plan(effects, 48_000), &mut sines, 0, 48_000, 4_800)?;
    let dry = render(&plan(Vec::new(), 48_000), &mut sines, 0, 48_000, 4_800)?;
    let measure = |samples: &[f32]| {
        if peak {
            samples
                .iter()
                .fold(0.0_f32, |peak, sample| peak.max(sample.abs()))
        } else {
            rms(samples)
        }
    };
    Ok(20.0 * (measure(&wet[skip * 2..]) / measure(&dry[skip * 2..])).log10())
}

#[test]
fn the_high_pass_removes_rumble_and_keeps_the_voice() -> Result<(), Box<dyn std::error::Error>> {
    let high_pass = || vec![ClipEffect::HighPass { cutoff_hz: 200.0 }];
    assert!(
        change_db(high_pass(), vec![(30.0, 0.5)], 4_800, false)? < -26.0,
        "30 Hz is cut"
    );
    assert!(
        change_db(high_pass(), vec![(2_000.0, 0.5)], 4_800, false)?.abs() < 0.2,
        "2 kHz passes"
    );
    Ok(())
}

#[test]
fn the_equalizer_moves_each_band_by_its_gain() -> Result<(), Box<dyn std::error::Error>> {
    let eq = |low_db, mid_db, high_db| {
        vec![ClipEffect::Equalizer {
            low_db,
            mid_db,
            high_db,
        }]
    };
    let at = |effects, frequency| change_db(effects, vec![(frequency, 0.1)], 4_800, false);
    assert!(
        (at(eq(12.0, 0.0, 0.0), 40.0)? - 12.0).abs() < 1.0,
        "low shelf"
    );
    assert!(
        (at(eq(0.0, -9.0, 0.0), 1_000.0)? + 9.0).abs() < 0.5,
        "mid bell"
    );
    assert!(
        (at(eq(0.0, 0.0, 6.0), 16_000.0)? - 6.0).abs() < 1.0,
        "high shelf"
    );
    assert!(
        at(eq(12.0, 0.0, 0.0), 5_000.0)?.abs() < 0.5,
        "other bands untouched"
    );
    Ok(())
}

#[test]
fn the_compressor_turns_loud_passages_down_and_makeup_brings_them_up()
-> Result<(), Box<dyn std::error::Error>> {
    let compressor = |threshold_db, makeup_db| {
        vec![ClipEffect::Compressor {
            threshold_db,
            ratio: 4.0,
            makeup_db,
        }]
    };
    // Clip effects run before the track's pan, so a full-scale sine is 20 dB
    // over -20 dBFS; 4:1 takes away three quarters of that, 15 dB (a little
    // less, as the 10 ms detector rides just under a sine's peaks).
    let loud = || vec![(1_000.0, 1.0)];
    let reduced = change_db(compressor(-20.0, 0.0), loud(), 24_000, true)?;
    assert!((reduced + 15.0).abs() < 1.0, "{reduced}");
    let made_up = change_db(compressor(-20.0, 6.0), loud(), 24_000, true)?;
    assert!((made_up - reduced - 6.0).abs() < 0.1, "{made_up}");
    let quiet = change_db(compressor(0.0, 0.0), loud(), 24_000, true)?;
    assert!(
        quiet.abs() < 0.1,
        "below the threshold nothing changes: {quiet}"
    );
    Ok(())
}

#[test]
fn a_restart_is_inaudible() -> Result<(), Box<dyn std::error::Error>> {
    // Across the 2 s restart, the chain's output barely differs from one
    // that never restarted: compare with a plan whose pre-roll covers it.
    const { assert!(PREROLL_FRAMES >= 48_000) };
    let plan = plan(all_three(), 6 * 48_000);
    let mut sines = Sines(vec![vec![(80.0, 0.5), (900.0, 0.3)]]);
    let out = render(&plan, &mut sines, 0, 4 * 48_000, 4 * 48_000)?;
    let seam = usize::try_from(SEGMENT_FRAMES)? * 2;
    // The step at the seam is no bigger than the signal's own steps.
    let jump = (out[seam] - out[seam - 2]).abs();
    let largest = out[seam - 2_000..seam - 2]
        .windows(3)
        .map(|window| (window[2] - window[0]).abs())
        .fold(0.0_f32, f32::max);
    assert!(jump <= largest * 1.01, "jump {jump} vs {largest}");
    Ok(())
}

#[test]
fn automated_effects_change_the_sound_without_block_or_seek_dependence()
-> Result<(), Box<dyn std::error::Error>> {
    use super::{EffectAutomation, GainPoint, GainShape};
    let mut plan = plan(
        vec![ClipEffect::Equalizer {
            low_db: 0.0,
            mid_db: 0.0,
            high_db: 0.0,
        }],
        3 * 48_000,
    );
    plan.tracks[0].clips[0].effect_automation = vec![EffectAutomation {
        stage: 0,
        setting: 1,
        points: vec![
            GainPoint {
                frame: 0.0,
                value: 0.0,
                shape: GainShape::Linear,
            },
            GainPoint {
                frame: 48_000.0,
                value: -12.0,
                shape: GainShape::Hold,
            },
        ],
    }];
    let mut sines = Sines(vec![vec![(1000.0, 0.1)]]);
    let whole = render(&plan, &mut sines, 0, 3 * 48_000, 3 * 48_000)?;
    assert_eq!(whole, render(&plan, &mut sines, 0, 3 * 48_000, 333)?);
    let start = usize::try_from(SEGMENT_FRAMES)? + 37;
    let sought = render(&plan, &mut sines, i64::try_from(start)?, 2048, 257)?;
    assert_eq!(sought, whole[start * 2..(start + 2048) * 2]);
    let first = rms(&whole[..4800 * 2]);
    let last = rms(&whole[110_000 * 2..120_000 * 2]);
    assert!(
        last < first * 0.32 && last > first * 0.24,
        "{first} -> {last}"
    );
    Ok(())
}

/// Steady white noise at `noise` amplitude, with a 1 kHz tone of `tone`
/// amplitude for the first half of every second.
struct NoisyBursts {
    noise: f32,
    tone: f32,
}

impl MixSource for NoisyBursts {
    fn read(&mut self, _source: usize, start_frame: i64, out: &mut [f32]) -> usize {
        for (index, frame) in out.chunks_exact_mut(2).enumerate() {
            #[allow(clippy::cast_possible_wrap)]
            let at = start_frame + index as i64;
            // A hash of the frame, so any read of it gives the same noise.
            #[allow(clippy::cast_sign_loss)]
            let mut bits = (at as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15);
            bits ^= bits >> 31;
            bits = bits.wrapping_mul(0xBF58_476D_1CE4_E5B9);
            bits ^= bits >> 29;
            #[allow(clippy::cast_precision_loss)]
            let white = (bits >> 40) as f32 / (1_u64 << 24) as f32 * 2.0 - 1.0;
            #[allow(clippy::cast_precision_loss)]
            let time = at as f32 / 48_000.0;
            let tone = if at.rem_euclid(48_000) < 24_000 {
                self.tone * (TAU * 1000.0 * time).sin()
            } else {
                0.0
            };
            frame[0] = self.noise * white + tone;
            frame[1] = frame[0];
        }
        out.len() / 2
    }
}

/// RMS of `samples` over seconds `from`..`to` of each of seconds 1 to 3,
/// as fractions of the second.
fn rms_of_halves(samples: &[f32], from: f32, to: f32) -> f32 {
    let mut picked = Vec::new();
    for second in 1..4 {
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let (start, end) = (
            (second * 48_000 + (from * 48_000.0) as usize) * 2,
            (second * 48_000 + (to * 48_000.0) as usize) * 2,
        );
        picked.extend_from_slice(&samples[start..end]);
    }
    rms(&picked)
}

/// The amplitude of the 1 kHz tone in `samples` over fractions
/// `from`..`to` of seconds 1 to 3 (its projection on a sine and cosine).
fn tone_within(samples: &[f32], from: f32, to: f32) -> f32 {
    let (mut sine, mut cosine, mut count) = (0.0_f64, 0.0_f64, 0.0_f64);
    for second in 1..4 {
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let (start, end) = (
            second * 48_000 + (from * 48_000.0) as usize,
            second * 48_000 + (to * 48_000.0) as usize,
        );
        for frame in start..end {
            #[allow(clippy::cast_precision_loss)]
            let phase = std::f64::consts::TAU * 1000.0 * frame as f64 / 48_000.0;
            let sample = f64::from(samples[frame * 2]);
            sine += sample * phase.sin();
            cosine += sample * phase.cos();
            count += 1.0;
        }
    }
    #[allow(clippy::cast_possible_truncation)]
    let amplitude = (2.0 * sine.hypot(cosine) / count) as f32;
    amplitude
}

#[test]
fn noise_reduction_quiets_the_gaps_and_keeps_the_tone() -> Result<(), Box<dyn std::error::Error>> {
    let mut source = NoisyBursts {
        noise: 0.02,
        tone: 0.031,
    };
    let frames = 4 * 48_000;
    let wet_plan = plan(
        vec![ClipEffect::NoiseReduction {
            reduction_db: 18.0,
            sensitivity_db: 6.0,
        }],
        4 * 48_000,
    );
    let wet = render(&wet_plan, &mut source, 0, frames, 4_800)?;
    let dry = render(&plan(Vec::new(), 4 * 48_000), &mut source, 0, frames, 4_800)?;
    let db = |wet: f32, dry: f32| 20.0 * (wet / dry).log10();
    // The tone is only about 7 dB over the noise as a whole. The gaps, once
    // the cut has closed, hold only noise.
    let gaps = db(
        rms_of_halves(&wet, 0.65, 1.0),
        rms_of_halves(&dry, 0.65, 1.0),
    );
    // The tone itself, apart from the noise under it, once open again.
    let bursts = db(tone_within(&wet, 0.05, 0.5), tone_within(&dry, 0.05, 0.5));
    assert!(gaps < -12.0, "noise down {gaps} dB");
    assert!(bursts.abs() < 1.0, "tone changed {bursts} dB");
    // No reduction leaves the sound as it was, to rounding.
    let none = plan(
        vec![ClipEffect::NoiseReduction {
            reduction_db: 0.0,
            sensitivity_db: 6.0,
        }],
        4 * 48_000,
    );
    let untouched = render(&none, &mut source, 0, frames, 4_800)?;
    let error = untouched
        .iter()
        .zip(&dry)
        .fold(0.0_f32, |most, (a, b)| most.max((a - b).abs()));
    assert!(error < 1e-5, "{error}");
    Ok(())
}

fn hum(frequency_hz: f32) -> ClipEffect {
    ClipEffect::HumRemoval {
        frequency_hz,
        harmonics: 4.0,
        reduction_db: 30.0,
    }
}

#[test]
fn hum_removal_cuts_the_harmonics_and_leaves_the_rest() -> Result<(), Box<dyn std::error::Error>> {
    let change = |effect, frequency| change_db(vec![effect], vec![(frequency, 0.2)], 24_000, false);
    for (effect, frequency) in [(hum(50.0), 50.0), (hum(50.0), 150.0), (hum(60.0), 240.0)] {
        let db = change(effect, frequency)?;
        assert!(db < -25.0, "{frequency} Hz hum changed {db} dB");
    }
    for (frequency, most) in [(250.0, 0.1), (75.0, 1.0), (1000.0, 0.05), (440.0, 0.1)] {
        let db = change(hum(50.0), frequency)?;
        assert!(db.abs() < most, "{frequency} Hz changed {db} dB");
    }
    let none = ClipEffect::HumRemoval {
        frequency_hz: 50.0,
        harmonics: 4.0,
        reduction_db: 0.0,
    };
    assert!(change(none, 50.0)?.abs() < 1e-4, "no reduction, no change");
    Ok(())
}

#[test]
fn automated_hum_harmonics_add_notches() -> Result<(), Box<dyn std::error::Error>> {
    use super::{EffectAutomation, GainPoint, GainShape};
    let mut plan = plan(vec![hum(50.0)], 2 * 48_000);
    plan.tracks[0].clips[0].effect_automation = vec![EffectAutomation {
        stage: 0,
        setting: 1,
        points: vec![
            GainPoint {
                frame: 0.0,
                value: 1.0,
                shape: GainShape::Hold,
            },
            GainPoint {
                frame: 48_000.0,
                value: 4.0,
                shape: GainShape::Hold,
            },
        ],
    }];
    let mut sines = Sines(vec![vec![(150.0, 0.2)]]);
    let wet = render(&plan, &mut sines, 0, 2 * 48_000, 1_000)?;
    let first = rms(&wet[24_000 * 2..48_000 * 2]);
    let last = rms(&wet[72_000 * 2..]);
    // The centre pan law leaves 0.2 / 2 RMS.
    assert!(first > 0.099, "one notch leaves 150 Hz: {first}");
    assert!(last < 0.01, "four notches cut it: {last}");
    Ok(())
}

fn de_esser(reduction_db: f32) -> ClipEffect {
    ClipEffect::DeEsser {
        frequency_hz: 6000.0,
        threshold_db: -30.0,
        reduction_db,
    }
}

#[test]
fn the_de_esser_turns_down_loud_sibilance_only() -> Result<(), Box<dyn std::error::Error>> {
    let change = |effect, signal| change_db(vec![effect], signal, 4_800, false);
    // Loud tones over the threshold: the shelf cuts most of the 8 dB just
    // above its frequency and all of it an octave up.
    let sibilant = change(de_esser(8.0), vec![(8000.0, 0.3)])?;
    assert!(
        (-7.0..-5.5).contains(&sibilant),
        "8 kHz changed {sibilant} dB"
    );
    let high = change(de_esser(8.0), vec![(12_000.0, 0.3)])?;
    assert!((-8.3..-7.3).contains(&high), "12 kHz changed {high} dB");
    // An equally loud voice below the frequency, or quiet sibilance: untouched.
    let voice = change(de_esser(8.0), vec![(1000.0, 0.3)])?;
    assert!(voice.abs() < 0.05, "1 kHz changed {voice} dB");
    let quiet = change(de_esser(8.0), vec![(8000.0, 0.005)])?;
    assert!(quiet.abs() < 0.05, "quiet 8 kHz changed {quiet} dB");
    // With sibilance present, the voice under it stays: only the band moves.
    let mut sines = Sines(vec![vec![(300.0, 0.3), (8000.0, 0.3)]]);
    let wet = render(
        &plan(vec![de_esser(12.0)], 48_000),
        &mut sines,
        0,
        48_000,
        4_800,
    )?;
    let mut voice_only = Sines(vec![vec![(300.0, 0.3)]]);
    let dry = render(&plan(Vec::new(), 48_000), &mut voice_only, 0, 48_000, 4_800)?;
    let voice_kept =
        20.0 * (amplitude_at(&wet[9_600..], 300.0) / amplitude_at(&dry[9_600..], 300.0)).log10();
    assert!(
        voice_kept.abs() < 0.5,
        "300 Hz under sibilance changed {voice_kept} dB"
    );
    // No reduction leaves every sample as it was.
    assert!(change(de_esser(0.0), vec![(8000.0, 0.3)])?.abs() < 1e-5);
    Ok(())
}

/// The amplitude of the `frequency` component of the left channel.
fn amplitude_at(samples: &[f32], frequency: f64) -> f32 {
    let (mut sine, mut cosine) = (0.0_f64, 0.0_f64);
    let frames = samples.len() / 2;
    for (frame, pair) in samples.chunks_exact(2).enumerate() {
        #[allow(clippy::cast_precision_loss)]
        let phase = std::f64::consts::TAU * frequency * frame as f64 / 48_000.0;
        sine += f64::from(pair[0]) * phase.sin();
        cosine += f64::from(pair[0]) * phase.cos();
    }
    #[allow(clippy::cast_possible_truncation, clippy::cast_precision_loss)]
    let amplitude = (2.0 * sine.hypot(cosine) / frames as f64) as f32;
    amplitude
}

/// A source that plays `frames` of a 500 Hz tone, then silence.
struct Burst(i64);

impl MixSource for Burst {
    fn read(&mut self, _source: usize, start_frame: i64, out: &mut [f32]) -> usize {
        for (frame, pair) in (start_frame..).zip(out.chunks_exact_mut(2)) {
            #[allow(clippy::cast_precision_loss)]
            let value = if (0..self.0).contains(&frame) {
                0.5 * (std::f32::consts::TAU * 500.0 * frame as f32 / 48_000.0).sin()
            } else {
                0.0
            };
            pair.fill(value);
        }
        out.len() / 2
    }
}

#[test]
fn the_reverb_rings_on_after_the_sound_and_dies_away() -> Result<(), Box<dyn std::error::Error>> {
    let reverb = |size: f32| ClipEffect::Reverb {
        size,
        damping: 0.5,
        mix: 50.0,
    };
    let tail = |effects: Vec<ClipEffect>, from: usize, to: usize| {
        let plan = plan(effects, 3 * 48_000);
        let out = render(&plan, &mut Burst(24_000), 0, 2 * 48_000, 4_096)?;
        Ok::<_, Box<dyn std::error::Error>>(rms(&out[from * 2..to * 2]))
    };
    // 100 ms after a half-second tone stops: silent dry, ringing wet.
    assert!(tail(Vec::new(), 28_800, 33_600)? < 1e-6);
    let small = tail(vec![reverb(0.0)], 28_800, 33_600)?;
    let large = tail(vec![reverb(1.0)], 28_800, 33_600)?;
    assert!(small > 1e-3, "small room {small}");
    assert!(large > small, "large {large} small {small}");
    // A second after the tone, the largest room is gone.
    assert!(tail(vec![reverb(1.0)], 72_000, 96_000)? < large * 1e-3);
    Ok(())
}

/// Every second: a quarter second of white noise (the voice), then the
/// room's tail, the same noise falling 60 dB in `rt60` seconds, under steady
/// white noise at `floor`. Seconds 1 to 3 are measured.
struct Room {
    rt60: f32,
    floor: f32,
}

fn white(at: i64, salt: u64) -> f32 {
    #[allow(clippy::cast_sign_loss)]
    let mut bits = (at as u64 ^ salt).wrapping_mul(0x9E37_79B9_7F4A_7C15);
    bits ^= bits >> 31;
    bits = bits.wrapping_mul(0xBF58_476D_1CE4_E5B9);
    bits ^= bits >> 29;
    #[allow(clippy::cast_precision_loss)]
    let value = (bits >> 40) as f32 / (1_u64 << 24) as f32 * 2.0 - 1.0;
    value
}

impl MixSource for Room {
    fn read(&mut self, _source: usize, start_frame: i64, out: &mut [f32]) -> usize {
        for (at, frame) in (start_frame..).zip(out.chunks_exact_mut(2)) {
            #[allow(clippy::cast_precision_loss)]
            let into = at.rem_euclid(48_000) as f32 / 48_000.0;
            let envelope = if into < 0.25 {
                1.0
            } else {
                10.0_f32.powf(-3.0 * (into - 0.25) / self.rt60)
            };
            frame[0] = 0.2 * envelope * white(at, 0) + self.floor * white(at, 0x5555);
            frame[1] = frame[0];
        }
        out.len() / 2
    }
}

/// How far below the voice (0.05 to 0.25 s of each second) `from`..`to`
/// sits, in dB.
fn below_voice(samples: &[f32], from: f32, to: f32) -> f32 {
    20.0 * (rms_of_halves(samples, from, to) / rms_of_halves(samples, 0.05, 0.25)).log10()
}

#[test]
fn enhance_speech_turns_down_the_room_and_the_noise() -> Result<(), Box<dyn std::error::Error>> {
    let frames = 4 * 48_000;
    let enhance = |amount| plan(vec![ClipEffect::EnhanceSpeech { amount }], 4 * 48_000);
    let mut room = Room {
        rt60: 0.8,
        floor: 0.002,
    };
    let dry = render(&plan(Vec::new(), 4 * 48_000), &mut room, 0, frames, 4_800)?;
    let wet = render(&enhance(100.0), &mut room, 0, frames, 4_800)?;
    // The tail just after the voice, and the noise once the tail is gone.
    let tail = below_voice(&wet, 0.3, 0.5) - below_voice(&dry, 0.3, 0.5);
    let floor = below_voice(&wet, 0.9, 1.0) - below_voice(&dry, 0.9, 1.0);
    assert!(tail < -8.0, "tail {tail} dB");
    assert!(floor < -15.0, "noise {floor} dB");
    // A voice of steady level keeps its level, give or take the levelling.
    let voice = 20.0 * (rms_of_halves(&wet, 0.05, 0.25) / rms_of_halves(&dry, 0.05, 0.25)).log10();
    assert!(voice.abs() < 6.0, "voice {voice} dB");
    // Half as much does less.
    let half = render(&enhance(50.0), &mut room, 0, frames, 4_800)?;
    let half_tail = below_voice(&half, 0.3, 0.5) - below_voice(&dry, 0.3, 0.5);
    assert!(half_tail < -3.0 && half_tail > tail, "half {half_tail} dB");
    Ok(())
}

#[test]
fn enhance_speech_at_zero_leaves_the_sound_alone() -> Result<(), Box<dyn std::error::Error>> {
    let off = || vec![ClipEffect::EnhanceSpeech { amount: 0.0 }];
    for frequency in [200.0, 1_000.0, 6_000.0] {
        let change = change_db(off(), vec![(frequency, 0.3)], 4_800, false)?;
        assert!(change.abs() < 0.02, "{frequency} Hz {change} dB");
    }
    let mut room = Room {
        rt60: 0.8,
        floor: 0.002,
    };
    let dry = render(
        &plan(Vec::new(), 4 * 48_000),
        &mut room,
        0,
        4 * 48_000,
        4_800,
    )?;
    let wet = render(&plan(off(), 4 * 48_000), &mut room, 0, 4 * 48_000, 4_800)?;
    let tail = below_voice(&wet, 0.3, 0.5) - below_voice(&dry, 0.3, 0.5);
    assert!(tail.abs() < 0.1, "tail {tail} dB");
    Ok(())
}

/// A source with different, steady levels on its two channels.
struct TwoSided;

impl MixSource for TwoSided {
    fn read(&mut self, _source: usize, _start_frame: i64, out: &mut [f32]) -> usize {
        for frame in out.chunks_exact_mut(2) {
            frame[0] = 0.5;
            frame[1] = -0.25;
        }
        out.len() / 2
    }
}

#[test]
fn channel_effects_route_each_side() -> Result<(), Box<dyn std::error::Error>> {
    use super::ChannelMap;
    let frame = |effects: Vec<ClipEffect>| -> Result<[f32; 2], Box<dyn std::error::Error>> {
        let out = render(&plan(effects, 4_800), &mut TwoSided, 2_400, 1, 1)?;
        Ok([out[0], out[1]])
    };
    let [left, right] = frame(Vec::new())?;
    assert!(left > 0.0 && right < 0.0, "{left} {right}");
    let close = |a: [f32; 2], b: [f32; 2]| (a[0] - b[0]).abs() < 1e-6 && (a[1] - b[1]).abs() < 1e-6;
    let fill_left = frame(vec![ClipEffect::Channels(ChannelMap::FillLeft)])?;
    assert!(close(fill_left, [right, right]), "{fill_left:?}");
    let fill_right = frame(vec![ClipEffect::Channels(ChannelMap::FillRight)])?;
    assert!(close(fill_right, [left, left]), "{fill_right:?}");
    let swapped = frame(vec![ClipEffect::Channels(ChannelMap::Swap)])?;
    assert!(close(swapped, [right, left]), "{swapped:?}");
    // Swapping twice puts them back.
    let twice = frame(vec![
        ClipEffect::Channels(ChannelMap::Swap),
        ClipEffect::Channels(ChannelMap::Swap),
    ])?;
    assert!(close(twice, [left, right]), "{twice:?}");
    Ok(())
}
