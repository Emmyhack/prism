//! Builds the shared mix plan from a project (Task 8 contract items 3 and 5)
//! and feeds the renderer from the decoded chunk cache.
//!
//! Times convert to mix-rate frames by rounding to the nearest frame, so
//! clips that touch on the timeline touch in frames too.

use super::EvaluationError;
use super::audio_buffers::{
    AudioChunkCache, AudioChunkKey, AudioSource, AudioSourceKey, CHUNK_FRAMES,
};
use prism_audio::{
    ChannelMap, ClipEffect, Crossfade, CrossfadeCurve, EffectAutomation, GainPoint, GainShape,
    MIX_SAMPLE_RATE, MixClip, MixDucking, MixPlan, MixSource, MixTrack, PluginEffect,
};
use prism_core::{MediaAssetId, SequenceId};
use prism_project::{
    AnimatedProperty, AudioEffectKind, KeyframeInterpolation, Project, Sequence, Track, TrackKind,
};
use prism_timeline::{RationalTime, RoundingMode};
use std::collections::{BTreeMap, BTreeSet};

const _: () = assert!(MIX_SAMPLE_RATE == prism_media::MIX_SAMPLE_RATE);

/// Audio tracks the mix renders: unmuted, and soloed whenever any audio
/// track in the sequence is soloed. Mute wins over solo. While a ducking
/// track is heard, unmuted voice tracks that solo leaves out are rendered
/// too, silent, so it keeps ducking under them.
pub fn audible_tracks<'a>(
    project: &'a Project,
    sequence: &'a Sequence,
) -> impl Iterator<Item = &'a Track> + 'a {
    mixed_tracks(project, sequence).map(|(track, _)| track)
}

