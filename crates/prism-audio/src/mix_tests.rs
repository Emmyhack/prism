//! The shared mix renderer against synthetic sources.

use super::mix::{
    Crossfade, CrossfadeCurve, GainPoint, GainShape, MixClip, MixPlan, MixReport, MixScratch,
    MixSource, MixTrack, render_mix,
};
use super::{AudioError, StereoGainPan};

type TestResult = Result<(), Box<dyn std::error::Error>>;

/// Sources as frame-indexed closures; frames before 0 or past `length` are
/// unavailable.
struct Synthetic {
    length: i64,
    missing: Vec<usize>,
}

impl Synthetic {
    /// Source `s` frame `n` is (left, right) = (s + 1 + n / 1000, -(s + 1)).
    #[allow(clippy::cast_precision_loss)]
    fn sample(source: usize, frame: i64) -> (f32, f32) {
        let base = (source + 1) as f32;
        (base + frame as f32 / 1000.0, -base)
    }
}

impl MixSource for Synthetic {
    fn read(&mut self, source: usize, start_frame: i64, out: &mut [f32]) -> usize {
        let mut available = 0;
        for (index, frame) in out.chunks_exact_mut(2).enumerate() {
            let at = start_frame + i64::try_from(index).unwrap_or(i64::MAX);
            if self.missing.contains(&source) || at < 0 || at >= self.length {
                frame.fill(0.0);
            } else {
                let (left, right) = Self::sample(source, at);
                frame[0] = left;
                frame[1] = right;
                available += 1;
            }
        }
        available
    }
}

fn source() -> Synthetic {
    Synthetic {
        length: 1_000_000,
        missing: Vec::new(),
    }
}

fn clip(source: usize, timeline_start: i64, source_start: i64, frames: i64) -> MixClip {
    MixClip {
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
    }
}

fn track(clips: Vec<MixClip>) -> MixTrack {
    MixTrack {
        gain: 1.0,
        pan: 0.0,
        stereo_width: 1.0,
        invert_polarity: false,
        limiter_db: None,
        voice: false,
        ducking: None,
        automation: Vec::new(),
        effects: Vec::new(),
        clips,
    }
}

fn plan(tracks: Vec<MixTrack>) -> MixPlan {
    MixPlan {
        tracks,
        master_gain: 1.0,
    }
}

fn render(plan: &MixPlan, start: i64, frames: usize) -> Result<(Vec<f32>, MixReport), AudioError> {
    let mut out = vec![1.0; frames * 2];
    let report = render_mix(
        plan,
        &mut source(),
        start,
        &mut out,
        &mut MixScratch::default(),
    )?;
    Ok((out, report))
}

fn center() -> f32 {
    StereoGainPan::new().channel_gains().0
}

fn close(a: f32, b: f32) -> bool {
    (a - b).abs() <= 1e-5 * a.abs().max(1.0)
}

#[test]
fn places_clips_by_timeline_and_source_frame_with_the_shared_pan_law() -> TestResult {
    // Source 0 frames 500.. play at timeline 10..20; gaps are silent.
    let plan = plan(vec![track(vec![clip(0, 10, 500, 10)])]);
    let (out, report) = render(&plan, 5, 20)?;
    assert_eq!(report, MixReport::default());
    for (index, frame) in out.chunks_exact(2).enumerate() {
        let timeline = 5 + i64::try_from(index)?;
        if (10..20).contains(&timeline) {
            let (left, right) = Synthetic::sample(0, 500 + timeline - 10);
            assert!(close(frame[0], left * center()), "{timeline}");
            assert!(close(frame[1], right * center()), "{timeline}");
        } else {
            assert_eq!(frame, [0.0, 0.0], "silence outside the clip at {timeline}");
        }
    }
    Ok(())
}

