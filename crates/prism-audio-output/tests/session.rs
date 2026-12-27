//! Playback sessions driven by a hand-stepped device at exact virtual times.

use prism_audio::{LoudnessMeter, MixClip, MixPlan, MixScratch, MixSource, MixTrack, render_mix};
use prism_audio_output::{
    OutputConsumer, PlaybackPlan, PlaybackSession, RAMP_FRAMES, SessionConfig,
};
use prism_playback::{
    AudioChunkDecoder, AudioChunkRequest, AudioSource, AudioSourceKey, CHUNK_FRAMES,
};
use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use std::time::{Duration, Instant};

type TestResult<T = ()> = Result<T, Box<dyn std::error::Error>>;

const DEVICE_BLOCK: usize = 480;
const LATENCY: u64 = 960;
/// Frames faded in after the session starts or seeks.
const FADE: usize = 256;

/// Source `s` frame `n`: left `(s + 1) * ((n % 1009) - 504) / 1000`, right
/// its negation.
#[allow(clippy::cast_precision_loss)]
fn sample(source: usize, frame: i64) -> (f32, f32) {
    let value = (source as f32 + 1.0) * ((frame.rem_euclid(1_009) - 504) as f32) / 1_000.0;
    (value, -value)
}

fn source_index(key: &AudioSourceKey) -> usize {
    usize::from(key.sha256.as_bytes()[0] - b'a')
}

struct FakeDecoder;

impl AudioChunkDecoder for FakeDecoder {
    fn decode(&mut self, request: &AudioChunkRequest, _: &AtomicBool) -> Result<Vec<f32>, String> {
        let source = source_index(&request.key.source);
        let start = i64::try_from(request.key.index).map_err(|e| e.to_string())? * 48_000;
        Ok((0..CHUNK_FRAMES)
            .flat_map(|n| {
                let (left, right) = sample(source, start + i64::try_from(n).unwrap_or(0));
                [left, right]
            })
            .collect())
    }
}

/// The same samples, read directly, for offline reference renders.
struct Direct;

impl MixSource for Direct {
    fn read(&mut self, source: usize, start_frame: i64, out: &mut [f32]) -> usize {
        for (index, frame) in out.chunks_exact_mut(2).enumerate() {
            let (left, right) = sample(source, start_frame + i64::try_from(index).unwrap_or(0));
            frame[0] = left;
            frame[1] = right;
        }
        out.len() / 2
    }
}

fn audio_source(name: &str) -> AudioSource {
    AudioSource {
        path: PathBuf::from(format!("/media/{name}.wav")),
        key: AudioSourceKey {
            sha256: name.repeat(64),
            byte_length: 1,
            audio_ordinal: 0,
            speed: prism_timeline::RationalTime::from_integer(1),
            maintain_pitch: true,
        },
        channels: 2,
    }
}

/// Two tracks: source a from frame 0 for 10 s; source b at 0.5-8 s.
fn plan(master_gain: f32) -> PlaybackPlan {
    let clip = |source, timeline_start, source_start, frames| MixClip {
        source,
        timeline_start,
        source_start,
        frames,
        gain: Vec::new(),
        fade_in: 0,
        fade_out: 0,
        crossfade_in: None,
        crossfade_out: None,
        effects: Vec::new(),
        effect_automation: Vec::new(),
    };
    PlaybackPlan {
        track_keys: Vec::new(),
        plan: MixPlan {
            tracks: vec![
                MixTrack {
                    gain: 1.0,
                    pan: -0.4,
                    stereo_width: 1.0,
                    invert_polarity: false,
                    limiter_db: None,
                    voice: false,
                    ducking: None,
                    automation: Vec::new(),
                    effects: Vec::new(),
                    clips: vec![clip(0, 0, 1_000, 480_000)],
                },
                MixTrack {
                    gain: 0.7,
                    pan: 0.6,
                    stereo_width: 1.0,
                    invert_polarity: false,
                    limiter_db: None,
                    voice: false,
                    ducking: None,
                    automation: Vec::new(),
                    effects: Vec::new(),
                    clips: vec![clip(1, 24_000, 3_000, 360_000)],
                },
            ],
            master_gain,
        },
        sources: vec![audio_source("a"), audio_source("b")],
    }
}

