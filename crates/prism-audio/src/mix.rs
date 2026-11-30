//! The shared mix renderer (Task 8 contract item 3).
//!
//! Playback and export both render the timeline mix through
//! [`render_mix`], so they produce identical samples. The renderer is pure:
//! every sample depends only on the plan, the source samples and its
//! absolute timeline frame, so any split of a range into blocks yields
//! bit-identical output.
//!
//! Signal order per clip: source samples, clip gain automation, fade-in and
//! fade-out. Per track: track gain and pan through [`StereoGainPan`]. Tracks
//! sum into the master bus, then master gain applies. There is no limiter.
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
}

/// One audible track: non-overlapping clips plus gain and pan.
#[derive(Clone, Debug, PartialEq)]
pub struct MixTrack {
    /// Linear track gain.
    pub gain: f32,
    /// Pan from -1 (left) to 1 (right).
    pub pan: f32,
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
}

/// What a render could not supply.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct MixReport {
    /// Clip frames rendered as silence because source data was unavailable.
    pub missing_frames: u64,
}

#[allow(clippy::cast_possible_truncation)]
fn gain_at(points: &[GainPoint], local: f64) -> f32 {
    let (Some(first), Some(last)) = (points.first(), points.last()) else {
        return 1.0;
    };
    if local <= first.frame {
        return first.value;
    }
    if local >= last.frame {
        return last.value;
    }
    let right = points.partition_point(|point| point.frame < local);
    let (left, right) = (points[right - 1], points[right]);
    let progress = (local - left.frame) / (right.frame - left.frame);
    let fraction = match left.shape {
        GainShape::Hold => 0.0,
        GainShape::Linear => progress,
        GainShape::EaseIn => progress * progress,
        GainShape::EaseOut => 1.0 - (1.0 - progress) * (1.0 - progress),
        GainShape::EaseInOut => progress * progress * 2.0_f64.mul_add(-progress, 3.0),
    };
    left.value + (right.value - left.value) * fraction as f32
}

/// Linear fade envelope at clip-local frame `local`: the fade-in rises from
/// 0 at the first frame, the fade-out falls to `1 / fade_out` at the last.
/// Fades longer than the clip are limited to its length; overlapping fades
/// multiply.
#[allow(clippy::cast_precision_loss, clippy::cast_possible_truncation)]
fn fade_at(clip: &MixClip, local: i64) -> f32 {
    let fade_in = clip.fade_in.clamp(0, clip.frames);
    let fade_out = clip.fade_out.clamp(0, clip.frames);
    let mut gain = 1.0_f64;
    if local < fade_in {
        gain *= local as f64 / fade_in as f64;
    }
    if local >= clip.frames - fade_out {
        gain *= (clip.frames - local) as f64 / fade_out as f64;
    }
    gain as f32
}

/// Renders the mix for timeline frames [`start_frame`, `start_frame +
/// out.len() / 2`) into `out` (interleaved stereo), replacing its contents.
///
/// # Errors
///
/// Returns [`AudioError`] for an odd buffer, a non-finite gain or an
/// out-of-range pan.
#[allow(
    clippy::cast_possible_truncation,
    clippy::cast_precision_loss,
    clippy::cast_sign_loss
)]
pub fn render_mix(
    plan: &MixPlan,
    source: &mut impl MixSource,
    start_frame: i64,
    out: &mut [f32],
    scratch: &mut MixScratch,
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
    for track in &plan.tracks {
        let mut processor = StereoGainPan::new();
        processor.set_gain(track.gain)?;
        processor.set_pan(track.pan)?;
        let (left, right) = processor.channel_gains();
        scratch.track.fill(0.0);
        let mut audible = false;
        for clip in &track.clips {
            let clip_end = clip.timeline_start.saturating_add(clip.frames);
            let from = clip.timeline_start.max(start_frame);
            let to = clip_end.min(end_frame);
            if from >= to {
                continue;
            }
            audible = true;
            let frames = (to - from) as usize;
            scratch.clip.resize(frames * 2, 0.0);
            let samples = &mut scratch.clip[..frames * 2];
            let local_start = from - clip.timeline_start;
            let available = source.read(
                clip.source,
                clip.source_start.saturating_add(local_start),
                samples,
            );
            report.missing_frames += frames.saturating_sub(available) as u64;
            let offset = (from - start_frame) as usize * 2;
            for ((index, frame), local) in samples.chunks_exact(2).enumerate().zip(local_start..) {
                let gain = gain_at(&clip.gain, local as f64) * fade_at(clip, local);
                let at = offset + index * 2;
                scratch.track[at] += frame[0] * gain;
                scratch.track[at + 1] += frame[1] * gain;
            }
        }
        if !audible {
            continue;
        }
        for (mixed, frame) in out.chunks_exact_mut(2).zip(scratch.track.chunks_exact(2)) {
            mixed[0] += frame[0] * left;
            mixed[1] += frame[1] * right;
        }
    }
    for sample in out.iter_mut() {
        *sample *= plan.master_gain;
    }
    Ok(report)
}
