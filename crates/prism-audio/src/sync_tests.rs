//! Lining up recordings by their sound.

// The test scenes are synthesised from small counts and noise.
#![allow(
    clippy::cast_precision_loss,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss
)]

use super::{SyncError, find_offset};

const RATE: u32 = 8_000;

/// A deterministic room tone with claps and a few words: quiet noise
/// broken by bursts at irregular times.
fn scene(seconds: usize, seed: u64) -> Vec<f32> {
    let mut state = seed;
    let mut noise = move || {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        (state % 20_000) as f32 / 10_000.0 - 1.0
    };
    let mut samples: Vec<f32> = (0..seconds * RATE as usize)
        .map(|_| noise() * 0.01)
        .collect();
    let mut at = 3_000;
    while at + 2_000 < samples.len() {
        let draw = noise().abs();
        let length = 400 + (draw * 1_300.0) as usize;
        for (index, sample) in samples[at..at + length].iter_mut().enumerate() {
            let fade = 1.0 - index as f32 / length as f32;
            *sample += noise() * 0.6 * fade;
        }
        at += 2_500 + (noise().abs() * 9_000.0) as usize;
    }
    samples
}

/// The same scene through another microphone: quieter, with its own hiss,
/// starting `start` samples in.
fn second_camera(scene: &[f32], start: usize, seed: u64) -> Vec<f32> {
    let mut state = seed;
    scene[start..]
        .iter()
        .map(|sample| {
            state = state
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1);
            sample * 0.35 + ((state >> 33) % 2_000) as f32 / 400_000.0
        })
        .collect()
}

#[test]
fn a_late_camera_is_found_to_the_millisecond() -> Result<(), SyncError> {
    let room = scene(20, 7);
    // The second camera started 2.345 s later.
    let late = second_camera(&room, 18_760, 11);
    let found = find_offset(&room, &late, RATE, 60_000)?;
    assert_eq!(found.offset_ms, 2_345);
    assert!(found.strength > 0.3, "{}", found.strength);
    // And the other way round.
    assert_eq!(find_offset(&late, &room, RATE, 60_000)?.offset_ms, -2_345);
    Ok(())
}

#[test]
fn unrelated_or_silent_recordings_are_refused() {
    let room = scene(20, 7);
    let elsewhere = scene(20, 99);
    assert_eq!(
        find_offset(&room, &elsewhere, RATE, 60_000),
        Err(SyncError::NoClearMatch)
    );
    assert_eq!(
        find_offset(&room, &vec![0.0; 80_000], RATE, 60_000),
        Err(SyncError::Silent)
    );
    assert_eq!(
        find_offset(&room, &room, 44_100, 60_000),
        Err(SyncError::Rate)
    );
}

#[test]
fn a_match_beyond_the_allowed_range_is_not_found() {
    let room = scene(20, 7);
    let late = second_camera(&room, 18_760, 11);
    assert!(
        find_offset(&room, &late, RATE, 1_000).is_err_and(|error| error == SyncError::NoClearMatch)
    );
}