fn reference(plan: &PlaybackPlan, start: i64, frames: usize) -> TestResult<Vec<f32>> {
    let mut out = vec![0.0; frames * 2];
    render_mix(
        &plan.plan,
        &mut Direct,
        start,
        &mut out,
        &mut MixScratch::default(),
    )?;
    Ok(out)
}

struct Harness {
    session: PlaybackSession,
    consumer: OutputConsumer,
    now: u64,
    played: Vec<f32>,
}

impl Harness {
    fn start(plan: PlaybackPlan) -> TestResult<Self> {
        let (session, consumer) =
            PlaybackSession::start(0, plan, FakeDecoder, SessionConfig::default());
        let harness = Self {
            session,
            consumer,
            now: 0,
            played: Vec::new(),
        };
        harness.wait_buffered()?;
        Ok(harness)
    }

    /// Waits until the output thread has comfortably more than a device
    /// block buffered.
    fn wait_buffered(&self) -> TestResult {
        let deadline = Instant::now() + Duration::from_secs(10);
        // The output thread tops the ring up a block at a time towards 4,096
        // frames, so anything over a device block is enough to proceed.
        while self.session.buffered_frames() < 2_048 {
            if Instant::now() > deadline {
                return Err("the output thread never filled the ring".into());
            }
            std::thread::sleep(Duration::from_millis(1));
        }
        Ok(())
    }

    /// Runs one device callback at the current virtual time, then advances
    /// virtual time by one block.
    fn step(&mut self) -> TestResult<Vec<f32>> {
        self.wait_buffered()?;
        let mut out = vec![0.0; DEVICE_BLOCK * 2];
        self.consumer.fill(&mut out, LATENCY, self.now);
        self.now += 10_000_000;
        self.played.extend_from_slice(&out);
        Ok(out)
    }
}

fn bits(samples: &[f32]) -> Vec<u32> {
    samples.iter().map(|sample| sample.to_bits()).collect()
}

#[test]
fn plays_sample_exact_mix_and_reports_the_audible_frame() -> TestResult {
    let mut harness = Harness::start(plan(1.0))?;
    let clock = harness.session.clock();
    harness.session.play();
    let blocks = 200; // 2 s
    for block in 0..blocks {
        let at = harness.now;
        harness.step()?;
        let handed = i64::try_from(block * DEVICE_BLOCK)?;
        // Exactly what was handed to the device, minus output latency.
        assert_eq!(clock.position_frames_at(at), handed - 960, "block {block}");
        // Halfway through the block, half a block later (5 ms = 240 frames).
        assert_eq!(clock.position_frames_at(at + 5_000_000), handed - 960 + 240);
        // A stalled device never lets the clock run more than a block ahead.
        assert_eq!(
            clock.position_frames_at(at + 1_000_000_000),
            handed - 960 + 480
        );
    }
    let expected = reference(&plan(1.0), 0, blocks * DEVICE_BLOCK)?;
    let skip = FADE.max(RAMP_FRAMES as usize) * 2;
    assert_eq!(bits(&harness.played[skip..]), bits(&expected[skip..]));
    assert_eq!(clock.underrun_frames(), 0);
    // The meters measure the output's loudness as it plays; the output
    // thread renders a little ahead of the device, so allow 0.5 LU.
    let mut exact = LoudnessMeter::default();
    exact.push(&expected)?;
    let loudness = harness.session.meters().snapshot().loudness;
    let expected = exact.integrated().lufs;
    assert!(
        (f64::from(loudness.integrated) - expected).abs() < 0.5,
        "{} vs {expected}",
        loudness.integrated
    );
    assert!(loudness.momentary > -70.0 && loudness.short_term > -70.0);
    // The highest true peak so far is the played signal's.
    let peak = 20.0 * exact.true_peak().log10();
    assert!(
        (loudness.true_peak - peak).abs() < 0.5,
        "{} vs {peak} dBTP",
        loudness.true_peak
    );
    // A reset reaches the output thread and clears the readings; new ones
    // need 400 ms more audio (40 device blocks).
    harness.session.reset_loudness();
    let deadline = Instant::now() + Duration::from_secs(10);
    for _ in 0..20 {
        if harness
            .session
            .meters()
            .snapshot()
            .loudness
            .integrated
            .is_infinite()
        {
            return Ok(());
        }
        harness.step()?;
        if Instant::now() > deadline {
            break;
        }
    }
    Err("the loudness reset never reached the meters".into())
}