#[test]
fn track_gain_pan_and_master_gain_scale_the_sum() -> TestResult {
    let mut left_track = track(vec![clip(0, 0, 0, 4)]);
    left_track.pan = -1.0;
    left_track.gain = 2.0;
    let mut right_track = track(vec![clip(1, 0, 0, 4)]);
    right_track.pan = 1.0;
    let mut plan = plan(vec![left_track, right_track]);
    plan.master_gain = 0.5;
    let (out, _) = render(&plan, 0, 4)?;
    for (index, frame) in out.chunks_exact(2).enumerate() {
        let n = i64::try_from(index)?;
        // Hard left keeps only source 0's left channel, doubled then halved;
        // hard right keeps only source 1's right channel, halved.
        assert!(close(frame[0], Synthetic::sample(0, n).0));
        assert!(close(frame[1], Synthetic::sample(1, n).1 * 0.5));
    }
    Ok(())
}

#[test]
fn fades_ramp_linearly_and_overlapping_fades_multiply() -> TestResult {
    let mut faded = clip(0, 0, 0, 10);
    faded.fade_in = 4;
    faded.fade_out = 2;
    let (out, _) = render(&plan(vec![track(vec![faded.clone()])]), 0, 10)?;
    let expected = [0.0, 0.25, 0.5, 0.75, 1.0, 1.0, 1.0, 1.0, 1.0, 0.5];
    for (index, gain) in expected.iter().enumerate() {
        let n = i64::try_from(index)?;
        let want = Synthetic::sample(0, n).0 * center() * gain;
        assert!(close(out[index * 2], want), "frame {index}");
    }
    // A clip trimmed shorter than its fades limits them to its length.
    faded.frames = 2;
    faded.fade_in = 8;
    faded.fade_out = 8;
    let (out, _) = render(&plan(vec![track(vec![faded])]), 0, 2)?;
    assert_eq!(out[0].to_bits(), 0.0_f32.to_bits());
    assert!(close(
        out[2],
        Synthetic::sample(0, 1).0 * center() * 0.5 * 0.5
    ));
    Ok(())
}

#[test]
fn gain_automation_follows_each_interpolation_shape() -> TestResult {
    for (shape, at_quarter) in [
        (GainShape::Hold, 1.0),
        (GainShape::Linear, 1.25),
        (GainShape::EaseIn, 1.0625),
        (GainShape::EaseOut, 1.4375),
        (GainShape::EaseInOut, 1.15625),
    ] {
        let mut automated = clip(0, 0, 0, 8);
        automated.gain = vec![
            GainPoint {
                frame: 2.0,
                value: 1.0,
                shape,
            },
            GainPoint {
                frame: 6.0,
                value: 2.0,
                shape: GainShape::Linear,
            },
        ];
        let (out, _) = render(&plan(vec![track(vec![automated])]), 0, 8)?;
        let gain = |frame: usize| {
            out[frame * 2] / (Synthetic::sample(0, i64::try_from(frame).unwrap_or(0)).0 * center())
        };
        assert!(
            close(gain(0), 1.0),
            "{shape:?} clamps before the first point"
        );
        assert!(close(gain(3), at_quarter), "{shape:?}: {}", gain(3));
        assert!(close(gain(7), 2.0), "{shape:?} clamps after the last point");
    }
    Ok(())
}

#[test]
fn any_block_split_renders_bit_identical_samples() -> TestResult {
    let mut first = clip(0, 3, 100, 997);
    first.fade_in = 120;
    first.fade_out = 333;
    first.gain = vec![
        GainPoint {
            frame: 0.0,
            value: 0.5,
            shape: GainShape::EaseInOut,
        },
        GainPoint {
            frame: 700.5,
            value: 1.5,
            shape: GainShape::Linear,
        },
    ];
    let mut second = track(vec![clip(1, 0, 7, 400), clip(1, 400, 900, 700)]);
    second.pan = 0.3;
    second.gain = 0.8;
    let mut plan = plan(vec![track(vec![first]), second]);
    plan.master_gain = 1.1;
    let (whole, _) = render(&plan, 0, 1_200)?;
    let mut scratch = MixScratch::default();
    let mut joined = Vec::new();
    let mut start = 0_i64;
    for block in [1_usize, 63, 256, 7, 480, 393] {
        let mut out = vec![0.0; block * 2];
        render_mix(&plan, &mut source(), start, &mut out, &mut scratch)?;
        joined.extend(out);
        start += i64::try_from(block)?;
    }
    assert_eq!(start, 1_200);
    let bits = |samples: &[f32]| {
        samples
            .iter()
            .map(|sample| sample.to_bits())
            .collect::<Vec<_>>()
    };
    assert_eq!(bits(&joined), bits(&whole));
    Ok(())
}

