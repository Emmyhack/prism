//! Mix plan construction, audibility rules and the cached mix source.

use super::audio_buffers::{
    AudioChunkCache, AudioChunkKey, AudioSource, AudioSourceKey, CHUNK_FRAMES, plan_audio_chunks,
};
use super::mix_plan::{CachedMixSource, audible_tracks, build_mix_plan};
use prism_audio::{MixScratch, MixSource, StereoGainPan, render_mix};
use prism_core::{ClipId, MediaAssetId, SequenceId, TrackId};
use prism_project::{
    AnimatedProperty, Clip, ClipFades, ClipTransform, KeyframeInterpolation, MediaAsset, Project,
    PropertyKeyframe, Sequence, Track, TrackAudio, TrackKind,
};
use prism_timeline::RationalTime;
use std::collections::BTreeMap;
use std::path::PathBuf;

type TestResult<T = ()> = Result<T, Box<dyn std::error::Error>>;

fn t(value: i64, timescale: u32) -> TestResult<RationalTime> {
    Ok(RationalTime::new(value, timescale)?)
}

fn clip(
    media_id: MediaAssetId,
    start: RationalTime,
    source_start: RationalTime,
    duration: RationalTime,
) -> Clip {
    Clip {
        speed: prism_project::NORMAL_SPEED,
        id: ClipId::new(),
        media_id,
        timeline_start: start,
        source_start,
        source_duration: duration,
        transform: ClipTransform::default(),
    }
}

fn track(kind: TrackKind, clips: Vec<Clip>) -> Track {
    Track {
        id: TrackId::new(),
        kind,
        clips,
        locked: false,
        visible: true,
        muted: false,
    }
}

fn key(name: &str) -> AudioSourceKey {
    AudioSourceKey {
        sha256: name.repeat(64),
        byte_length: 10,
        audio_ordinal: 0,
        speed: prism_timeline::RationalTime::from_integer(1),
        maintain_pitch: true,
    }
}

/// Media `a` (online) and `b` (offline). Tracks:
/// 0 video (media a); 1 audio: two NTSC-frame-aligned clips of `a` that
/// touch at 1001/30000 s; 2 audio: a clip of `b`; 3 audio: a clip of `a`.
struct Fixture {
    project: Project,
    sequence_id: SequenceId,
    sources: BTreeMap<MediaAssetId, AudioSource>,
}

fn fixture() -> TestResult<Fixture> {
    let mut project = Project::new("Mix");
    let sequence_id = SequenceId::new();
    let (a, b) = (MediaAssetId::new(), MediaAssetId::new());
    for (id, name) in [(a, "a"), (b, "b")] {
        project.media.insert(
            id,
            MediaAsset {
                id,
                source_path: format!("/media/{name}.wav"),
                proxy_path: None,
                proxy_source_fingerprint: None,
            },
        );
    }
    let frame = t(1_001, 30_000)?;
    let one = RationalTime::from_integer(1);
    project.sequences.insert(
        sequence_id,
        Sequence {
            id: sequence_id,
            name: "Main".to_owned(),
            markers: Vec::new(),
            transitions: Vec::new(),
            titles: Vec::new(),
            tracks: vec![
                track(
                    TrackKind::Video,
                    vec![clip(a, RationalTime::ZERO, RationalTime::ZERO, one)],
                ),
                track(
                    TrackKind::Audio,
                    vec![
                        clip(a, RationalTime::ZERO, t(1, 2)?, frame),
                        clip(a, frame, RationalTime::from_integer(2), one),
                    ],
                ),
                track(
                    TrackKind::Audio,
                    vec![clip(b, RationalTime::ZERO, RationalTime::ZERO, one)],
                ),
                track(
                    TrackKind::Audio,
                    vec![clip(a, RationalTime::ZERO, RationalTime::ZERO, one)],
                ),
            ],
        },
    );
    let sources = BTreeMap::from([(
        a,
        AudioSource {
            path: PathBuf::from("/media/a.wav"),
            key: key("a"),
            channels: 2,
        },
    )]);
    Ok(Fixture {
        project,
        sequence_id,
        sources,
    })
}

