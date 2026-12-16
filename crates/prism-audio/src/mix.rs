//! The shared mix renderer (Task 8 contract item 3).
//!
//! Playback and export both render the timeline mix through
//! [`render_mix`], so they produce identical samples. The renderer is pure:
//! every sample depends only on the plan, the source samples and its
//! absolute timeline frame, so any split of a range into blocks yields
//! bit-identical output.
//!
//! Signal order per clip: source samples, clip effects (see
//! `clip_effects`), clip gain automation, fade-in and fade-out. Per track:
//! stereo width, polarity, inserts (see `track_inserts`), peak limiting and ducking under voice tracks
//! (see `ducking`), then gain and pan. Tracks sum into the master bus, then
//! master gain applies.
//! Mute and solo are resolved when the plan is built: a plan lists only
//! audible tracks.

use super::{AudioError, StereoGainPan};

/// Sample rate of the shared mix format.
pub const MIX_SAMPLE_RATE: u32 = 48_000;

/// Interpolation from one gain point to the next, matching the project's
/// keyframe interpolation.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum GainShape {
    /// Keep the outgoing value until the next point.
    Hold,
    /// Constant velocity.
    Linear,
    /// Quadratic acceleration.
    EaseIn,
    /// Quadratic deceleration.
    EaseOut,
    /// Cubic smoothstep.
    EaseInOut,
    /// A custom ease through two bezier handles in thousandths: out x, out
    /// y, in x, in y (`prism_effects::BezierEase` evaluates the same curve).
    Bezier([u16; 4]),
}

/// One clip gain automation point.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GainPoint {
    /// Clip-local position in mix-rate frames (may be fractional).
    pub frame: f64,
    /// Linear gain at this point.
    pub value: f32,
    /// Interpolation toward the next point.
    pub shape: GainShape,
}

/// One clip placed on the mix timeline, in mix-rate frames.
#[derive(Clone, Debug, PartialEq)]
pub struct MixClip {
    /// Index of the source stream in the [`MixSource`].
    pub source: usize,
    /// First timeline frame.
    pub timeline_start: i64,
    /// Source frame played at `timeline_start`.
    pub source_start: i64,
    /// Length in frames.
    pub frames: i64,
    /// Gain automation, ordered by frame; empty means unity.
    pub gain: Vec<GainPoint>,
    /// Fade-in length in frames.
    pub fade_in: i64,
    /// Fade-out length in frames.
    pub fade_out: i64,
    /// Crossfade from the clip before, over the clip's first frames; it
    /// replaces `fade_in`.
    pub crossfade_in: Option<Crossfade>,
    /// Crossfade into the clip after, over the clip's last frames; it
    /// replaces `fade_out`.
    pub crossfade_out: Option<Crossfade>,
    /// Enabled clip effects in the order they apply, before gain and fades.
    pub effects: Vec<super::ClipEffect>,
    /// Curves for settings of the enabled stages.
    pub effect_automation: Vec<super::EffectAutomation>,
}

/// How a crossfade's two gains change across it.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CrossfadeCurve {
    /// Sine and cosine: the summed power stays constant.
    ConstantPower,
    /// Straight lines: the summed gain stays constant.
    ConstantGain,
    /// Even steps in decibels, from -60 dB.
    Exponential,
}

impl CrossfadeCurve {
    /// The incoming clip's gain `progress` (0 to 1) through the crossfade;
    /// the outgoing clip's is the gain at `1 - progress`.
    #[must_use]
    pub fn gain(self, progress: f64) -> f64 {
        let t = progress.clamp(0.0, 1.0);
        match self {
            Self::ConstantPower => (t * std::f64::consts::FRAC_PI_2).sin(),
            Self::ConstantGain => t,
            Self::Exponential if t <= 0.0 => 0.0,
            Self::Exponential => 10_f64.powf(3.0 * (t - 1.0)),
        }
    }
}

/// A crossfade at one end of a clip.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Crossfade {
    /// Length in frames.
    pub frames: i64,
    /// How the two gains change.
    pub curve: CrossfadeCurve,
}