/// [`audible_tracks`], each with whether it is heard or only keys ducking.
fn mixed_tracks<'a>(
    project: &'a Project,
    sequence: &'a Sequence,
) -> impl Iterator<Item = (&'a Track, bool)> + 'a {
    let unmuted = |track: &&Track| track.kind == TrackKind::Audio && !track.muted;
    let any_solo = sequence
        .tracks
        .iter()
        .any(|track| track.kind == TrackKind::Audio && project.track_audio(track.id).solo);
    let heard = move |track: &Track| !any_solo || project.track_audio(track.id).solo;
    let ducking_heard = sequence
        .tracks
        .iter()
        .filter(unmuted)
        .any(|track| heard(track) && project.track_audio(track.id).ducking.is_some());
    sequence
        .tracks
        .iter()
        .filter(unmuted)
        .filter_map(move |track| {
            if heard(track) {
                Some((track, true))
            } else {
                (ducking_heard && project.track_audio(track.id).voice).then_some((track, false))
            }
        })
}

fn frame(time: RationalTime) -> Result<i64, EvaluationError> {
    Ok(time.to_ticks(MIX_SAMPLE_RATE, RoundingMode::NearestTiesAway)?)
}

/// Milliseconds as whole mix frames; validated settings keep this small.
#[allow(clippy::cast_possible_truncation)]
fn ms_to_frames(ms: f32) -> i64 {
    (f64::from(ms) * f64::from(MIX_SAMPLE_RATE) / 1_000.0).round() as i64
}

#[allow(clippy::cast_precision_loss)]
fn exact_frame(time: RationalTime) -> f64 {
    time.value() as f64 * f64::from(MIX_SAMPLE_RATE) / f64::from(time.timescale())
}

const fn shape(interpolation: KeyframeInterpolation) -> GainShape {
    match interpolation {
        KeyframeInterpolation::Hold => GainShape::Hold,
        KeyframeInterpolation::Linear => GainShape::Linear,
        KeyframeInterpolation::EaseIn => GainShape::EaseIn,
        KeyframeInterpolation::EaseOut => GainShape::EaseOut,
        KeyframeInterpolation::EaseInOut => GainShape::EaseInOut,
        KeyframeInterpolation::Bezier(ease) => GainShape::Bezier(ease.thousandths()),
    }
}

/// A clip's gain keyframes as clip-local mix points.
fn clip_gain(project: &Project, clip: prism_core::ClipId) -> Vec<GainPoint> {
    project
        .clip_keyframes(clip)
        .iter()
        .filter(|key| key.property == AnimatedProperty::AudioGain)
        .map(|key| GainPoint {
            frame: exact_frame(key.time),
            value: key.value,
            shape: shape(key.interpolation),
        })
        .collect()
}

/// The mix curve of an audio crossfade kind; `None` for video transitions.
const fn crossfade_curve(kind: prism_project::TransitionKind) -> Option<CrossfadeCurve> {
    match kind {
        prism_project::TransitionKind::Dissolve
        | prism_project::TransitionKind::DipToBlack
        | prism_project::TransitionKind::DipToWhite
        | prism_project::TransitionKind::Wipe
        | prism_project::TransitionKind::Push
        | prism_project::TransitionKind::Slide
        | prism_project::TransitionKind::DipToColour
        | prism_project::TransitionKind::IrisRound
        | prism_project::TransitionKind::IrisBox
        | prism_project::TransitionKind::ClockWipe => None,
        prism_project::TransitionKind::ConstantPower => Some(CrossfadeCurve::ConstantPower),
        prism_project::TransitionKind::ConstantGain => Some(CrossfadeCurve::ConstantGain),
        prism_project::TransitionKind::ExponentialFade => Some(CrossfadeCurve::Exponential),
    }
}

/// Audio crossfades (`docs/QUESTIONS.md`, "Audio crossfades"): the
/// outgoing clip plays on into its handle for the part of the crossfade
/// after the cut and the incoming clip starts early from its handle for the
/// part before; across the overlap each follows the crossfade's curve.
/// `ids[i]` is the clip that `clips[i]` plays.
fn apply_crossfades(
    sequence: &prism_project::Sequence,
    ids: &[prism_core::ClipId],
    clips: &mut [MixClip],
) -> Result<(), EvaluationError> {
    for transition in &sequence.transitions {
        let Some(curve) = crossfade_curve(transition.kind) else {
            continue;
        };
        let position = |id| ids.iter().position(|known| *known == id);
        let (Some(out_index), Some(in_index)) = (
            position(transition.outgoing_clip),
            position(transition.incoming_clip),
        ) else {
            continue;
        };
        let handles = transition.handles()?;
        let (before, after) = (frame(handles.before_cut)?, frame(handles.after_cut)?);
        let cross = Crossfade {
            frames: before + after,
            curve,
        };
        let outgoing = &mut clips[out_index];
        outgoing.frames += after;
        outgoing.crossfade_out = Some(cross);
        let incoming = &mut clips[in_index];
        incoming.timeline_start -= before;
        incoming.source_start = (incoming.source_start - before).max(0);
        incoming.frames += before;
        incoming.crossfade_in = Some(cross);
        #[allow(clippy::cast_precision_loss)]
        let shift = before as f64;
        for point in &mut incoming.gain {
            point.frame += shift;
        }
        for automation in &mut incoming.effect_automation {
            for point in &mut automation.points {
                point.frame += shift;
            }
        }
    }
    Ok(())
}

/// The mix plan for a sequence plus the source table its clips index.
/// Clips whose media is missing from `sources` (offline) are left out and
/// play as silence.
///
/// # Errors
///
/// Returns [`EvaluationError`] for a missing sequence or unrepresentable
/// time arithmetic.
pub fn build_mix_plan(
    project: &Project,
    sequence_id: SequenceId,
    sources: &BTreeMap<MediaAssetId, AudioSource>,
) -> Result<(MixPlan, Vec<AudioSourceKey>), EvaluationError> {
    let sequence = project
        .sequences
        .get(&sequence_id)
        .ok_or(EvaluationError::SequenceNotFound)?;
    let mut table: Vec<AudioSourceKey> = Vec::new();
    let mut tracks = Vec::new();
    for (track, heard) in mixed_tracks(project, sequence) {
        let mut clips = Vec::new();
        let mut ids = Vec::new();
        for clip in &track.clips {
            let Some(source) = sources.get(&clip.media_id) else {
                continue;
            };
            ids.push(clip.id);
            // A re-timed clip reads its own stretched stream, whose frames
            // count at the clip's speed.
            let key = source.key.for_clip(project, clip);
            let index = table
                .iter()
                .position(|known| *known == key)
                .unwrap_or_else(|| {
                    table.push(key);
                    table.len() - 1
                });
            let start = frame(clip.timeline_start)?;
            let end = frame(clip.timeline_end()?)?;
            let source_start = if clip.speed == prism_project::NORMAL_SPEED {
                clip.source_start
            } else {
                clip.source_start
                    .checked_mul_ratio(prism_project::NORMAL_SPEED, clip.speed)?
            };
            let fades = project.clip_fades(clip.id);
            let (effects, effect_automation) = clip_effects(project, clip.id);
            clips.push(MixClip {
                source: index,
                timeline_start: start,
                source_start: frame(source_start)?,
                frames: end - start,
                gain: clip_gain(project, clip.id),
                fade_in: frame(fades.fade_in)?,
                fade_out: frame(fades.fade_out)?,
                crossfade_in: None,
                crossfade_out: None,
                effects,
                effect_automation,
            });
        }
        apply_crossfades(sequence, &ids, &mut clips)?;
        let controls = project.track_audio(track.id);
        // Bus gain and pan are linear post-fader operations. Fold their
        // constant-power channel gains into the track processor so playback
        // and export share the bus result without allocating another buffer.
        let (bus_gain, bus_pan) = project
            .track_submix(track.id)
            .and_then(|id| project.audio().submixes.get(&id))
            .map_or((1.0, 0.0), |bus| (bus.gain, bus.pan));
        let automation = project
            .track_gain_keyframes(track.id)
            .iter()
            .map(|point| GainPoint {
                frame: exact_frame(point.time),
                value: point.value,
                shape: shape(point.interpolation),
            })
            .collect::<Vec<_>>();
        let (gain, pan) = if automation.is_empty() {
            combine_faders(controls.gain, controls.pan, bus_gain, bus_pan)
        } else {
            combine_faders(1.0, controls.pan, bus_gain, bus_pan)
        };
        tracks.push(MixTrack {
            gain: if heard { gain } else { 0.0 },
            pan,
            stereo_width: controls.stereo_width,
            invert_polarity: controls.invert_polarity,
            limiter_db: controls.limiter_db,
            voice: controls.voice,
            ducking: controls.ducking.map(|ducking| MixDucking {
                depth_db: ducking.depth_db,
                threshold_db: ducking.threshold_db,
                fade_frames: ms_to_frames(ducking.fade_ms),
            }),
            automation,
            effects: project
                .track_audio_effects(track.id)
                .iter()
                .filter(|effect| effect.enabled)
                .filter_map(|effect| mix_effect(project, effect.kind))
                .collect(),
            clips,
        });
    }
    Ok((
        MixPlan {
            tracks,
            master_gain: project.master_gain(sequence_id),
        },
        table,
    ))
}

fn combine_faders(track_gain: f32, track_pan: f32, bus_gain: f32, bus_pan: f32) -> (f32, f32) {
    let coefficient = |gain: f32, pan: f32| {
        let angle = (pan + 1.0) * std::f32::consts::FRAC_PI_4;
        (gain * angle.cos(), gain * angle.sin())
    };
    if bus_pan == 0.0 {
        return (track_gain * bus_gain, track_pan);
    }
    let (track_left, track_right) = coefficient(track_gain, track_pan);
    // The bus pan is a balance control: unity at centre, so routing a track
    // to a centred bus at unity gain leaves its level unchanged.
    let bus_left = bus_gain * (1.0 - bus_pan).min(1.0);
    let bus_right = bus_gain * (1.0 + bus_pan).min(1.0);
    let left = track_left * bus_left;
    let right = track_right * bus_right;
    let gain = left.hypot(right);
    let pan = if gain == 0.0 {
        0.0
    } else {
        ((right.atan2(left) / std::f32::consts::FRAC_PI_4) - 1.0).clamp(-1.0, 1.0)
    };
    (gain, pan)
}

/// The chunks [`prism_audio::render_mix`] reads for timeline frames
/// [`start_frame`, `start_frame + frames`) of `plan`, in track and clip
/// order, without duplicates. Derived from the plan's own frame positions,
/// so it names exactly the source frames the renderer will request.
#[must_use]
pub fn plan_mix_chunks(
    plan: &MixPlan,
    keys: &[AudioSourceKey],
    start_frame: i64,
    frames: i64,
) -> Vec<AudioChunkKey> {
    let chunk = i64::try_from(CHUNK_FRAMES).unwrap_or(i64::MAX);
    let end_frame = start_frame.saturating_add(frames);
    let mut seen = BTreeSet::new();
    let mut chunks = Vec::new();
    for clip in plan.tracks.iter().flat_map(|track| &track.clips) {
        let from = clip.timeline_start.max(start_frame);
        let to = clip
            .timeline_start
            .saturating_add(clip.frames)
            .min(end_frame);
        let Some(source) = keys.get(clip.source) else {
            continue;
        };
        if from >= to {
            continue;
        }
        let first = clip.source_start.saturating_add(from - clip.timeline_start);
        let last = first.saturating_add(to - from - 1);
        for index in first.max(0).div_euclid(chunk)..=last.div_euclid(chunk) {
            let Ok(index) = u64::try_from(index) else {
                continue;
            };
            let key = AudioChunkKey {
                source: source.clone(),
                index,
            };
            if seen.insert(key.clone()) {
                chunks.push(key);
            }
        }
    }
    chunks
}

/// Feeds [`prism_audio::render_mix`] from decoded chunks. Chunks not yet
/// decoded read as silence and count as unavailable.
pub struct CachedMixSource<'a> {
    keys: &'a [AudioSourceKey],
    cache: &'a mut AudioChunkCache,
}