fn track_ids(f: &Fixture) -> TestResult<Vec<TrackId>> {
    Ok(f.project
        .sequences
        .get(&f.sequence_id)
        .ok_or("missing sequence")?
        .tracks
        .iter()
        .map(|track| track.id)
        .collect())
}

fn audible(f: &Fixture) -> TestResult<Vec<usize>> {
    let ids = track_ids(f)?;
    let sequence = f
        .project
        .sequences
        .get(&f.sequence_id)
        .ok_or("missing sequence")?;
    Ok(audible_tracks(&f.project, sequence)
        .filter_map(|track| ids.iter().position(|id| *id == track.id))
        .collect())
}

fn solo(f: &mut Fixture, index: usize, solo: bool) -> TestResult {
    let id = track_ids(f)?[index];
    let controls = f.project.track_audio(id);
    f.project
        .set_track_audio(id, TrackAudio { solo, ..controls });
    Ok(())
}

fn mute(f: &mut Fixture, index: usize) -> TestResult {
    let id = track_ids(f)?[index];
    f.project
        .sequences
        .get_mut(&f.sequence_id)
        .ok_or("missing sequence")?
        .tracks
        .iter_mut()
        .find(|track| track.id == id)
        .ok_or("missing track")?
        .muted = true;
    Ok(())
}

#[test]
fn audibility_applies_mute_then_solo_to_audio_tracks_only() -> TestResult {
    let mut f = fixture()?;
    assert_eq!(audible(&f)?, vec![1, 2, 3]);
    mute(&mut f, 2)?;
    assert_eq!(audible(&f)?, vec![1, 3]);
    solo(&mut f, 3, true)?;
    assert_eq!(audible(&f)?, vec![3], "solo silences the other tracks");
    solo(&mut f, 2, true)?;
    assert_eq!(audible(&f)?, vec![3], "mute wins over solo");
    solo(&mut f, 3, false)?;
    assert!(
        audible(&f)?.is_empty(),
        "a muted solo still silences the rest"
    );

    // The read-ahead planner decodes only audible tracks.
    solo(&mut f, 2, false)?;
    solo(&mut f, 1, true)?;
    let plan = plan_audio_chunks(
        &f.project,
        f.sequence_id,
        RationalTime::ZERO,
        RationalTime::from_integer(5),
        &f.sources,
    )?;
    let indexes: Vec<u64> = plan.iter().map(|request| request.key.index).collect();
    assert_eq!(
        indexes,
        vec![0, 2],
        "track 3's chunk 0 is decoded only for track 1"
    );
    Ok(())
}

#[test]
fn ducking_maps_to_frames_and_solo_keeps_voice_tracks_as_silent_keys() -> TestResult {
    let mut f = fixture()?;
    let ids = track_ids(&f)?;
    let ducking = prism_project::Ducking {
        depth_db: 15.0,
        threshold_db: -35.0,
        fade_ms: 125.0,
    };
    let music = f.project.track_audio(ids[1]);
    f.project.set_track_audio(
        ids[1],
        TrackAudio {
            ducking: Some(ducking),
            ..music
        },
    );
    let voice = f.project.track_audio(ids[3]);
    f.project.set_track_audio(
        ids[3],
        TrackAudio {
            voice: true,
            gain: 0.5,
            ..voice
        },
    );
    let (plan, _) = build_mix_plan(&f.project, f.sequence_id, &f.sources)?;
    assert_eq!(
        plan.tracks[0].ducking,
        Some(prism_audio::MixDucking {
            depth_db: 15.0,
            threshold_db: -35.0,
            fade_frames: 6_000,
        })
    );
    assert!(plan.tracks[2].voice);
    solo(&mut f, 1, true)?;
    assert_eq!(audible(&f)?, vec![1, 3], "the voice still keys the duck");
    let (plan, _) = build_mix_plan(&f.project, f.sequence_id, &f.sources)?;
    assert_eq!(plan.tracks.len(), 2);
    assert!(plan.tracks[1].voice);
    assert!(plan.tracks[1].gain.abs() < f32::EPSILON, "but is not heard");
    mute(&mut f, 3)?;
    assert_eq!(audible(&f)?, vec![1], "a muted voice keys nothing");
    Ok(())
}