/// One audible track: clips (which overlap only where they crossfade) plus
/// gain and pan.
#[derive(Clone, Debug, PartialEq)]
pub struct MixTrack {
    /// Linear track gain.
    pub gain: f32,
    /// Pan from -1 (left) to 1 (right).
    pub pan: f32,
    /// Side-channel gain from 0 (mono) to 2 (double width), with 1 neutral.
    pub stereo_width: f32,
    /// Whether to invert both channels before the fader.
    pub invert_polarity: bool,
    /// Peak limiter ceiling in dBFS. None bypasses the limiter.
    pub limiter_db: Option<f32>,
    /// Whether ducking tracks listen to this track.
    pub voice: bool,
    /// How this track ducks under the voice tracks; None for not at all.
    pub ducking: Option<super::MixDucking>,
    /// Absolute timeline-frame fader automation, empty for a static fader.
    pub automation: Vec<GainPoint>,
    /// Enabled insert effects in the order they apply, after stereo width
    /// and polarity and before the limiter.
    pub effects: Vec<super::ClipEffect>,
    /// Clips ordered by timeline start.
    pub clips: Vec<MixClip>,
}

/// Everything audible in a sequence.
#[derive(Clone, Debug, PartialEq)]
pub struct MixPlan {
    /// Audible tracks in stored order.
    pub tracks: Vec<MixTrack>,
    /// Linear master gain.
    pub master_gain: f32,
}

/// Decoded source samples in the mix format (interleaved stereo).
pub trait MixSource {
    /// Fills `out` with source frames starting at `start_frame` and returns
    /// how many frames were available. Unavailable frames must be zero.
    fn read(&mut self, source: usize, start_frame: i64, out: &mut [f32]) -> usize;
}

/// Reusable buffers, so steady-state rendering does not allocate.
#[derive(Debug, Default)]
pub struct MixScratch {
    clip: Vec<f32>,
    track: Vec<f32>,
    effects: super::clip_effects::EffectCache,
    /// The recent signal of each limited or voice track, before the
    /// limiter and fader, by track.
    histories: Vec<super::limiter::History>,
    gains: Vec<f32>,
    speech: super::ducking::Speech,
    inserts: super::track_inserts::TrackInserts,
}

/// Peak and RMS of one stereo signal over one rendered block.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct BlockLevels {
    /// Left-channel peak amplitude.
    pub peak_left: f32,
    /// Right-channel peak amplitude.
    pub peak_right: f32,
    /// Left-channel RMS amplitude.
    pub rms_left: f32,
    /// Right-channel RMS amplitude.
    pub rms_right: f32,
}

impl BlockLevels {
    /// Levels of `samples` (interleaved stereo) scaled per channel.
    #[allow(clippy::cast_precision_loss, clippy::cast_possible_truncation)]
    fn measure(samples: &[f32], left_gain: f32, right_gain: f32) -> Self {
        let frames = samples.len() / 2;
        if frames == 0 {
            return Self::default();
        }
        let (mut peak, mut sum) = ([0.0_f32; 2], [0.0_f64; 2]);
        for frame in samples.chunks_exact(2) {
            for (channel, gain) in [(0, left_gain), (1, right_gain)] {
                let value = frame[channel] * gain;
                peak[channel] = peak[channel].max(value.abs());
                sum[channel] += f64::from(value) * f64::from(value);
            }
        }
        let rms = |channel: usize| (sum[channel] / frames as f64).sqrt() as f32;
        Self {
            peak_left: peak[0],
            peak_right: peak[1],
            rms_left: rms(0),
            rms_right: rms(1),
        }
    }
}

/// Post-fader levels of every plan track and of the master bus for the
/// most recently rendered block.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MixLevels {
    /// One entry per plan track, after track gain and pan.
    pub tracks: Vec<BlockLevels>,
    /// The master bus, after master gain.
    pub master: BlockLevels,
}

/// What a render could not supply.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct MixReport {
    /// Clip frames rendered as silence because source data was unavailable.
    pub missing_frames: u64,
}