impl<'a> CachedMixSource<'a> {
    /// Reads sources indexed by `keys` (from [`build_mix_plan`]) from `cache`.
    #[must_use]
    pub const fn new(keys: &'a [AudioSourceKey], cache: &'a mut AudioChunkCache) -> Self {
        Self { keys, cache }
    }
}

impl MixSource for CachedMixSource<'_> {
    fn read(&mut self, source: usize, start_frame: i64, out: &mut [f32]) -> usize {
        out.fill(0.0);
        let Some(key) = self.keys.get(source) else {
            return 0;
        };
        let chunk = i64::try_from(CHUNK_FRAMES).unwrap_or(i64::MAX);
        let wanted = out.len() / 2;
        let mut available = 0;
        let mut written = 0;
        while written < wanted {
            let at = start_frame.saturating_add(i64::try_from(written).unwrap_or(i64::MAX));
            let index = at.div_euclid(chunk);
            let within = usize::try_from(at.rem_euclid(chunk)).unwrap_or(0);
            let span = (CHUNK_FRAMES - within).min(wanted - written);
            if let Ok(index) = u64::try_from(index)
                && let Some(samples) = self.cache.get(&AudioChunkKey {
                    source: key.clone(),
                    index,
                })
            {
                // A chunk at the end of a stream may stop before `within`:
                // what is past its end is silence.
                let have = (samples.len() / 2).saturating_sub(within).min(span);
                if have > 0 {
                    out[written * 2..(written + have) * 2]
                        .copy_from_slice(&samples[within * 2..(within + have) * 2]);
                }
                available += have;
            }
            written += span;
        }
        available
    }
}
/// An audio effect in mix form. A plugin effect whose entry is missing
/// has nothing to run and is left out.
fn mix_effect(project: &Project, kind: AudioEffectKind) -> Option<ClipEffect> {
    Some(match kind {
        AudioEffectKind::HighPass { cutoff_hz } => ClipEffect::HighPass { cutoff_hz },
        AudioEffectKind::Equalizer {
            low_db,
            mid_db,
            high_db,
        } => ClipEffect::Equalizer {
            low_db,
            mid_db,
            high_db,
        },
        AudioEffectKind::Compressor {
            threshold_db,
            ratio,
            makeup_db,
        } => ClipEffect::Compressor {
            threshold_db,
            ratio,
            makeup_db,
        },
        AudioEffectKind::NoiseReduction {
            reduction_db,
            sensitivity_db,
        } => ClipEffect::NoiseReduction {
            reduction_db,
            sensitivity_db,
        },
        AudioEffectKind::HumRemoval {
            frequency_hz,
            harmonics,
            reduction_db,
        } => ClipEffect::HumRemoval {
            frequency_hz,
            harmonics,
            reduction_db,
        },
        AudioEffectKind::DeEsser {
            frequency_hz,
            threshold_db,
            reduction_db,
        } => ClipEffect::DeEsser {
            frequency_hz,
            threshold_db,
            reduction_db,
        },
        AudioEffectKind::Reverb { size, damping, mix } => ClipEffect::Reverb { size, damping, mix },
        AudioEffectKind::EnhanceSpeech { amount } => ClipEffect::EnhanceSpeech { amount },
        AudioEffectKind::FillLeft => ClipEffect::Channels(ChannelMap::FillLeft),
        AudioEffectKind::FillRight => ClipEffect::Channels(ChannelMap::FillRight),
        AudioEffectKind::SwapChannels => ClipEffect::Channels(ChannelMap::Swap),
        AudioEffectKind::Plugin { plugin } => {
            let plugin = project.audio_plugin(plugin)?;
            ClipEffect::Plugin(PluginEffect {
                path: plugin.path.clone().into(),
                plugin_id: plugin.plugin_id.clone(),
                params: plugin.param_values(),
            })
        }
    })
}