#[test]
fn plan_converts_clips_controls_fades_and_automation_to_frames() -> TestResult {
    let mut f = fixture()?;
    let ids = track_ids(&f)?;
    f.project.set_track_audio(
        ids[1],
        TrackAudio {
            gain: 0.5,
            pan: -0.5,
            solo: false,
            ..TrackAudio::default()
        },
    );
    f.project.set_master_gain(f.sequence_id, 2.0);
    let second = f.project.sequences[&f.sequence_id].tracks[1].clips[1].id;
    f.project.set_clip_fades(
        second,
        ClipFades {
            fade_in: t(1, 10)?,
            fade_out: t(1, 4)?,
        },
    );
    f.project.set_clip_keyframes(
        second,
        vec![PropertyKeyframe {
            property: AnimatedProperty::AudioGain,
            time: t(1, 7)?,
            value: 0.25,
            interpolation: KeyframeInterpolation::EaseOut,
        }],
    );
    let (plan, table) = build_mix_plan(&f.project, f.sequence_id, &f.sources)?;
    assert_eq!(
        table,
        vec![key("a")],
        "one shared source; offline media is skipped"
    );
    assert!((plan.master_gain - 2.0).abs() < f32::EPSILON);
    assert_eq!(
        plan.tracks.len(),
        3,
        "audio tracks 1, 2 (empty: offline) and 3"
    );
    assert!(plan.tracks[1].clips.is_empty());
    let first_track = &plan.tracks[0];
    assert_eq!((first_track.gain, first_track.pan), (0.5, -0.5));
    let [first, second] = first_track.clips.as_slice() else {
        return Err("expected two clips".into());
    };
    // 1001/30000 s is 1601.6 frames, rounded to 1602; the clips still touch.
    assert_eq!(
        (first.timeline_start, first.frames, first.source_start),
        (0, 1_602, 24_000)
    );
    assert_eq!(second.timeline_start, first.timeline_start + first.frames);
    assert_eq!(
        (second.source_start, second.fade_in, second.fade_out),
        (96_000, 4_800, 12_000)
    );
    assert_eq!(second.gain.len(), 1);
    assert!((second.gain[0].frame - 48_000.0 / 7.0).abs() < 1e-9);
    Ok(())
}

/// A source whose samples are all 1.0, to read gain directly from output.
struct Unity;

impl MixSource for Unity {
    fn read(&mut self, _source: usize, _start_frame: i64, out: &mut [f32]) -> usize {
        out.fill(1.0);
        out.len() / 2
    }
}

#[test]
fn rendered_gain_matches_project_keyframe_evaluation_per_sample() -> TestResult {
    let mut f = fixture()?;
    solo(&mut f, 3, true)?;
    let clip = f.project.sequences[&f.sequence_id].tracks[3].clips[0].clone();
    let keys = [
        (t(0, 1)?, 1.0, KeyframeInterpolation::EaseInOut),
        (t(1, 7)?, 0.2, KeyframeInterpolation::EaseIn),
        (t(1, 3)?, 1.5, KeyframeInterpolation::Hold),
        (t(1, 2)?, 0.6, KeyframeInterpolation::EaseOut),
        (t(3, 4)?, 1.0, KeyframeInterpolation::Linear),
    ];
    f.project.set_clip_keyframes(
        clip.id,
        keys.iter()
            .map(|(time, value, interpolation)| PropertyKeyframe {
                property: AnimatedProperty::AudioGain,
                time: *time,
                value: *value,
                interpolation: *interpolation,
            })
            .collect(),
    );
    let (plan, _) = build_mix_plan(&f.project, f.sequence_id, &f.sources)?;
    let mut out = vec![0.0; 48_000 * 2];
    render_mix(&plan, &mut Unity, 0, &mut out, &mut MixScratch::default())?;
    let center = StereoGainPan::new().channel_gains().0;
    let mut worst = 0.0_f32;
    for frame in (0..48_000).step_by(37) {
        let local = t(i64::try_from(frame)?, 48_000)?;
        let want = f
            .project
            .evaluate_clip_property(&clip, AnimatedProperty::AudioGain, local);
        worst = worst.max((out[frame * 2] / center - want).abs());
    }
    assert!(
        worst < 1e-5,
        "renderer gain differs from keyframes by {worst}"
    );
    Ok(())
}

