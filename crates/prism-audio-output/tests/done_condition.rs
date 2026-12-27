//! Task 8 done condition (contract item 11), against real `FFmpeg` decoding.
//!
//! (a) Three audio sources play together with video through a device; each
//!     source's tone burst lands on the exact expected timeline frame, and
//!     the audio master clock names that frame, and so the matching video
//!     frame, when the burst is audible.
//! (b) The playback mix is bit-identical to the samples export encodes, and
//!     the exported AAC matches them in loudness, peak and a null test.
//!
//! The device is stepped by hand at exact virtual times so every check is
//! exact; `tests/device.rs` covers real-time devices.

use prism_audio::{AudioAnalysis, measure_integrated_loudness};
use prism_audio_output::{OutputConsumer, PlaybackPlan, PlaybackSession, SessionConfig};
use prism_commands::{Command, CommandEngine};
use prism_core::{ClipId, MediaAssetId, SequenceId, TrackId};
use prism_export::{BasicMp4Exporter, SequenceMp4ExportRequest, render_sequence_audio};
use prism_media::{
    FfmpegReferenceDecoder, FfprobeInspector, MediaProcessControl, MixAudioRequest, StreamKind,
    fingerprint,
};
use prism_playback::{AudioSource, AudioSourceKey, FfmpegChunkDecoder, build_mix_plan};
use prism_project::{Project, SequenceCanvas, TrackKind};
use prism_timeline::RationalTime;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::time::{Duration, Instant};

type TestResult<T = ()> = Result<T, Box<dyn std::error::Error>>;

const RATE: i64 = 48_000;
const BLOCK: usize = 480;
const BLOCK_NANOS: u64 = 10_000_000;
const LATENCY: u64 = 960;
/// Frames faded in when playback starts.
const START_FADE: usize = 256;
/// Video frames per second used to map audio time to pictures.
const FPS: i64 = 30;

struct Tools {
    ffmpeg: PathBuf,
    ffprobe: PathBuf,
    directory: PathBuf,
}

impl Tools {
    fn new(name: &str) -> TestResult<Self> {
        let ffmpeg =
            PathBuf::from(std::env::var_os("PRISM_FFMPEG").ok_or("PRISM_FFMPEG is not set")?);
        let ffprobe =
            PathBuf::from(std::env::var_os("PRISM_FFPROBE").ok_or("PRISM_FFPROBE is not set")?);
        let directory =
            std::env::temp_dir().join(format!("prism-task8-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&directory)?;
        Ok(Self {
            ffmpeg,
            ffprobe,
            directory,
        })
    }

    /// Writes a three-second 48 kHz mono WAV whose samples follow `expression`
    /// (an `aevalsrc` expression in `n`).
    fn wav(&self, name: &str, expression: &str) -> TestResult<PathBuf> {
        let path = self.directory.join(name);
        let status = std::process::Command::new(&self.ffmpeg)
            .args(["-v", "error", "-y", "-f", "lavfi", "-i"])
            .arg(format!("aevalsrc='{expression}':s=48000:d=3"))
            .args(["-c:a", "pcm_f32le"])
            .arg(&path)
            .status()?;
        if !status.success() {
            return Err(format!("could not generate {name}").into());
        }
        Ok(path)
    }
}

impl Drop for Tools {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.directory);
    }
}

fn video_fixture() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/media/av-ntsc-48k.mp4")
}

/// A project with a one-second video clip and one audio track per
/// `(path, timeline start, source start)`, each clip three seconds long or
/// until its source ends.
fn project(clips: &[(PathBuf, RationalTime, RationalTime)]) -> TestResult<(Project, SequenceId)> {
    let mut project = Project::new("Task 8 done condition");
    let sequence_id = SequenceId::new();
    let video_media = MediaAssetId::new();
    let video_track = TrackId::new();
    let mut commands = vec![
        Command::CreateSequence {
            id: sequence_id,
            name: "Main".to_owned(),
        },
        Command::ImportMedia {
            id: video_media,
            source_path: video_fixture().display().to_string(),
        },
        Command::CreateTrack {
            sequence_id,
            id: video_track,
            kind: TrackKind::Video,
        },
        Command::InsertClip {
            sequence_id,
            track_id: video_track,
            id: ClipId::new(),
            media_id: video_media,
            timeline_start: RationalTime::ZERO,
            source_start: RationalTime::ZERO,
            source_duration: RationalTime::new(29_029, 30_000)?,
        },
    ];
    for (path, timeline_start, source_start) in clips {
        let (media_id, track_id) = (MediaAssetId::new(), TrackId::new());
        commands.push(Command::ImportMedia {
            id: media_id,
            source_path: path.display().to_string(),
        });
        commands.push(Command::CreateTrack {
            sequence_id,
            id: track_id,
            kind: TrackKind::Audio,
        });
        commands.push(Command::InsertClip {
            sequence_id,
            track_id,
            id: ClipId::new(),
            media_id,
            timeline_start: *timeline_start,
            source_start: *source_start,
            source_duration: RationalTime::from_integer(3).checked_sub(*source_start)?,
        });
    }
    CommandEngine::execute_transaction(&mut project, "Build", commands)?;
    project.set_sequence_canvas(sequence_id, SequenceCanvas::new(320, 180)?)?;
    Ok((project, sequence_id))
}