#[test]
fn missing_source_data_is_silent_and_reported() -> TestResult {
    let plan = plan(vec![
        track(vec![clip(0, 0, 0, 10)]),
        track(vec![clip(1, 0, 0, 10)]),
    ]);
    let mut source = Synthetic {
        length: 1_000,
        missing: vec![1],
    };
    let mut out = vec![0.0; 20];
    let report = render_mix(&plan, &mut source, 0, &mut out, &mut MixScratch::default())?;
    assert_eq!(report.missing_frames, 10);
    assert!(
        close(out[1], Synthetic::sample(0, 0).1 * center()),
        "source 0 still plays"
    );
    assert_eq!(
        render_mix(
            &plan,
            &mut source,
            0,
            &mut [0.0; 3],
            &mut MixScratch::default()
        ),
        Err(AudioError::OddInterleavedBuffer)
    );
    Ok(())
}

#[test]
#[allow(clippy::cast_possible_truncation)]
fn metered_rendering_is_identical_and_reports_post_fader_levels() -> TestResult {
    let mut loud = track(vec![clip(0, 0, 0, 4)]);
    loud.gain = 2.0;
    loud.pan = -1.0;
    let silent = track(vec![clip(1, 100, 0, 4)]);
    let mut plan = plan(vec![loud, silent]);
    plan.master_gain = 0.5;
    let (unmetered, _) = render(&plan, 0, 4)?;
    let mut out = vec![0.0; 8];
    let mut levels = super::mix::MixLevels::default();
    super::mix::render_mix_metered(
        &plan,
        &mut source(),
        0,
        &mut out,
        &mut MixScratch::default(),
        &mut levels,
    )?;
    let bits = |samples: &[f32]| {
        samples
            .iter()
            .map(|sample| sample.to_bits())
            .collect::<Vec<_>>()
    };
    assert_eq!(bits(&out), bits(&unmetered));
    assert_eq!(levels.tracks.len(), 2);
    // Track 0: source 0 left (1.000..1.003) doubled, hard left; right silent.
    assert!(close(
        levels.tracks[0].peak_left,
        Synthetic::sample(0, 3).0 * 2.0
    ));
    assert!(levels.tracks[0].peak_right.abs() < 1e-6);
    assert_eq!(
        levels.tracks[1],
        super::mix::BlockLevels::default(),
        "no clip in the block"
    );
    assert!(close(levels.master.peak_left, Synthetic::sample(0, 3).0));
    let rms: f32 = ((0..4)
        .map(|n| f64::from(Synthetic::sample(0, n).0).powi(2))
        .sum::<f64>()
        / 4.0)
        .sqrt() as f32;
    assert!(close(levels.master.rms_left, rms));
    Ok(())
}

#[test]
fn stereo_width_and_polarity_work_on_the_shared_mix() -> TestResult {
    let mut track = track(vec![clip(0, 0, 0, 4)]);
    track.stereo_width = 0.0;
    let (mono, _) = render(&plan(vec![track.clone()]), 0, 4)?;
    for frame in mono.chunks_exact(2) {
        assert!((frame[0] - frame[1]).abs() < f32::EPSILON);
    }
    track.stereo_width = 1.5;
    track.invert_polarity = true;
    let plan = plan(vec![track]);
    let (wide, _) = render(&plan, 0, 4)?;
    let gain = StereoGainPan::new().channel_gains().0;
    assert!((wide[0] - (-1.5 * gain)).abs() < f32::EPSILON);
    assert!((wide[1] - (1.5 * gain)).abs() < f32::EPSILON);
    let (tail, _) = render(&plan, 2, 2)?;
    assert_eq!(
        wide[4..].iter().map(|v| v.to_bits()).collect::<Vec<_>>(),
        tail.iter().map(|v| v.to_bits()).collect::<Vec<_>>()
    );
    Ok(())
}