#[allow(clippy::cast_possible_truncation)]
pub(super) fn gain_at(points: &[GainPoint], local: f64) -> f32 {
    let (Some(first), Some(last)) = (points.first(), points.last()) else {
        return 1.0;
    };
    if local <= first.frame {
        return first.value;
    }
    if local >= last.frame {
        return last.value;
    }
    let right = points.partition_point(|point| point.frame <= local);
    let (left, right) = (points[right - 1], points[right]);
    let progress = (local - left.frame) / (right.frame - left.frame);
    let fraction = match left.shape {
        GainShape::Hold => 0.0,
        GainShape::Linear => progress,
        GainShape::EaseIn => progress * progress,
        GainShape::EaseOut => 1.0 - (1.0 - progress) * (1.0 - progress),
        GainShape::EaseInOut => progress * progress * 2.0_f64.mul_add(-progress, 3.0),
        GainShape::Bezier(handles) => bezier_progress(handles, progress),
    };
    left.value + (right.value - left.value) * fraction as f32
}

/// How far a bezier-eased segment has moved at `progress`, both 0 to 1: the
/// same curve as `prism_effects::BezierEase::progress`, found by halving.
fn bezier_progress(handles: [u16; 4], progress: f64) -> f64 {
    let [out_x, out_y, in_x, in_y] = handles.map(|value| f64::from(value) / 1000.0);
    let along = |a: f64, b: f64, t: f64| {
        let rest = 1.0 - t;
        3.0 * rest * rest * t * a + 3.0 * rest * t * t * b + t * t * t
    };
    if progress <= 0.0 || progress >= 1.0 {
        return progress.clamp(0.0, 1.0);
    }
    let (mut low, mut high) = (0.0_f64, 1.0_f64);
    for _ in 0..40 {
        let middle = f64::midpoint(low, high);
        if along(out_x, in_x, middle) < progress {
            low = middle;
        } else {
            high = middle;
        }
    }
    along(out_y, in_y, f64::midpoint(low, high)).clamp(0.0, 1.0)
}

/// Fade envelope at clip-local frame `local`: the fade-in rises from 0 at
/// the first frame, the fade-out falls to `1 / fade_out` at the last, both
/// linear; a crossfade at an end replaces that end's fade and follows its
/// curve, sampled at frame centres so the two sides of a crossfade sum
/// exactly. Fades longer than the clip are limited to its length;
/// overlapping fades multiply.
#[allow(clippy::cast_precision_loss, clippy::cast_possible_truncation)]
fn fade_at(clip: &MixClip, local: i64) -> f32 {
    let mut gain = 1.0_f64;
    match clip.crossfade_in {
        Some(cross) if cross.frames > 0 => {
            if local < cross.frames {
                gain *= cross.curve.gain((local as f64 + 0.5) / cross.frames as f64);
            }
        }
        _ => {
            let fade_in = clip.fade_in.clamp(0, clip.frames);
            if local < fade_in {
                gain *= local as f64 / fade_in as f64;
            }
        }
    }
    match clip.crossfade_out {
        Some(cross) if cross.frames > 0 => {
            let left = clip.frames - local;
            if left <= cross.frames {
                gain *= cross.curve.gain((left as f64 - 0.5) / cross.frames as f64);
            }
        }
        _ => {
            let fade_out = clip.fade_out.clamp(0, clip.frames);
            if local >= clip.frames - fade_out {
                gain *= (clip.frames - local) as f64 / fade_out as f64;
            }
        }
    }
    gain as f32
}

/// Stereo width and polarity, which act on each frame alone.
pub(super) fn process_track_effects(track: &MixTrack, samples: &mut [f32]) {
    if (track.stereo_width - 1.0).abs() > f32::EPSILON {
        for frame in samples.chunks_exact_mut(2) {
            let mid = 0.5 * frame[0] + 0.5 * frame[1];
            let side = (0.5 * frame[0] - 0.5 * frame[1]) * track.stereo_width;
            frame[0] = mid + side;
            frame[1] = mid - side;
        }
    }
    if track.invert_polarity {
        for sample in samples.iter_mut() {
            *sample = -*sample;
        }
    }
}

/// Buffers [`accumulate`] uses.
pub(super) struct Buffers<'a> {
    pub(super) clip: &'a mut Vec<f32>,
    pub(super) effects: &'a mut super::clip_effects::EffectCache,
}