/// Resolves sources exactly as export does (content fingerprints).
fn sources(project: &Project, ffprobe: &Path) -> TestResult<BTreeMap<MediaAssetId, AudioSource>> {
    let inspector = FfprobeInspector::new(ffprobe);
    let mut sources = BTreeMap::new();
    for (id, media) in &project.media {
        let path = PathBuf::from(&media.source_path);
        let Some(channels) =
            inspector
                .inspect(&path)?
                .streams
                .iter()
                .find_map(|stream| match &stream.kind {
                    StreamKind::Audio(audio) => Some(audio.channels.unwrap_or(2)),
                    _ => None,
                })
        else {
            continue;
        };
        let fingerprint = fingerprint(&path)?;
        sources.insert(
            *id,
            AudioSource {
                path,
                key: AudioSourceKey {
                    sha256: fingerprint.sha256,
                    byte_length: fingerprint.byte_length,
                    audio_ordinal: 0,
                    speed: prism_timeline::RationalTime::from_integer(1),
                    maintain_pitch: true,
                },
                channels,
            },
        );
    }
    Ok(sources)
}

struct Playback {
    session: PlaybackSession,
    consumer: OutputConsumer,
    now: u64,
}

impl Playback {
    fn start(tools: &Tools, project: &Project, sequence_id: SequenceId) -> TestResult<Self> {
        let sources = sources(project, &tools.ffprobe)?;
        let (plan, keys) = build_mix_plan(project, sequence_id, &sources)?;
        let by_key: BTreeMap<_, _> = sources
            .values()
            .map(|source| (source.key.clone(), source.clone()))
            .collect();
        let plan = PlaybackPlan {
            track_keys: Vec::new(),
            plan,
            sources: keys
                .iter()
                .map(|key| by_key.get(key).cloned().ok_or("unknown source"))
                .collect::<Result<_, _>>()?,
        };
        let decoder = FfmpegChunkDecoder::new(
            FfmpegReferenceDecoder::new(&tools.ffmpeg),
            Duration::from_secs(30),
        );
        let (session, consumer) =
            PlaybackSession::start(0, plan, decoder, SessionConfig::default());
        session.play();
        Ok(Self {
            session,
            consumer,
            now: 0,
        })
    }

    /// One device callback at the current virtual time; returns its frames.
    fn step(&mut self) -> TestResult<Vec<f32>> {
        let deadline = Instant::now() + Duration::from_secs(30);
        while self.session.buffered_frames() < 2_048 {
            if Instant::now() > deadline {
                return Err("playback never buffered".into());
            }
            std::thread::sleep(Duration::from_millis(1));
        }
        let mut out = vec![0.0; BLOCK * 2];
        self.consumer.fill(&mut out, LATENCY, self.now);
        self.now += BLOCK_NANOS;
        Ok(out)
    }
}

/// Indexes where |left| first exceeds 0.1 after at least 1,000 quiet frames.
fn onsets(samples: &[f32]) -> Vec<usize> {
    let mut quiet = 1_000;
    let mut found = Vec::new();
    for (index, frame) in samples.chunks_exact(2).enumerate() {
        if frame[0].abs() > 0.1 {
            if quiet >= 1_000 {
                found.push(index);
            }
            quiet = 0;
        } else {
            quiet += 1;
        }
    }
    found
}