#[test]
fn the_limiter_holds_the_ceiling_and_the_stereo_image_in_any_blocks() -> TestResult {
    let mut limited = track(vec![clip(0, 0, 0, 20_000)]);
    let frames = 20_000;
    let (dry, _) = render(&plan(vec![limited.clone()]), 0, frames)?;
    limited.limiter_db = Some(-6.0);
    let limited = plan(vec![limited]);
    let (wet, _) = render(&limited, 0, frames)?;
    let ceiling = 10.0_f32.powf(-6.0 / 20.0) * center();
    assert!(wet.iter().all(|sample| sample.abs() <= ceiling * 1.000_001));
    assert!(
        wet.chunks_exact(2)
            .zip(dry.chunks_exact(2))
            .all(|(w, d)| close(w[0] * d[1], w[1] * d[0]))
    );
    // Contiguous blocks of any size, and a render starting mid-way, give
    // the same samples.
    let mut scratch = MixScratch::default();
    let mut pieces = Vec::new();
    let mut start = 0;
    for size in [1_000, 777, 4_096, frames] {
        let size = size.min(frames - start);
        let mut out = vec![0.0; size * 2];
        render_mix(
            &limited,
            &mut source(),
            i64::try_from(start)?,
            &mut out,
            &mut scratch,
        )?;
        pieces.extend(out);
        start += size;
    }
    assert_eq!(start, frames);
    let bits = |samples: &[f32]| samples.iter().map(|v| v.to_bits()).collect::<Vec<_>>();
    assert_eq!(bits(&pieces), bits(&wet));
    let (tail, _) = render(&limited, 5_000, frames - 5_000)?;
    assert_eq!(bits(&tail), bits(&wet[10_000..]));
    Ok(())
}

/// Music under a voice clip at frames 48 000 to 96 000. The voice fader is
/// down, so the mix holds only the music, while ducking still hears the
/// voice before its fader. Returns the ducked plan and the plain music.
fn ducked_music() -> (MixPlan, MixPlan) {
    let mut voice = track(vec![clip(1, 48_000, 0, 48_000)]);
    voice.voice = true;
    voice.gain = 0.0;
    let mut music = track(vec![clip(0, 0, 0, 200_000)]);
    let plain = plan(vec![music.clone()]);
    music.ducking = Some(super::MixDucking {
        depth_db: 12.0,
        threshold_db: -40.0,
        fade_frames: 4_800,
    });
    (plan(vec![music, voice]), plain)
}

#[test]
fn ducking_falls_before_speech_holds_through_it_and_recovers_after() -> TestResult {
    let (ducked, plain) = ducked_music();
    let (wet, _) = render(&ducked, 0, 130_000)?;
    let (dry, _) = render(&plain, 0, 130_000)?;
    let db = |frame: usize| 20.0 * (wet[frame * 2] / dry[frame * 2]).log10();
    for (frame, expected) in [
        (20_000, 0.0),
        (45_600, -6.0),
        (70_000, -12.0),
        (102_000, -12.0),
        (110_400, -6.0),
        (120_000, 0.0),
    ] {
        assert!(
            (db(frame) - expected).abs() < 1e-3,
            "{frame}: {} dB",
            db(frame)
        );
    }
    let ratio = |w: &[f32], d: &[f32]| w[1] / d[1];
    assert!(
        wet.chunks_exact(2)
            .zip(dry.chunks_exact(2))
            .all(|(w, d)| close(w[0] / d[0], ratio(w, d))),
        "both channels duck alike"
    );
    let mut alone = ducked.clone();
    alone.tracks[1].voice = false;
    let (unkeyed, _) = render(&alone, 0, 130_000)?;
    assert_eq!(unkeyed, dry, "nothing ducks without a voice track");
    Ok(())
}

#[test]
fn ducking_renders_the_same_samples_in_any_blocks() -> TestResult {
    let (ducked, _) = ducked_music();
    let frames = 130_000;
    let (whole, _) = render(&ducked, 0, frames)?;
    let bits = |samples: &[f32]| samples.iter().map(|v| v.to_bits()).collect::<Vec<_>>();
    let mut scratch = MixScratch::default();
    let mut pieces = Vec::new();
    let mut start = 0;
    while start < frames {
        let size = 3_333.min(frames - start);
        let mut out = vec![0.0; size * 2];
        render_mix(
            &ducked,
            &mut source(),
            i64::try_from(start)?,
            &mut out,
            &mut scratch,
        )?;
        pieces.extend(out);
        start += size;
    }
    assert_eq!(bits(&pieces), bits(&whole));
    for from in [45_001, 95_999, 108_123] {
        let (tail, _) = render(&ducked, i64::try_from(from)?, frames - from)?;
        assert_eq!(bits(&tail), bits(&whole[from * 2..]), "from {from}");
    }
    Ok(())
}

