//! Tests for telling what a recording holds (`super`).

use super::{AudioKind, AudioKindDetector, AudioTraits, beat, period};
use std::f64::consts::TAU;

/// A detector fed `seconds` of the mono signal `wave` (time in seconds to
/// a sample) as stereo at the mix rate.
fn heard(seconds: f64, mut wave: impl FnMut(f64) -> f64) -> AudioKindDetector {
    let rate = f64::from(crate::MIX_SAMPLE_RATE);
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let frames = (seconds * rate) as usize;
    #[allow(clippy::cast_precision_loss, clippy::cast_possible_truncation)]
    let samples: Vec<f32> = (0..frames)
        .flat_map(|index| {
            let sample = wave(index as f64 / rate) as f32;
            [sample, sample]
        })
        .collect();
    let mut detector = AudioKindDetector::default();
    assert_eq!(detector.push(&samples), Ok(()));
    detector
}

/// Noise from a small linear congruential generator, -1 to 1.
fn noise(seed: u64) -> impl FnMut() -> f64 {
    let mut state = seed;
    move || {
        state = state
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        #[allow(clippy::cast_precision_loss)]
        let value = (state >> 11) as f64 / (1_u64 << 53) as f64;
        value * 2.0 - 1.0
    }
}

#[test]
fn silence_and_short_audio_hold_nothing() {
    assert_eq!(AudioKindDetector::default().finish(), None);
    assert_eq!(heard(2.0, |_| 0.0).finish(), None, "silence");
    assert_eq!(heard(0.3, |t| (TAU * 220.0 * t).sin()).finish(), None);
    let mut detector = AudioKindDetector::default();
    assert!(detector.push(&[0.0; 3]).is_err());
    assert!(detector.push(&[f32::NAN, 0.0]).is_err());
}

#[test]
fn a_pitch_is_measured() {
    let rate = 16_000.0;
    let samples: Vec<f64> = (0..320)
        .map(|index| {
            let t = f64::from(index) / rate;
            (TAU * 200.0 * t).sin() + 0.5 * (TAU * 400.0 * t).sin()
        })
        .collect();
    let lag = period(&samples).unwrap_or_default();
    assert!((lag - 80.0).abs() < 0.5, "{lag}");
    let mut random = noise(7);
    let hiss: Vec<f64> = (0..320).map(|_| random()).collect();
    assert_eq!(period(&hiss), None);
}

#[test]
fn held_notes_are_music_and_a_steady_hiss_is_ambience() {
    // A scale, a note every quarter second.
    let tune = heard(5.0, |t| {
        let note = (t * 4.0).floor() % 8.0;
        let frequency = 220.0 * 2_f64.powf(note * 2.0 / 12.0);
        0.3 * (TAU * frequency * t).sin() + 0.1 * (TAU * 2.0 * frequency * t).sin()
    });
    let traits = tune.traits().unwrap_or_default();
    assert!(traits.held > 0.55, "{traits:?}");
    assert_eq!(traits.kind(), AudioKind::Music);
    let mut random = noise(3);
    let hiss = heard(5.0, move |_| 0.2 * random());
    let traits = hiss.traits().unwrap_or_default();
    assert!(traits.pitched < 0.1 && traits.spread_db < 3.0, "{traits:?}");
    assert_eq!(traits.kind(), AudioKind::Ambience);
}

#[test]
fn a_burst_is_an_effect_and_a_drum_beat_is_music() {
    let mut random = noise(5);
    let slam = heard(3.0, move |t| {
        let since = t - 0.5;
        if since > 0.0 {
            0.8 * random() * (-12.0 * since).exp()
        } else {
            0.0
        }
    });
    assert_eq!(slam.finish(), Some(AudioKind::Effects));
    let mut random = noise(9);
    let drums = heard(6.0, move |t| {
        let since = t % 0.5;
        0.8 * random() * (-30.0 * since).exp()
    });
    let traits = drums.traits().unwrap_or_default();
    assert!(traits.beat > 0.9, "{traits:?}");
    assert_eq!(traits.kind(), AudioKind::Music);
}

#[test]
fn only_a_peak_after_a_fall_is_a_beat() {
    // A slow swell only falls away within the beats searched.
    let swell: Vec<f64> = (0..500)
        .map(|frame| (TAU * f64::from(frame) / 500.0).sin())
        .collect();
    assert!(beat(&swell) < 1e-9);
    // Half a second apart (25 frames) it rises again.
    let pulses: Vec<f64> = (0..500)
        .map(|frame| if frame % 25 < 3 { 0.0 } else { -30.0 })
        .collect();
    assert!(beat(&pulses) > 0.9);
    assert!(beat(&[]) < 1e-9);
}

#[test]
fn speech_is_syllables_with_a_gliding_pitch() {
    let speech = AudioTraits {
        seconds: 10.0,
        heard: 0.9,
        pitched: 0.6,
        held: 0.25,
        dips: 2.0,
        spread_db: 8.0,
        beat: 0.05,
    };
    assert_eq!(speech.kind(), AudioKind::Dialogue);
    // The same dips on a beat are a rhythm, not words.
    let chant = AudioTraits {
        beat: 0.8,
        ..speech
    };
    assert_eq!(chant.kind(), AudioKind::Music);
    // Held pitch is singing or an instrument.
    let sung = AudioTraits {
        held: 0.7,
        ..speech
    };
    assert_eq!(sung.kind(), AudioKind::Music);
    assert_eq!(AudioTraits::default().kind(), AudioKind::Effects);
}