/// Mixes `track`'s clips with their effects, gain and fades into `out`,
/// which holds timeline frames from `start` (interleaved stereo; added to,
/// not replaced). Returns whether any clip sounded and how many frames had
/// no source data.
#[allow(
    clippy::cast_possible_truncation,
    clippy::cast_precision_loss,
    clippy::cast_sign_loss
)]
pub(super) fn accumulate(
    (track_index, track): (usize, &MixTrack),
    source: &mut impl MixSource,
    buffers: &mut Buffers<'_>,
    start: i64,
    out: &mut [f32],
) -> Result<(bool, u64), AudioError> {
    let end = start
        .checked_add(i64::try_from(out.len() / 2).map_err(|_| AudioError::SampleCountOverflow)?)
        .ok_or(AudioError::SampleCountOverflow)?;
    let (mut audible, mut missing) = (false, 0_u64);
    for clip in &track.clips {
        let clip_end = clip.timeline_start.saturating_add(clip.frames);
        let from = clip.timeline_start.max(start);
        let to = clip_end.min(end);
        if from >= to {
            continue;
        }
        audible = true;
        let frames = (to - from) as usize;
        buffers.clip.resize(frames * 2, 0.0);
        let samples = &mut buffers.clip[..frames * 2];
        let local_start = from - clip.timeline_start;
        let available = source.read(
            clip.source,
            clip.source_start.saturating_add(local_start),
            samples,
        );
        missing += frames.saturating_sub(available) as u64;
        buffers
            .effects
            .apply(track_index, clip, source, local_start, samples);
        let offset = (from - start) as usize * 2;
        for ((index, frame), local) in samples.chunks_exact(2).enumerate().zip(local_start..) {
            let gain = gain_at(&clip.gain, local as f64) * fade_at(clip, local);
            let at = offset + index * 2;
            out[at] += frame[0] * gain;
            out[at + 1] += frame[1] * gain;
        }
    }
    Ok((audible, missing))
}

/// Frames from which to `to` a track's signal is kept beyond the block
/// [`start`, `end`): the limiter's attack and release, and for voice tracks
/// the reach of every ducking track. None renders the block alone.
fn track_window(
    track: &MixTrack,
    (start, end): (i64, i64),
    reach: Option<(i64, i64)>,
) -> Option<(i64, i64)> {
    use super::ducking::{tick_ceil, tick_floor};
    use super::limiter::{LOOKAHEAD_FRAMES, RELEASE_FRAMES};
    let limited = track
        .limiter_db
        .map(|_| (start - RELEASE_FRAMES, end + LOOKAHEAD_FRAMES));
    let voice = reach
        .filter(|_| track.voice)
        .map(|(before, after)| (tick_floor(start - before), tick_ceil(end + after)));
    match (limited, voice) {
        (Some(a), Some(b)) => Some((a.0.min(b.0), a.1.max(b.1))),
        (window, None) | (None, window) => window,
    }
}

/// Brings a track's history up to the window [`from`, `to`): frames it
/// already holds are kept, so contiguous blocks render each frame once.
/// Returns how many fresh frames had no source data.
fn render_window(
    track: (usize, &MixTrack),
    source: &mut impl MixSource,
    (from, to): (i64, i64),
    scratch: &mut MixScratch,
) -> Result<u64, AudioError> {
    if scratch.histories.len() <= track.0 {
        scratch.histories.resize_with(track.0 + 1, Default::default);
    }
    let history = &mut scratch.histories[track.0];
    let next = history.keep_from(from, to);
    let fresh = usize::try_from(to - next).map_err(|_| AudioError::SampleCountOverflow)? * 2;
    let kept = history.samples.len();
    history.samples.resize(kept + fresh, 0.0);
    let mut buffers = Buffers {
        clip: &mut scratch.clip,
        effects: &mut scratch.effects,
    };
    let (_, missing) = accumulate(
        track,
        source,
        &mut buffers,
        next,
        &mut history.samples[kept..],
    )?;
    process_track_effects(track.1, &mut history.samples[kept..]);
    scratch
        .inserts
        .apply(track, source, next, &mut history.samples[kept..]);
    Ok(missing)
}