#[test]
fn cached_source_reads_across_chunks_and_reports_gaps() {
    let mut cache = AudioChunkCache::new(1 << 24);
    #[allow(clippy::cast_precision_loss)]
    let chunk = |index: usize, frames: usize| -> Vec<f32> {
        (0..frames * 2)
            .map(|sample| (index * CHUNK_FRAMES + sample / 2) as f32)
            .collect()
    };
    cache.insert(
        AudioChunkKey {
            source: key("a"),
            index: 0,
        },
        chunk(0, CHUNK_FRAMES),
    );
    // Chunk 1 is a short end-of-stream chunk; chunk 2 does not exist.
    cache.insert(
        AudioChunkKey {
            source: key("a"),
            index: 1,
        },
        chunk(1, 10),
    );
    let keys = [key("a")];
    let mut source = CachedMixSource::new(&keys, &mut cache);
    let start = i64::try_from(CHUNK_FRAMES - 3).unwrap_or(0);
    let mut out = vec![-1.0; 20 * 2];
    assert_eq!(source.read(0, start, &mut out), 13);
    #[allow(clippy::cast_precision_loss)]
    let expected: Vec<f32> = (0..20)
        .flat_map(|index| {
            let frame = CHUNK_FRAMES - 3 + index;
            let value = if index < 13 { frame as f32 } else { 0.0 };
            [value, value]
        })
        .collect();
    assert_eq!(out, expected);
    let mut out = vec![-1.0; 4];
    assert_eq!(
        source.read(0, -2, &mut out),
        0,
        "frames before zero are silent"
    );
    assert_eq!(out, vec![0.0; 4]);
    assert_eq!(source.read(5, 0, &mut out), 0, "unknown source index");
    // Reading from inside a short chunk, past its end, is silence (#572:
    // this sliced past the chunk and panicked).
    let past = i64::try_from(CHUNK_FRAMES + 28).unwrap_or(0);
    let mut out = vec![-1.0; 8];
    assert_eq!(source.read(0, past, &mut out), 0);
    assert_eq!(out, vec![0.0; 8]);
}

#[test]
fn re_timed_clips_read_their_own_stretched_stream() -> TestResult {
    let mut f = fixture()?;
    let half = t(1, 2)?;
    // Track 3's clip of `a` (source 0-1 s) at half speed lasts 2 s.
    let tracks = &mut f
        .project
        .sequences
        .get_mut(&f.sequence_id)
        .ok_or("no sequence")?
        .tracks;
    tracks[3].clips[0].speed = half;
    tracks[3].clips[0].source_start = t(1, 4)?;
    let tape = tracks[3].clips[0].id;
    let (plan, keys) = build_mix_plan(&f.project, f.sequence_id, &f.sources)?;
    let stretched = &plan.tracks[2].clips[0];
    assert_eq!(keys[stretched.source].speed, half, "its own stream");
    assert!(keys[stretched.source].maintain_pitch);
    // Without Maintain Audio Pitch (#572) it is a stream of its own again.
    f.project.set_clip_maintain_pitch(tape, false);
    let (tape_plan, tape_keys) = build_mix_plan(&f.project, f.sequence_id, &f.sources)?;
    let tape_key = &tape_keys[tape_plan.tracks[2].clips[0].source];
    assert!(!tape_key.maintain_pitch);
    assert_eq!(tape_key.at_normal_speed(), key("a"));
    f.project.set_clip_maintain_pitch(tape, true);
    assert_eq!(keys[stretched.source].at_normal_speed(), key("a"));
    assert_eq!(
        stretched.frames,
        2 * 48_000,
        "1 s of source at 1/2 lasts 2 s"
    );
    assert_eq!(
        stretched.source_start, 24_000,
        "1/4 s of source is 1/2 s stretched"
    );
    // Prefetch asks for the same stretched chunks the renderer reads.
    let requests = plan_audio_chunks(
        &f.project,
        f.sequence_id,
        RationalTime::ZERO,
        RationalTime::from_integer(2),
        &f.sources,
    )?;
    assert!(
        requests
            .iter()
            .any(|request| request.key.source.speed == half && request.key.index == 0)
    );
    Ok(())
}