#[test]
fn pause_ramps_out_and_holds_the_clock_then_resumes_in_place() -> TestResult {
    let mut harness = Harness::start(plan(1.0))?;
    let clock = harness.session.clock();
    harness.session.play();
    for _ in 0..10 {
        harness.step()?;
    }
    harness.session.pause();
    let paused = harness.step()?;
    let ramp = RAMP_FRAMES as usize;
    assert!(
        paused[ramp * 2..]
            .iter()
            .all(|sample| sample.to_bits() == 0)
    );
    let held = clock.position_frames_at(harness.now);
    for _ in 0..5 {
        let silent = harness.step()?;
        assert!(silent.iter().all(|sample| sample.to_bits() == 0));
        assert_eq!(clock.position_frames_at(harness.now + 3_000_000), held);
    }
    // Resuming continues from the first frame not yet played.
    harness.session.play();
    let resume_at = i64::try_from(10 * DEVICE_BLOCK + ramp)?;
    let resumed = harness.step()?;
    let expected = reference(&plan(1.0), resume_at, DEVICE_BLOCK)?;
    assert_eq!(bits(&resumed[ramp * 2..]), bits(&expected[ramp * 2..]));
    Ok(())
}

#[test]
fn seek_discards_buffered_audio_and_plays_the_new_position() -> TestResult {
    let mut harness = Harness::start(plan(1.0))?;
    let clock = harness.session.clock();
    harness.session.play();
    for _ in 0..5 {
        harness.step()?;
    }
    harness.session.seek(96_000);
    // Let the output thread start the new segment.
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        let at = harness.now;
        let out = harness.step()?;
        if clock.sample().timeline_frame >= 96_000 {
            assert_eq!(clock.sample().timeline_frame, 96_000);
            assert_eq!(clock.position_frames_at(at), 96_000 - 960);
            let expected = reference(&plan(1.0), 96_000, DEVICE_BLOCK)?;
            assert_eq!(bits(&out[FADE * 2..]), bits(&expected[FADE * 2..]));
            return Ok(());
        }
        if Instant::now() > deadline {
            return Err("seek never reached the device".into());
        }
    }
}

#[test]
fn plan_changes_crossfade_and_then_match_the_new_plan_exactly() -> TestResult {
    let mut harness = Harness::start(plan(1.0))?;
    harness.session.play();
    for _ in 0..5 {
        harness.step()?;
    }
    harness.session.set_plan(plan(0.25));
    // The change lands after the ring's buffered depth plays out.
    for _ in 0..60 {
        harness.step()?;
    }
    let frames = harness.played.len() / 2;
    let old = reference(&plan(1.0), 0, frames)?;
    let new = reference(&plan(0.25), 0, frames)?;
    let switched = (0..frames)
        .find(|frame| {
            harness.played[frame * 2].to_bits() != old[frame * 2].to_bits() && *frame > FADE
        })
        .ok_or("the new plan never played")?;
    let settled = switched + 1_024;
    assert_eq!(
        bits(&harness.played[settled * 2..]),
        bits(&new[settled * 2..])
    );
    for frame in switched..settled {
        for channel in 0..2 {
            let (a, b) = (old[frame * 2 + channel], new[frame * 2 + channel]);
            let value = harness.played[frame * 2 + channel];
            assert!(
                value >= a.min(b) - 1e-6 && value <= a.max(b) + 1e-6,
                "frame {frame} leaves the crossfade range"
            );
        }
    }
    Ok(())
}