/// Renders one track's block into `scratch.track`, limited and ducked as
/// its settings ask. Returns whether any clip sounded and how many frames
/// had no source data.
fn render_track(
    track: (usize, &MixTrack),
    ceiling: Option<f32>,
    source: &mut impl MixSource,
    (start, end): (i64, i64),
    scratch: &mut MixScratch,
    reach: Option<(i64, i64)>,
) -> Result<(bool, u64), AudioError> {
    let (audible, missing) = if let Some(window) = track_window(track.1, (start, end), reach) {
        let missing = render_window(track, source, window, scratch)?;
        let history = &scratch.histories[track.0];
        let at = |frame: i64| usize::try_from(frame - history.start).unwrap_or(0) * 2;
        let block = scratch.track.len();
        scratch
            .track
            .copy_from_slice(&history.samples[at(start)..at(start) + block]);
        if let Some(ceiling) = ceiling {
            use super::limiter::{LOOKAHEAD_FRAMES, RELEASE_FRAMES, limit};
            limit(
                &history.samples[at(start - RELEASE_FRAMES)..at(end + LOOKAHEAD_FRAMES)],
                ceiling,
                &mut scratch.track,
                &mut scratch.gains,
            );
        }
        let audible = !track.1.effects.is_empty()
            || track.1.clips.iter().any(|clip| {
                clip.timeline_start < end && clip.timeline_start.saturating_add(clip.frames) > start
            });
        (audible, missing)
    } else {
        let mut buffers = Buffers {
            clip: &mut scratch.clip,
            effects: &mut scratch.effects,
        };
        let (audible, missing) =
            accumulate(track, source, &mut buffers, start, &mut scratch.track)?;
        process_track_effects(track.1, &mut scratch.track);
        scratch
            .inserts
            .apply(track, source, start, &mut scratch.track);
        // Inserts may ring on after the clips, as a reverb does.
        (audible || !track.1.effects.is_empty(), missing)
    };
    if let (Some(ducking), Some(_)) = (track.1.ducking, reach) {
        scratch.speech.apply(ducking, start, &mut scratch.track);
    }
    Ok((audible, missing))
}

/// Renders every voice track's window and measures speech around the
/// block. Returns how many fresh frames had no source data.
fn measure_speech(
    plan: &MixPlan,
    source: &mut impl MixSource,
    (start, end): (i64, i64),
    scratch: &mut MixScratch,
    reach: (i64, i64),
) -> Result<u64, AudioError> {
    let mut missing = 0;
    for (index, track) in plan.tracks.iter().enumerate() {
        if let Some(window) = track_window(track, (start, end), Some(reach))
            && track.voice
        {
            missing += render_window((index, track), source, window, scratch)?;
        }
    }
    let range = (
        super::ducking::tick_floor(start - reach.0),
        super::ducking::tick_ceil(end + reach.1),
    );
    let voices = plan
        .tracks
        .iter()
        .zip(&scratch.histories)
        .filter(|(track, _)| track.voice)
        .map(|(_, history)| history);
    scratch.speech.measure(range, voices);
    Ok(missing)
}

/// Renders the mix for timeline frames [`start_frame`, `start_frame +
/// out.len() / 2`) into `out` (interleaved stereo), replacing its contents.
///
/// # Errors
///
/// Returns [`AudioError`] for an odd buffer, a non-finite gain, or a pan,
/// stereo width or limiter ceiling outside its allowed range.
pub fn render_mix(
    plan: &MixPlan,
    source: &mut impl MixSource,
    start_frame: i64,
    out: &mut [f32],
    scratch: &mut MixScratch,
) -> Result<MixReport, AudioError> {
    render(plan, source, start_frame, out, scratch, None, None)
}

/// [`render_mix`] that also measures post-fader track and master levels
/// into `levels`. The rendered samples are identical.
///
/// # Errors
///
/// Returns the same errors as [`render_mix`].
pub fn render_mix_metered(
    plan: &MixPlan,
    source: &mut impl MixSource,
    start_frame: i64,
    out: &mut [f32],
    scratch: &mut MixScratch,
    levels: &mut MixLevels,
) -> Result<MixReport, AudioError> {
    render(plan, source, start_frame, out, scratch, Some(levels), None)
}

/// Receives each plan track's post-fader signal for one rendered block:
/// the track index, the interleaved stereo samples after fader automation,
/// and the left and right pan gains still to apply. A track with nothing
/// audible in the block reports silence.
pub type TrackTap<'a> = &'a mut dyn FnMut(usize, &[f32], f32, f32);