#[test]
fn a_constant_gain_crossfade_of_continuous_source_is_seamless() -> TestResult {
    // Clip A plays source 0..20 and fades out over its last 10 frames; clip
    // B continues the same source from 10 and fades in over its first 10.
    let cross = Crossfade {
        frames: 10,
        curve: CrossfadeCurve::ConstantGain,
    };
    let mut outgoing = clip(0, 0, 0, 20);
    outgoing.fade_out = 5; // a crossfade replaces the plain fade
    outgoing.crossfade_out = Some(cross);
    let mut incoming = clip(0, 10, 10, 20);
    incoming.crossfade_in = Some(cross);
    let plan = plan(vec![track(vec![outgoing, incoming])]);
    let (out, _) = render(&plan, 0, 30)?;
    for (index, frame) in out.chunks_exact(2).enumerate() {
        let timeline = i64::try_from(index)?;
        let (left, right) = Synthetic::sample(0, timeline);
        assert!(close(frame[0], left * center()), "{timeline}: {}", frame[0]);
        assert!(close(frame[1], right * center()), "{timeline}");
    }
    Ok(())
}

#[test]
fn crossfade_curves_keep_their_sums() {
    for step in 0..=100 {
        let t = f64::from(step) / 100.0;
        let power = CrossfadeCurve::ConstantPower;
        let sum = power.gain(t).powi(2) + power.gain(1.0 - t).powi(2);
        assert!((sum - 1.0).abs() < 1e-12, "constant power at {t}");
        let gain = CrossfadeCurve::ConstantGain;
        assert!((gain.gain(t) + gain.gain(1.0 - t) - 1.0).abs() < 1e-12);
    }
    let exponential = CrossfadeCurve::Exponential;
    assert!(exponential.gain(0.0).abs() < f64::EPSILON);
    assert!((exponential.gain(1.0) - 1.0).abs() < 1e-12);
    // -30 dB halfway: even steps in decibels.
    assert!((20.0 * exponential.gain(0.5).log10() + 30.0).abs() < 1e-9);
}

#[test]
fn the_track_tap_hears_each_post_fader_track_and_they_sum_to_the_mix() -> TestResult {
    let mut left = track(vec![clip(0, 0, 0, 8)]);
    left.gain = 2.0;
    left.pan = -0.5;
    let mut right = track(vec![clip(1, 0, 0, 8)]);
    right.pan = 0.5;
    let silent = track(vec![clip(1, 100, 0, 4)]);
    let plan = plan(vec![left, right, silent]);
    let (untapped, _) = render(&plan, 0, 8)?;
    let mut out = vec![0.0; 16];
    let mut sum = vec![0.0_f32; 16];
    let mut heard = Vec::new();
    super::mix::render_mix_tapped(
        &plan,
        &mut source(),
        0,
        &mut out,
        &mut MixScratch::default(),
        &mut super::mix::MixLevels::default(),
        &mut |index, samples: &[f32], gain_left, gain_right| {
            heard.push(index);
            for (total, frame) in sum.chunks_exact_mut(2).zip(samples.chunks_exact(2)) {
                total[0] += frame[0] * gain_left;
                total[1] += frame[1] * gain_right;
            }
        },
    )?;
    assert_eq!(heard, [0, 1, 2], "every track, silent ones too");
    assert_eq!(
        out.iter().map(|s| s.to_bits()).collect::<Vec<_>>(),
        untapped.iter().map(|s| s.to_bits()).collect::<Vec<_>>(),
        "tapping changes nothing"
    );
    assert!(
        out.iter()
            .zip(&sum)
            .all(|(mixed, tapped)| close(*mixed, *tapped))
    );
    Ok(())
}