#[test]
fn repeated_seeks_without_a_device_never_wedge_the_output_thread() {
    let (session, consumer) =
        PlaybackSession::start(0, plan(1.0), FakeDecoder, SessionConfig::default());
    // No device ever runs, so stale audio from every seek stays in the ring.
    for seek in 1..=10 {
        session.seek(seek * 48_000);
        std::thread::sleep(Duration::from_millis(20));
    }
    let started = Instant::now();
    drop(session);
    drop(consumer);
    assert!(
        started.elapsed() < Duration::from_secs(2),
        "dropping the session hung"
    );
}

#[test]
fn each_track_has_its_own_loudness_which_follows_it_across_plans() -> TestResult {
    let keyed = |mut plan: PlaybackPlan, keys: Vec<u128>| {
        plan.track_keys = keys;
        plan
    };
    let mut harness = Harness::start(keyed(plan(1.0), vec![1, 2]))?;
    harness.session.play();
    let blocks = 200; // 2 s
    for _ in 0..blocks {
        harness.step()?;
    }
    // Each reading is the track alone after its fader and pan.
    let alone = |index: usize| -> TestResult<f64> {
        let mut only = plan(1.0);
        only.plan.tracks = vec![only.plan.tracks.remove(index)];
        let mut exact = LoudnessMeter::default();
        exact.push(&reference(&only, 0, blocks * DEVICE_BLOCK)?)?;
        Ok(exact.integrated().lufs)
    };
    let readings = harness.session.meters().snapshot().track_loudness;
    assert_eq!(readings.len(), 2);
    for (index, reading) in readings.iter().enumerate() {
        let expected = alone(index)?;
        assert!(
            (f64::from(reading.integrated) - expected).abs() < 0.5,
            "track {index}: {} vs {expected}",
            reading.integrated
        );
    }
    let second = readings[1].integrated;
    // Reordered (as after muting or moving tracks), each track keeps its
    // reading: a new meter would need 400 ms before reading anything.
    let mut swapped = plan(1.0);
    swapped.plan.tracks.reverse();
    harness.session.set_plan(keyed(swapped, vec![2, 1]));
    for _ in 0..20 {
        harness.step()?;
    }
    let readings = harness.session.meters().snapshot().track_loudness;
    assert!(
        (readings[0].integrated - second).abs() < 0.5,
        "{} vs {second}",
        readings[0].integrated
    );
    Ok(())
}

/// Steps until the device plays the segment a seek to `frame` started,
/// returning that callback's samples and virtual time.
fn step_until_segment(harness: &mut Harness, frame: i64) -> TestResult<(Vec<f32>, u64)> {
    let clock = harness.session.clock();
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        let at = harness.now;
        let out = harness.step()?;
        if clock.sample().timeline_frame == frame {
            return Ok((out, at));
        }
        if Instant::now() > deadline {
            return Err("the shuttle never reached the device".into());
        }
    }
}