/// A clip's enabled audio effects in mix form, in stack order.
fn clip_effects(
    project: &Project,
    clip_id: prism_core::ClipId,
) -> (Vec<ClipEffect>, Vec<EffectAutomation>) {
    let mut effects = Vec::new();
    let mut automation = Vec::new();
    for (original, effect) in project
        .clip_audio_effects(clip_id)
        .iter()
        .enumerate()
        .filter(|(_, effect)| effect.enabled)
    {
        let Some(mixed) = mix_effect(project, effect.kind) else {
            continue;
        };
        let stage = effects.len();
        effects.push(mixed);
        for setting in 0..effect.kind.ranges().len() {
            let points: Vec<_> = project
                .clip_keyframes(clip_id)
                .iter()
                .filter_map(|key| {
                    let AnimatedProperty::Effect {
                        effect,
                        setting: parameter,
                    } = key.property
                    else {
                        return None;
                    };
                    (usize::from(effect) == original && usize::from(parameter) == setting).then(
                        || GainPoint {
                            frame: exact_frame(key.time),
                            value: key.value,
                            shape: shape(key.interpolation),
                        },
                    )
                })
                .collect();
            if !points.is_empty() {
                automation.push(EffectAutomation {
                    stage,
                    setting,
                    points,
                });
            }
        }
    }
    (effects, automation)
}