#[test]
fn plan_carries_each_clips_enabled_audio_effects_in_order() -> TestResult {
    use prism_audio::ClipEffect;
    use prism_project::{AudioEffect, AudioEffectKind};
    let mut f = fixture()?;
    let second = f.project.sequences[&f.sequence_id].tracks[1].clips[1].id;
    f.project.set_clip_audio_effects(
        second,
        vec![
            AudioEffect::new(AudioEffectKind::HighPass { cutoff_hz: 90.0 }),
            AudioEffect {
                enabled: false,
                kind: AudioEffectKind::Compressor {
                    threshold_db: -20.0,
                    ratio: 3.0,
                    makeup_db: 0.0,
                },
            },
            AudioEffect::new(AudioEffectKind::Equalizer {
                low_db: 2.0,
                mid_db: 0.0,
                high_db: -1.0,
            }),
        ],
    );
    f.project.set_clip_keyframes(
        second,
        vec![
            prism_project::PropertyKeyframe {
                property: AnimatedProperty::Effect {
                    effect: 1,
                    setting: 0,
                },
                time: RationalTime::ZERO,
                value: -30.0,
                interpolation: KeyframeInterpolation::Hold,
            },
            prism_project::PropertyKeyframe {
                property: AnimatedProperty::Effect {
                    effect: 2,
                    setting: 1,
                },
                time: RationalTime::ZERO,
                value: -12.0,
                interpolation: KeyframeInterpolation::Hold,
            },
        ],
    );
    let (plan, _) = build_mix_plan(&f.project, f.sequence_id, &f.sources)?;
    let effects: Vec<&Vec<ClipEffect>> = plan
        .tracks
        .iter()
        .flat_map(|track| &track.clips)
        .map(|clip| &clip.effects)
        .filter(|effects| !effects.is_empty())
        .collect();
    assert_eq!(
        effects,
        [&vec![
            ClipEffect::HighPass { cutoff_hz: 90.0 },
            ClipEffect::Equalizer {
                low_db: 2.0,
                mid_db: 0.0,
                high_db: -1.0,
            },
        ]],
        "the bypassed compressor is left out"
    );
    let automation = plan
        .tracks
        .iter()
        .flat_map(|track| &track.clips)
        .find(|clip| !clip.effect_automation.is_empty())
        .ok_or("missing effect automation")?;
    assert_eq!(automation.effect_automation.len(), 1);
    assert_eq!(automation.effect_automation[0].stage, 1);
    assert_eq!(automation.effect_automation[0].setting, 1);
    Ok(())
}

#[test]
fn crossfades_reach_into_both_handles_and_shift_the_incoming_clips_points() -> TestResult {
    let mut f = fixture()?;
    let (first, second) = {
        let clips = &f.project.sequences[&f.sequence_id].tracks[1].clips;
        (clips[0].id, clips[1].id)
    };
    f.project.set_clip_keyframes(
        second,
        vec![PropertyKeyframe {
            property: AnimatedProperty::AudioGain,
            time: t(1, 10)?,
            value: 0.5,
            interpolation: KeyframeInterpolation::Linear,
        }],
    );
    let (before, _) = build_mix_plan(&f.project, f.sequence_id, &f.sources)?;
    // 1/50 s centred on the cut: 480 frames each side at 48 kHz.
    f.project
        .sequences
        .get_mut(&f.sequence_id)
        .ok_or("missing sequence")?
        .transitions
        .push(prism_project::Transition {
            id: prism_core::TransitionId::new(),
            outgoing_clip: first,
            incoming_clip: second,
            duration: t(1, 50)?,
            alignment: prism_project::TransitionAlignment::Centered,
            kind: prism_project::TransitionKind::ConstantPower,
        });
    f.project.validate()?;
    let (plan, _) = build_mix_plan(&f.project, f.sequence_id, &f.sources)?;
    let (old, new) = (&before.tracks[0].clips, &plan.tracks[0].clips);
    let cross = Some(prism_audio::Crossfade {
        frames: 960,
        curve: prism_audio::CrossfadeCurve::ConstantPower,
    });
    assert_eq!(new[0].frames, old[0].frames + 480, "outgoing plays on");
    assert_eq!(new[0].crossfade_out, cross);
    assert_eq!(new[0].timeline_start, old[0].timeline_start);
    assert_eq!(new[1].timeline_start, old[1].timeline_start - 480);
    assert_eq!(new[1].source_start, old[1].source_start - 480);
    assert_eq!(new[1].frames, old[1].frames + 480, "incoming starts early");
    assert_eq!(new[1].crossfade_in, cross);
    assert!((new[1].gain[0].frame - old[1].gain[0].frame - 480.0).abs() < 1e-9);
    // Other tracks are unchanged.
    assert_eq!(plan.tracks[2], before.tracks[2]);
    Ok(())
}