/// [`render_mix_metered`] that also hands every track's post-fader signal
/// to `tap`, for per-track loudness. The rendered samples are identical.
///
/// # Errors
///
/// Returns the same errors as [`render_mix`].
pub fn render_mix_tapped(
    plan: &MixPlan,
    source: &mut impl MixSource,
    start_frame: i64,
    out: &mut [f32],
    scratch: &mut MixScratch,
    levels: &mut MixLevels,
    tap: TrackTap<'_>,
) -> Result<MixReport, AudioError> {
    render(
        plan,
        source,
        start_frame,
        out,
        scratch,
        Some(levels),
        Some(tap),
    )
}

#[allow(
    clippy::cast_possible_truncation,
    clippy::cast_precision_loss,
    clippy::cast_sign_loss
)]
fn render(
    plan: &MixPlan,
    source: &mut impl MixSource,
    start_frame: i64,
    out: &mut [f32],
    scratch: &mut MixScratch,
    mut levels: Option<&mut MixLevels>,
    mut tap: Option<TrackTap<'_>>,
) -> Result<MixReport, AudioError> {
    if !out.len().is_multiple_of(2) {
        return Err(AudioError::OddInterleavedBuffer);
    }
    if !plan.master_gain.is_finite() {
        return Err(AudioError::InvalidGain);
    }
    out.fill(0.0);
    let block = i64::try_from(out.len() / 2).map_err(|_| AudioError::SampleCountOverflow)?;
    let end_frame = start_frame
        .checked_add(block)
        .ok_or(AudioError::SampleCountOverflow)?;
    scratch.track.resize(out.len(), 0.0);
    let mut report = MixReport::default();
    let reach = super::ducking::reach(&plan.tracks);
    if let Some(reach) = reach {
        report.missing_frames +=
            measure_speech(plan, source, (start_frame, end_frame), scratch, reach)?;
    }
    if let Some(levels) = levels.as_deref_mut() {
        levels.tracks.clear();
        levels
            .tracks
            .resize(plan.tracks.len(), BlockLevels::default());
    }
    for (track_index, track) in plan.tracks.iter().enumerate() {
        let mut processor = StereoGainPan::new();
        processor.set_gain(track.gain)?;
        processor.set_pan(track.pan)?;
        let (left, right) = processor.channel_gains();
        if !(0.0..=2.0).contains(&track.stereo_width) {
            return Err(AudioError::InvalidStereoWidth);
        }
        let ceiling = track
            .limiter_db
            .map(|db| {
                if !(-40.0..=0.0).contains(&db) {
                    return Err(AudioError::InvalidLimiterCeiling);
                }
                Ok(10.0_f32.powf(db / 20.0))
            })
            .transpose()?;
        scratch.track.fill(0.0);
        let (audible, missing) = render_track(
            (track_index, track),
            ceiling,
            source,
            (start_frame, end_frame),
            scratch,
            reach,
        )?;
        report.missing_frames += missing;
        if !audible {
            if let Some(tap) = tap.as_deref_mut() {
                tap(track_index, &scratch.track, 0.0, 0.0);
            }
            continue;
        }
        for (frame_index, samples) in scratch.track.chunks_exact_mut(2).enumerate() {
            let offset = i64::try_from(frame_index).unwrap_or(i64::MAX);
            let absolute = start_frame.saturating_add(offset) as f64;
            let gain = gain_at(&track.automation, absolute);
            samples[0] *= gain;
            samples[1] *= gain;
        }
        if let Some(levels) = levels.as_deref_mut() {
            levels.tracks[track_index] = BlockLevels::measure(&scratch.track, left, right);
        }
        if let Some(tap) = tap.as_deref_mut() {
            tap(track_index, &scratch.track, left, right);
        }
        for (mixed, frame) in out.chunks_exact_mut(2).zip(scratch.track.chunks_exact(2)) {
            mixed[0] += frame[0] * left;
            mixed[1] += frame[1] * right;
        }
    }
    for sample in out.iter_mut() {
        *sample *= plan.master_gain;
    }
    if let Some(levels) = levels {
        levels.master = BlockLevels::measure(out, 1.0, 1.0);
    }
    Ok(report)
}
