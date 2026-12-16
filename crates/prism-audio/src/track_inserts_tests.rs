//! Track inserts: the same samples as the effect on a lone clip, however a
//! range is split or sought, and a tail that outlives the clips.

use super::super::{
    ClipEffect, MixClip, MixPlan, MixScratch, MixSource, MixTrack, SEGMENT_FRAMES, render_mix,
};
use std::f32::consts::TAU;

type TestResult = Result<(), Box<dyn std::error::Error>>;

/// One source: a 300 Hz and a 2 kHz tone with a little 9 kHz, stereo.
struct Tones;

impl MixSource for Tones {
    fn read(&mut self, _source: usize, start_frame: i64, out: &mut [f32]) -> usize {
        for (frame, pair) in (start_frame..).zip(out.chunks_exact_mut(2)) {
            #[allow(clippy::cast_precision_loss)]
            let time = frame as f32 / 48_000.0;
            let value = 0.3 * (TAU * 300.0 * time).sin()
                + 0.2 * (TAU * 2_000.0 * time).sin()
                + 0.05 * (TAU * 9_000.0 * time).sin();
            pair.fill(value);
        }
        out.len() / 2
    }
}

fn clip(frames: i64, effects: Vec<ClipEffect>) -> MixClip {
    MixClip {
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
    }
}

fn plan(clips: Vec<MixClip>, effects: Vec<ClipEffect>) -> MixPlan {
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
            effects,
            clips,
        }],
        master_gain: 1.0,
    }
}

/// Renders `frames` from `start` in blocks of `block` frames.
fn render(
    plan: &MixPlan,
    start: i64,
    frames: usize,
    block: usize,
) -> Result<Vec<f32>, Box<dyn std::error::Error>> {
    let mut scratch = MixScratch::default();
    let mut out = vec![0.0; frames * 2];
    let mut done = 0;
    while done < frames {
        let count = block.min(frames - done);
        render_mix(
            plan,
            &mut Tones,
            start + i64::try_from(done)?,
            &mut out[done * 2..(done + count) * 2],
            &mut scratch,
        )?;
        done += count;
    }
    Ok(out)
}

fn chain() -> Vec<ClipEffect> {
    vec![
        ClipEffect::HighPass { cutoff_hz: 400.0 },
        ClipEffect::Compressor {
            threshold_db: -24.0,
            ratio: 4.0,
            makeup_db: 3.0,
        },
        ClipEffect::DeEsser {
            frequency_hz: 6_000.0,
            threshold_db: -40.0,
            reduction_db: 6.0,
        },
    ]
}

#[test]
fn an_insert_on_a_lone_clip_sounds_like_the_effect_on_the_clip() -> TestResult {
    // A clip from the timeline's start, unity gain, no fades: the track's
    // mix is the clip's source, so both chains hear the same samples.
    let frames = 5 * 48_000;
    let on_clip = plan(vec![clip(6 * 48_000, chain())], Vec::new());
    let on_track = plan(vec![clip(6 * 48_000, Vec::new())], chain());
    let expected = render(&on_clip, 0, frames, frames)?;
    let whole = render(&on_track, 0, frames, frames)?;
    assert_eq!(whole, expected);
    for block in [1, 333, 1_024, 47_999] {
        assert_eq!(render(&on_track, 0, frames, block)?, whole, "block {block}");
    }
    // A seek past a restart gives what playing up to it gives.
    let late = usize::try_from(SEGMENT_FRAMES + 12_345)?;
    let sought = render(&on_track, i64::try_from(late)?, 48_000, 512)?;
    assert_eq!(sought, whole[late * 2..(late + 48_000) * 2]);
    // A limited track renders through its look-ahead window: the inserts
    // still come before the limiter, as the clip's effects do.
    let limited = |mut plan: MixPlan| {
        plan.tracks[0].limiter_db = Some(-9.0);
        plan
    };
    let limited_clip = render(&limited(on_clip), 0, frames, 4_096)?;
    assert_eq!(
        render(&limited(on_track.clone()), 0, frames, 4_096)?,
        limited_clip
    );
    assert_eq!(
        render(&limited(on_track.clone()), 0, frames, 777)?,
        limited_clip
    );
    // And the inserts did something.
    assert_ne!(
        whole,
        render(
            &plan(vec![clip(6 * 48_000, Vec::new())], Vec::new()),
            0,
            frames,
            frames
        )?
    );
    Ok(())
}

#[test]
fn a_reverb_insert_rings_on_after_the_last_clip() -> TestResult {
    let reverb = || ClipEffect::Reverb {
        size: 0.7,
        damping: 0.4,
        mix: 50.0,
    };
    let peak = |samples: &[f32]| {
        samples
            .iter()
            .fold(0.0_f32, |most, value| most.max(value.abs()))
    };
    // Half a second of tone; listen 50 to 150 ms after it stops.
    let after = 26_400 * 2..31_200 * 2;
    let on_track = render(
        &plan(vec![clip(24_000, Vec::new())], vec![reverb()]),
        0,
        48_000,
        4_096,
    )?;
    let on_clip = render(
        &plan(vec![clip(24_000, vec![reverb()])], Vec::new()),
        0,
        48_000,
        4_096,
    )?;
    assert!(
        peak(&on_track[after.clone()]) > 1e-3,
        "the track's room rings on"
    );
    assert!(
        peak(&on_clip[after]) < 1e-6,
        "a clip's effects end with the clip"
    );
    // With no inserts, the track stops with its clip.
    let none = render(
        &plan(vec![clip(24_000, Vec::new())], Vec::new()),
        0,
        48_000,
        4_096,
    )?;
    assert!(peak(&none[24_000 * 2..]) < 1e-6);
    Ok(())
}