#[test]
fn plugin_effects_join_the_plan_and_ones_without_an_entry_are_left_out() -> TestResult {
    use prism_audio::{ClipEffect, PluginEffect};
    use prism_core::AudioPluginId;
    use prism_project::{AudioEffect, AudioEffectKind, AudioPlugin, PluginParam};
    let mut f = fixture()?;
    let track = f.project.sequences[&f.sequence_id].tracks[1].id;
    let second = f.project.sequences[&f.sequence_id].tracks[1].clips[1].id;
    let (listed, insert) = (AudioPluginId::new(), AudioPluginId::new());
    let gain = |value| AudioPlugin {
        path: "/plugins/Gain.clap".to_owned(),
        plugin_id: "dev.prism.test-gain".to_owned(),
        name: "Gain".to_owned(),
        params: vec![PluginParam { id: 0, value }],
    };
    f.project.set_audio_plugin(listed, Some(gain(-6.0)));
    f.project.set_audio_plugin(insert, Some(gain(3.0)));
    f.project.set_clip_audio_effects(
        second,
        vec![
            AudioEffect::new(AudioEffectKind::Plugin { plugin: listed }),
            AudioEffect::new(AudioEffectKind::Plugin {
                plugin: AudioPluginId::new(),
            }),
            AudioEffect::new(AudioEffectKind::Equalizer {
                low_db: 0.0,
                mid_db: 0.0,
                high_db: 0.0,
            }),
        ],
    );
    f.project.set_clip_keyframes(
        second,
        vec![prism_project::PropertyKeyframe {
            property: AnimatedProperty::Effect {
                effect: 2,
                setting: 0,
            },
            time: RationalTime::ZERO,
            value: 4.0,
            interpolation: KeyframeInterpolation::Hold,
        }],
    );
    f.project.set_track_audio_effects(
        track,
        vec![AudioEffect::new(AudioEffectKind::Plugin { plugin: insert })],
    );
    let (plan, _) = build_mix_plan(&f.project, f.sequence_id, &f.sources)?;
    let plugin = |value| {
        ClipEffect::Plugin(PluginEffect {
            path: PathBuf::from("/plugins/Gain.clap"),
            plugin_id: "dev.prism.test-gain".to_owned(),
            params: vec![(0, value)],
        })
    };
    let clip = plan
        .tracks
        .iter()
        .flat_map(|track| &track.clips)
        .find(|clip| !clip.effects.is_empty())
        .ok_or("missing clip effects")?;
    assert_eq!(
        clip.effects,
        vec![
            plugin(-6.0),
            ClipEffect::Equalizer {
                low_db: 0.0,
                mid_db: 0.0,
                high_db: 0.0,
            },
        ]
    );
    // The equalizer's automation follows it to stage 1.
    assert_eq!(clip.effect_automation.len(), 1);
    assert_eq!(clip.effect_automation[0].stage, 1);
    let inserts: Vec<_> = plan
        .tracks
        .iter()
        .flat_map(|track| &track.effects)
        .collect();
    assert_eq!(inserts, [&plugin(3.0)]);
    Ok(())
}