#[test]
#[ignore = "requires PRISM_FFMPEG, PRISM_FFPROBE and the generated media fixture"]
fn three_sources_play_in_sync_with_the_video_frame_clock() -> TestResult {
    let tools = Tools::new("sync")?;
    // Each source is silent except a 10 ms cosine burst starting at sample N.
    let burst = |n: i64| {
        format!(
            "if(gte(n,{n})*lt(n,{}),0.5*cos(2*PI*1000*(n-{n})/48000),0)",
            n + 480
        )
    };
    let a = tools.wav("a.wav", &burst(24_000))?;
    let b = tools.wav("b.wav", &burst(36_800))?;
    let c = tools.wav("c.wav", &burst(12_800))?;
    let (project, sequence_id) = project(&[
        (a, RationalTime::ZERO, RationalTime::ZERO),
        (b, RationalTime::from_integer(1), RationalTime::new(1, 2)?),
        (c, RationalTime::from_integer(2), RationalTime::ZERO),
    ])?;
    // Expected timeline frames: 0 + 24,000; 48,000 + (36,800 - 24,000);
    // 96,000 + 12,800. Each is a whole 30 fps video frame (1,600 samples).
    let expected = [24_000_i64, 60_800, 108_800];
    let mut playback = Playback::start(&tools, &project, sequence_id)?;
    let clock = playback.session.clock();
    let mut played = Vec::new();
    for block in 0..310_u64 {
        let at = playback.now;
        played.extend(playback.step()?);
        let first = i64::try_from(block)? * 480;
        assert_eq!(
            clock.position_frames_at(at),
            first - 960,
            "clock at block {block}"
        );
        for frame in expected {
            // The burst becomes audible during this callback's interval.
            let offset = frame + 960 - first;
            if (0..480).contains(&offset) {
                let nanos = u64::try_from((offset * 1_000_000_000 + RATE - 1) / RATE)?;
                let heard = clock.position_frames_at(at + nanos);
                assert_eq!(heard, frame, "clock when the burst at {frame} is audible");
                let video_frame = heard * FPS / RATE;
                assert_eq!(
                    video_frame * RATE,
                    frame * FPS,
                    "burst lands on a video frame"
                );
            }
        }
    }
    let found: Vec<i64> = onsets(&played)
        .into_iter()
        .map(|index| i64::try_from(index).unwrap_or(-1))
        .collect();
    assert_eq!(
        found, expected,
        "bursts play at their exact timeline frames"
    );
    Ok(())
}