#[test]
fn shuttle_plays_backward_reversed_and_faster_averaged_with_its_clock() -> TestResult {
    let mut harness = Harness::start(plan(1.0))?;
    let clock = harness.session.clock();
    harness.session.play();
    harness.step()?;

    // Backward at normal speed: the mix, reversed; the clock runs down.
    harness.session.seek_at_rate(240_000, -1);
    let (out, at) = step_until_segment(&mut harness, 240_000)?;
    assert_eq!(clock.position_frames_at(at), 240_000 + 960);
    let forward = reference(&plan(1.0), 240_000 - 479, DEVICE_BLOCK)?;
    let reversed: Vec<f32> = forward.chunks_exact(2).rev().flatten().copied().collect();
    assert_eq!(bits(&out[FADE * 2..]), bits(&reversed[FADE * 2..]));
    let at = harness.now;
    harness.step()?;
    assert_eq!(clock.sample().timeline_frame, 240_000 - 480);
    assert_eq!(clock.position_frames_at(at), 240_000 - 480 + 960);

    // 4× forward: each output frame is the mean of four timeline frames.
    harness.session.seek_at_rate(96_000, 4);
    let (out, _) = step_until_segment(&mut harness, 96_000)?;
    let wide = reference(&plan(1.0), 96_000, DEVICE_BLOCK * 4)?;
    for (index, frame) in out.chunks_exact(2).enumerate().skip(FADE) {
        let run = &wide[index * 8..index * 8 + 8];
        let left = (run[0] + run[2] + run[4] + run[6]) / 4.0;
        let right = (run[1] + run[3] + run[5] + run[7]) / 4.0;
        assert!((frame[0] - left).abs() < 1e-6, "left at {index}");
        assert!((frame[1] - right).abs() < 1e-6, "right at {index}");
    }
    harness.step()?;
    assert_eq!(clock.sample().timeline_frame, 96_000 + 4 * 480);

    // Rates past 8× play at 8×; normal seeks play at normal speed again.
    harness.session.seek_at_rate(48_000, 100);
    step_until_segment(&mut harness, 48_000)?;
    harness.step()?;
    assert_eq!(clock.sample().timeline_frame, 48_000 + 8 * 480);
    harness.session.seek(48_000);
    step_until_segment(&mut harness, 48_000)?;
    harness.step()?;
    assert_eq!(clock.sample().timeline_frame, 48_000 + 480);
    Ok(())
}

#[test]
fn a_burst_plays_its_length_faded_out_then_silence() -> TestResult {
    let mut harness = Harness::start(plan(1.0))?;
    harness.session.play();
    harness.step()?;
    harness.session.burst(96_000, 1, 2_000);
    // The burst's segment holds exactly its length once rendered.
    let deadline = Instant::now() + Duration::from_secs(10);
    while harness.session.buffered_frames() != 2_000 {
        if Instant::now() > deadline {
            return Err("the burst was never rendered".into());
        }
        std::thread::sleep(Duration::from_millis(1));
    }
    let mut out = vec![0.0; 2_400 * 2];
    for block in out.chunks_exact_mut(DEVICE_BLOCK * 2) {
        harness.consumer.fill(block, LATENCY, harness.now);
        harness.now += 10_000_000;
    }
    let expected = reference(&plan(1.0), 96_000, 2_000)?;
    // Whole between the fades, faded out over its last 256 frames, silent
    // after.
    assert_eq!(
        bits(&out[FADE * 2..(2_000 - FADE) * 2]),
        bits(&expected[FADE * 2..(2_000 - FADE) * 2])
    );
    for (index, (played, full)) in out[..4_000]
        .chunks_exact(2)
        .zip(expected.chunks_exact(2))
        .enumerate()
        .skip(2_000 - FADE)
    {
        assert!(played[0].abs() <= full[0].abs() + 1e-6, "fade at {index}");
    }
    assert!(out[(2_000 - 1) * 2].abs() < 0.01, "ends faded out");
    assert!(
        out[4_000..].iter().all(|sample| *sample == 0.0),
        "silent after"
    );
    assert!(
        !harness.session.clock().sample().advancing,
        "the clock stops"
    );
    // A backward burst plays the mix reversed.
    harness.session.burst(240_000, -1, 1_500);
    let deadline = Instant::now() + Duration::from_secs(10);
    while harness.session.buffered_frames() != 1_500 {
        if Instant::now() > deadline {
            return Err("the backward burst was never rendered".into());
        }
        std::thread::sleep(Duration::from_millis(1));
    }
    let mut out = vec![0.0; 1_440 * 2];
    for block in out.chunks_exact_mut(DEVICE_BLOCK * 2) {
        harness.consumer.fill(block, LATENCY, harness.now);
        harness.now += 10_000_000;
    }
    let forward = reference(&plan(1.0), 240_000 - 1_499, 1_500)?;
    let reversed: Vec<f32> = forward.chunks_exact(2).rev().flatten().copied().collect();
    assert_eq!(
        bits(&out[FADE * 2..(1_500 - FADE) * 2]),
        bits(&reversed[FADE * 2..(1_500 - FADE) * 2])
    );
    Ok(())
}