#[test]
#[ignore = "requires PRISM_FFMPEG, PRISM_FFPROBE and the generated media fixture"]
#[allow(
    clippy::cast_precision_loss,
    clippy::cast_possible_truncation,
    clippy::too_many_lines
)]
fn playback_mix_matches_the_exported_mix() -> TestResult {
    let tools = Tools::new("export")?;
    let tone = |frequency: u32, level: f32| format!("{level}*sin(2*PI*{frequency}*n/48000)");
    let a = tools.wav("a.wav", &tone(220, 0.3))?;
    let b = tools.wav("b.wav", &format!("{}|{}", tone(330, 0.25), tone(440, 0.15)))?;
    let c = tools.wav("c.wav", &tone(523, 0.2))?;
    let (mut project, sequence_id) = project(&[
        (a, RationalTime::ZERO, RationalTime::ZERO),
        (b, RationalTime::new(1, 2)?, RationalTime::new(1, 4)?),
        (c, RationalTime::from_integer(1), RationalTime::ZERO),
    ])?;
    // Exercise the mix controls too.
    let tracks: Vec<TrackId> = project.sequences[&sequence_id]
        .tracks
        .iter()
        .filter(|track| track.kind == TrackKind::Audio)
        .map(|track| track.id)
        .collect();
    let first_clip = project.sequences[&sequence_id]
        .tracks
        .iter()
        .find(|track| track.id == tracks[0])
        .and_then(|track| track.clips.first())
        .map(|clip| clip.id)
        .ok_or("missing clip")?;
    CommandEngine::execute_transaction(
        &mut project,
        "Mix",
        vec![
            Command::Audio(prism_commands::AudioCommand::SetTrackPan {
                sequence_id,
                track_id: tracks[1],
                pan: -0.5,
            }),
            Command::Audio(prism_commands::AudioCommand::SetTrackEffects {
                sequence_id,
                track_id: tracks[1],
                stereo_width: 1.5,
                invert_polarity: true,
            }),
            Command::Audio(prism_commands::AudioCommand::SetTrackLimiter {
                sequence_id,
                track_id: tracks[1],
                ceiling_db: Some(-18.0),
            }),
            Command::Audio(prism_commands::AudioCommand::SetTrackGain {
                sequence_id,
                track_id: tracks[2],
                gain: 0.6,
            }),
            Command::Audio(prism_commands::AudioCommand::SetClipFades {
                sequence_id,
                track_id: tracks[0],
                clip_id: first_clip,
                fade_in: RationalTime::new(1, 10)?,
                fade_out: RationalTime::new(1, 2)?,
            }),
            Command::Audio(prism_commands::AudioCommand::SetMasterGain {
                sequence_id,
                gain: 0.9,
            }),
        ],
    )?;

    let exported = render_sequence_audio(&tools.ffmpeg, &tools.ffprobe, &project, sequence_id)?;
    let frames = exported.len() / 2;
    assert_eq!(frames, 4 * 48_000, "the sequence runs four seconds");

    let mut playback = Playback::start(&tools, &project, sequence_id)?;
    let mut played = Vec::new();
    while played.len() < exported.len() {
        played.extend(playback.step()?);
    }
    played.truncate(exported.len());
    let bits = |samples: &[f32]| {
        samples
            .iter()
            .map(|sample| sample.to_bits())
            .collect::<Vec<_>>()
    };
    assert_eq!(
        bits(&played[START_FADE * 2..]),
        bits(&exported[START_FADE * 2..]),
        "playback and export render the same samples"
    );

    // Encode, decode the AAC, and compare with the pre-encode mix.
    let output = tools.directory.join("mix.mp4");
    BasicMp4Exporter::new(&tools.ffmpeg, &tools.ffprobe).export_sequence(
        &project,
        sequence_id,
        &SequenceMp4ExportRequest {
            width: 320,
            height: 180,
            frame_rate: RationalTime::new(30, 1)?,
            video_bitrate_kbps: 500,
            audio_bitrate_kbps: 256,
            output: output.clone(),
        },
    )?;
    let decoded = FfmpegReferenceDecoder::new(&tools.ffmpeg).decode_mix_audio_with_control(
        MixAudioRequest {
            path: &output,
            audio_ordinal: 0,
            source_channels: 2,
            start_frame: 0,
            frames,
            preroll_frames: 0,
            speed: prism_timeline::RationalTime::from_integer(1),
            maintain_pitch: true,
        },
        MediaProcessControl {
            timeout: Duration::from_secs(60),
            cancelled: &AtomicBool::new(false),
        },
    )?;
    // Align any residual encoder delay, then null-test.
    let compare = |lag: usize| -> f64 {
        let n = decoded.len().min(exported.len().saturating_sub(lag * 2));
        let sum: f64 = (0..n)
            .map(|index| f64::from(decoded[index] - exported[index + lag * 2]).powi(2))
            .sum();
        (sum / n.max(1) as f64).sqrt()
    };
    let (lag, residual) = (0..2_048)
        .map(|lag| (lag, compare(lag)))
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .ok_or("no alignment")?;
    let residual_dbfs = 20.0 * residual.log10();
    let loudness =
        |samples: &[f32]| measure_integrated_loudness(samples, 48_000).map(|result| result.lufs);
    let (mix_lufs, aac_lufs) = (loudness(&exported)?, loudness(&decoded)?);
    let (mix_peak, aac_peak) = (
        AudioAnalysis::analyze(&exported).peak,
        AudioAnalysis::analyze(&decoded).peak,
    );
    let peak_db = 20.0 * f64::from(aac_peak / mix_peak).log10();
    eprintln!(
        "task8-export lag={lag} residual_dbfs={residual_dbfs:.2} mix_lufs={mix_lufs:.3} \
         aac_lufs={aac_lufs:.3} mix_peak={mix_peak:.6} aac_peak={aac_peak:.6} peak_db={peak_db:.3}"
    );
    assert!(
        (mix_lufs - aac_lufs).abs() <= 0.1,
        "loudness differs by more than 0.1 LU"
    );
    assert!(peak_db.abs() <= 0.5, "peak differs by {peak_db:.3} dB");
    assert!(
        residual_dbfs < -40.0,
        "null-test residual is {residual_dbfs:.2} dBFS"
    );
    Ok(())
}
