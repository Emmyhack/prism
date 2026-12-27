//! The brief's section 2 alpha scenario, end to end on real media.
//!
//! A new project imports H.264 and H.265 video, an audio file and a still
//! image; builds several video and audio tracks; cuts, trims, ripple edits,
//! moves and duplicates clips; adds a transition and a title; transforms a
//! clip; adjusts audio and adds keyframes; plays; saves, closes and reopens;
//! undoes and redoes; exports 1080p H.264 with a mixed audio track that
//! matches the timeline; and automates part of the work with a recipe.

use prism_audio::{AudioAnalysis, measure_integrated_loudness};
use prism_commands::{
    AudioCommand, ClipEdge, ClipRef, Command, CommandEngine, LinkedClipId, UndoRecord,
};
use prism_core::{ClipId, LinkId, MediaAssetId, SequenceId, TitleId, TrackId, TransitionId};
use prism_export::{BasicMp4Exporter, SequenceMp4ExportRequest, render_sequence_audio};
use prism_media::{
    FfmpegReferenceDecoder, FfprobeInspector, MediaProcessControl, MixAudioRequest, StreamKind,
};
use prism_persistence::{load, save_atomic};
use prism_project::{
    AnimatedProperty, ClipTransform, KeyframeInterpolation, Project, RgbaColor, SequenceCanvas,
    Title, TitleAlignment, TitleFontWeight, TrackKind, TransitionAlignment, TransitionKind,
};
use prism_timeline::RationalTime;
use std::path::{Path, PathBuf};
use std::process::Command as ProcessCommand;
use std::sync::atomic::AtomicBool;
use std::time::{Duration, Instant};
use uuid::Uuid;

type TestResult<T = ()> = Result<T, Box<dyn std::error::Error>>;

fn s(seconds: i64) -> RationalTime {
    RationalTime::from_integer(seconds)
}

fn half(units: i64) -> TestResult<RationalTime> {
    Ok(RationalTime::new(units, 2)?)
}

struct Media {
    ffmpeg: PathBuf,
    ffprobe: PathBuf,
    directory: PathBuf,
}

impl Media {
    fn new() -> TestResult<Self> {
        let ffmpeg =
            PathBuf::from(std::env::var_os("PRISM_FFMPEG").ok_or("PRISM_FFMPEG is not set")?);
        let ffprobe =
            PathBuf::from(std::env::var_os("PRISM_FFPROBE").ok_or("PRISM_FFPROBE is not set")?);
        let directory = std::env::temp_dir().join(format!("prism-alpha-{}", Uuid::new_v4()));
        std::fs::create_dir_all(&directory)?;
        Ok(Self {
            ffmpeg,
            ffprobe,
            directory,
        })
    }

    fn generate(&self, name: &str, arguments: &[&str]) -> TestResult<PathBuf> {
        let path = self.directory.join(name);
        let output = ProcessCommand::new(&self.ffmpeg)
            .args(["-v", "error", "-y"])
            .args(arguments)
            .arg(&path)
            .output()?;
        if !output.status.success() {
            return Err(format!("{name}: {}", String::from_utf8_lossy(&output.stderr)).into());
        }
        Ok(path)
    }
}

impl Drop for Media {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.directory);
    }
}

/// Applies one user action as its own undoable transaction.
struct Session {
    project: Project,
    history: Vec<UndoRecord>,
}

impl Session {
    fn act(&mut self, label: &str, commands: Vec<Command>) -> TestResult {
        let outcome = CommandEngine::execute_transaction(&mut self.project, label, commands)
            .map_err(|error| format!("{label}: {error}"))?;
        self.history.push(outcome.undo);
        Ok(())
    }

    fn state(&self) -> String {
        format!("{:?}\n{:?}", self.project.sequences, self.project.audio())
    }
}

#[test]
#[ignore = "requires PRISM_FFMPEG (with libx264 and libx265), PRISM_FFPROBE, Node and the recipes"]
#[allow(clippy::too_many_lines)]
fn alpha_scenario_runs_end_to_end_on_real_media() -> TestResult {
    let media = Media::new()?;
    let h264 = media.generate(
        "interview.mp4",
        &[
            "-f",
            "lavfi",
            "-i",
            "testsrc2=size=1920x1080:rate=30:duration=4",
            "-f",
            "lavfi",
            "-i",
            "sine=frequency=440:sample_rate=48000:duration=4",
            "-c:v",
            "libx264",
            "-pix_fmt",
            "yuv420p",
            "-c:a",
            "aac",
            "-shortest",
        ],
    )?;
    let h265 = media.generate(
        "broll.mp4",
        &[
            "-f",
            "lavfi",
            "-i",
            "smptehdbars=size=1920x1080:rate=30:duration=4",
            "-f",
            "lavfi",
            "-i",
            "sine=frequency=660:sample_rate=48000:duration=4",
            "-c:v",
            "libx265",
            "-tag:v",
            "hvc1",
            "-pix_fmt",
            "yuv420p",
            "-c:a",
            "aac",
            "-shortest",
        ],
    )?;
    let music = media.generate(
        "music.wav",
        &[
            "-f",
            "lavfi",
            "-i",
            "sine=frequency=220:sample_rate=48000:duration=8",
        ],
    )?;
    let logo = media.generate(
        "logo.png",
        &[
            "-f",
            "lavfi",
            "-i",
            "color=c=orange:size=640x360:duration=1",
            "-frames:v",
            "1",
        ],
    )?;

    // Create the project and import everything.
    let sequence_id = SequenceId::new();
    let mut session = Session {
        project: Project::new("Alpha"),
        history: Vec::new(),
    };
    let ids = [
        MediaAssetId::new(),
        MediaAssetId::new(),
        MediaAssetId::new(),
        MediaAssetId::new(),
    ];
    let [interview, broll, song, image] = ids;
    let (v1, v2, a1, a2) = (
        TrackId::new(),
        TrackId::new(),
        TrackId::new(),
        TrackId::new(),
    );
    let mut setup = vec![Command::CreateSequence {
        id: sequence_id,
        name: "Alpha cut".to_owned(),
    }];
    for (id, path) in [
        (interview, &h264),
        (broll, &h265),
        (song, &music),
        (image, &logo),
    ] {
        setup.push(Command::ImportMedia {
            id,
            source_path: path.display().to_string(),
        });
    }
    for (id, kind) in [
        (v1, TrackKind::Video),
        (v2, TrackKind::Video),
        (a1, TrackKind::Audio),
        (a2, TrackKind::Audio),
    ] {
        setup.push(Command::CreateTrack {
            sequence_id,
            id,
            kind,
        });
    }
    session.act("Import and tracks", setup)?;
    session
        .project
        .set_sequence_canvas(sequence_id, SequenceCanvas::new(1920, 1080)?)?;

    // Lay out: interview 0-4 s and B-roll 4-8 s as linked A/V on V1/A1,
    // the logo on V2 at 1-3 s, music under everything on A2.
    let (iv, ia, bv, ba, logo_clip, song_clip) = (
        ClipId::new(),
        ClipId::new(),
        ClipId::new(),
        ClipId::new(),
        ClipId::new(),
        ClipId::new(),
    );
    let clip =
        |track_id, id, media_id, start: RationalTime, duration: RationalTime| Command::InsertClip {
            sequence_id,
            track_id,
            id,
            media_id,
            timeline_start: start,
            source_start: RationalTime::ZERO,
            source_duration: duration,
        };
    session.act(
        "Build timeline",
        vec![
            clip(v1, iv, interview, s(0), s(4)),
            clip(a1, ia, interview, s(0), s(4)),
            clip(v1, bv, broll, s(4), s(4)),
            clip(a1, ba, broll, s(4), s(4)),
            clip(v2, logo_clip, image, s(1), s(2)),
            clip(a2, song_clip, song, s(0), s(8)),
            Command::LinkClips {
                sequence_id,
                link_id: LinkId::new(),
                clip_ids: vec![iv, ia],
            },
            Command::LinkClips {
                sequence_id,
                link_id: LinkId::new(),
                clip_ids: vec![bv, ba],
            },
        ],
    )?;

    // Cut: split the interview pair at 2 s (both clips, regrouped by side).
    let (iv2, ia2) = (ClipId::new(), ClipId::new());
    session.act(
        "Cut",
        vec![Command::SplitClip {
            sequence_id,
            track_id: v1,
            clip_id: iv,
            right_clip_id: iv2,
            timeline_position: s(2),
            linked_ids: vec![LinkedClipId {
                clip_id: ia,
                new_clip_id: ia2,
            }],
            new_link_id: Some(LinkId::new()),
        }],
    )?;
    // Transition across the cut.
    session.act(
        "Dissolve",
        vec![Command::AddTransition {
            sequence_id,
            id: TransitionId::new(),
            outgoing_clip: iv,
            incoming_clip: iv2,
            duration: half(1)?,
            alignment: TransitionAlignment::Centered,
            kind: TransitionKind::Dissolve,
        }],
    )?;
    // Trim: B-roll loses its first half second (its audio follows the shared edge).
    session.act(
        "Trim",
        vec![Command::TrimClip {
            sequence_id,
            track_id: v1,
            clip_id: bv,
            timeline_start: half(9)?,
            source_start: half(1)?,
            source_duration: half(7)?,
        }],
    )?;
    // Move the B-roll pair back to close the gap.
    session.act(
        "Move",
        vec![Command::MoveClips {
            sequence_id,
            clips: vec![ClipRef {
                track_id: v1,
                clip_id: bv,
            }],
            delta: half(-1)?,
        }],
    )?;
    // Ripple edit: shorten the interview's second half by half a second; later material follows.
    session.act(
        "Ripple trim",
        vec![Command::RippleTrim {
            sequence_id,
            track_id: v1,
            clip_id: iv2,
            edge: ClipEdge::End,
            delta: half(-1)?,
        }],
    )?;
    // Duplicate the logo later on V2.
    let logo_copy = ClipId::new();
    session.act(
        "Duplicate",
        vec![Command::DuplicateClip {
            sequence_id,
            track_id: v2,
            clip_id: logo_clip,
            new_clip_id: logo_copy,
            timeline_start: s(5),
            linked_ids: Vec::new(),
            new_link_id: None,
        }],
    )?;
    // Title, transform, audio and keyframes.
    session.act(
        "Title",
        vec![Command::AddTitle {
            sequence_id,
            title: Title {
                id: TitleId::new(),
                text: "Alpha".to_owned(),
                font_family: "Inter".to_owned(),
                font_size: 96.0,
                font_weight: TitleFontWeight::Bold,
                alignment: TitleAlignment::Center,
                fill: RgbaColor {
                    red: 1.0,
                    green: 1.0,
                    blue: 1.0,
                    alpha: 1.0,
                },
                stroke: None,
                background: None,
                start: half(1)?,
                duration: s(2),
            },
        }],
    )?;
    session.act(
        "Transform",
        vec![Command::SetClipTransform {
            sequence_id,
            track_id: v2,
            clip_id: logo_clip,
            transform: ClipTransform {
                scale_x: 0.5,
                scale_y: 0.5,
                position_x: 600.0,
                position_y: -300.0,
                ..ClipTransform::default()
            },
        }],
    )?;
    session.act(
        "Audio",
        vec![
            Command::Audio(AudioCommand::SetTrackGain {
                sequence_id,
                track_id: a2,
                gain: 0.3,
            }),
            Command::Audio(AudioCommand::SetClipFades {
                sequence_id,
                track_id: a2,
                clip_id: song_clip,
                fade_in: half(1)?,
                fade_out: s(1),
            }),
        ],
    )?;
    session.act(
        "Keyframes",
        vec![
            Command::SetClipKeyframe {
                sequence_id,
                track_id: v2,
                clip_id: logo_clip,
                property: AnimatedProperty::Opacity,
                time: RationalTime::ZERO,
                value: 0.0,
                interpolation: KeyframeInterpolation::Linear,
            },
            Command::SetClipKeyframe {
                sequence_id,
                track_id: v2,
                clip_id: logo_clip,
                property: AnimatedProperty::Opacity,
                time: s(1),
                value: 1.0,
                interpolation: KeyframeInterpolation::Linear,
            },
        ],
    )?;
    let sequence = &session.project.sequences[&sequence_id];
    let v1_starts: Vec<RationalTime> = sequence.tracks[0]
        .clips
        .iter()
        .map(|clip| clip.timeline_start)
        .collect();
    assert_eq!(
        v1_starts,
        vec![s(0), s(2), half(7)?],
        "cut, ripple and move land exactly"
    );
    // The 8 s music bed starts before the ripple point, so it does not move.
    assert_eq!(sequence.duration()?, s(8));

    // Playback stays usable: the mix plays through a device with no underruns.
    let playback_ok = play_two_seconds(&session.project, sequence_id, &media)?;
    assert!(playback_ok, "playback clock advanced without underruns");

    // Save, close, reopen.
    let path = media.directory.join("alpha.prism");
    save_atomic(&session.project, &path)?;
    let edited = session.state();
    let reopened = load(&path)?;
    assert_eq!(
        format!("{:?}\n{:?}", reopened.sequences, reopened.audio()),
        edited
    );

    // Undo everything, then redo everything.
    let mut redo = Vec::new();
    while let Some(record) = session.history.pop() {
        redo.push(record.apply(&mut session.project)?);
    }
    assert!(
        session.project.sequences.is_empty(),
        "undo returns to an empty project"
    );
    while let Some(record) = redo.pop() {
        session.history.push(record.apply(&mut session.project)?);
    }
    assert_eq!(session.state(), edited, "redo restores every edit");

    // Export 1080p H.264 with the mixed audio.
    let output = media.directory.join("alpha.mp4");
    let report = BasicMp4Exporter::new(&media.ffmpeg, &media.ffprobe).export_sequence(
        &reopened,
        sequence_id,
        &SequenceMp4ExportRequest::from_preset(
            prism_export::ExportPreset::Youtube1080p,
            output.clone(),
        ),
    )?;
    assert!(report.has_video && report.has_audio);
    let metadata = FfprobeInspector::new(&media.ffprobe).inspect(&output)?;
    let video = metadata
        .streams
        .iter()
        .find_map(|stream| match &stream.kind {
            StreamKind::Video(video) => Some(video.clone()),
            _ => None,
        })
        .ok_or("no video stream")?;
    assert_eq!((video.width, video.height), (Some(1920), Some(1080)));
    // The still image holds for its whole clip. Late in the first clip
    // (after its opacity fade-in) the half-size logo covers canvas centre +
    // (600, -300) = (1560, 240); the duplicate was made before the transform,
    // so it fills the frame and that point is orange there too.
    let frame_decoder = FfmpegReferenceDecoder::new(&media.ffmpeg);
    for seconds in [RationalTime::new(13, 5)?, RationalTime::new(31, 5)?] {
        let frame = frame_decoder.decode_video_frame_rgba(&output, 0, seconds, 1920, 1080)?;
        let at = (240 * 1920 + 1560) * 4;
        let (red, green, blue) = (frame.rgba[at], frame.rgba[at + 1], frame.rgba[at + 2]);
        assert!(
            red > 220 && (130..=200).contains(&green) && blue < 60,
            "logo pixel at {seconds:?} is ({red}, {green}, {blue})"
        );
    }
    let exported_mix =
        render_sequence_audio(&media.ffmpeg, &media.ffprobe, &reopened, sequence_id)?;
    let frames = exported_mix.len() / 2;
    let decoded = FfmpegReferenceDecoder::new(&media.ffmpeg).decode_mix_audio_with_control(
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
    #[allow(clippy::cast_precision_loss)]
    let residual = {
        let n = decoded.len().min(exported_mix.len());
        let sum: f64 = (0..n)
            .map(|index| f64::from(decoded[index] - exported_mix[index]).powi(2))
            .sum();
        20.0 * ((sum / n as f64).sqrt()).log10()
    };
    let loudness =
        |samples: &[f32]| measure_integrated_loudness(samples, 48_000).map(|value| value.lufs);
    let lufs_delta = (loudness(&decoded)? - loudness(&exported_mix)?).abs();
    eprintln!(
        "alpha-scenario residual_dbfs={residual:.2} lufs_delta={lufs_delta:.3} peak={:.4} duration_frames={frames}",
        AudioAnalysis::analyze(&decoded).peak
    );
    assert!(
        residual < -35.0,
        "exported audio matches the timeline mix (residual {residual:.2} dBFS)"
    );
    assert!(lufs_delta < 0.2);

    // Automate part of it: the Vertical Conversion recipe on the saved project.
    let vertical = media.directory.join("alpha-vertical.mp4");
    run_recipe(
        &media,
        &path,
        "vertical-conversion",
        &serde_json::json!({ "output": vertical }),
    )?;
    let automated = load(&path)?;
    assert_eq!(
        automated.sequences.len(),
        2,
        "the recipe added a vertical sequence"
    );
    assert!(vertical.is_file());
    Ok(())
}

fn play_two_seconds(project: &Project, sequence_id: SequenceId, media: &Media) -> TestResult<bool> {
    use prism_audio_output::{PlaybackPlan, PlaybackSession, SessionConfig, SimulatedDevice};
    use prism_playback::{AudioSource, AudioSourceKey, FfmpegChunkDecoder, build_mix_plan};
    let mut sources = std::collections::BTreeMap::new();
    for (id, asset) in &project.media {
        let path = PathBuf::from(&asset.source_path);
        let Some(channels) = FfprobeInspector::new(&media.ffprobe)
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
        let fingerprint = prism_media::fingerprint(&path)?;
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
    let (plan, keys) = build_mix_plan(project, sequence_id, &sources)?;
    let by_key: std::collections::BTreeMap<_, _> = sources
        .values()
        .map(|source| (source.key.clone(), source.clone()))
        .collect();
    let plan = PlaybackPlan {
        track_keys: Vec::new(),
        plan,
        sources: keys
            .iter()
            .filter_map(|key| by_key.get(key).cloned())
            .collect(),
    };
    let decoder = FfmpegChunkDecoder::new(
        FfmpegReferenceDecoder::new(&media.ffmpeg),
        Duration::from_secs(30),
    );
    let (session, consumer) = PlaybackSession::start(0, plan, decoder, SessionConfig::default());
    let clock = session.clock();
    let device = {
        let clock = clock.clone();
        SimulatedDevice::start(consumer, 512, 960, move || clock.now_nanos())
    };
    session.play();
    let started = Instant::now();
    while clock.position_frames() < 96_000 && started.elapsed() < Duration::from_secs(10) {
        std::thread::sleep(Duration::from_millis(20));
    }
    drop(device);
    Ok(clock.position_frames() >= 96_000 && clock.underrun_frames() == 0)
}

fn run_recipe(
    media: &Media,
    project: &Path,
    recipe: &str,
    inputs: &serde_json::Value,
) -> TestResult {
    let manifest_path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join(format!("../../recipes/{recipe}/manifest.json"));
    let manifest: serde_json::Value = serde_json::from_slice(&std::fs::read(&manifest_path)?)?;
    let permissions = media.directory.join("permissions.json");
    std::fs::write(
        &permissions,
        serde_json::to_vec(&serde_json::json!({
            "requested": manifest["permissions"], "granted": manifest["permissions"],
        }))?,
    )?;
    let inputs_path = media.directory.join("inputs.json");
    std::fs::write(&inputs_path, serde_json::to_vec(inputs)?)?;
    let node = std::env::var_os("PRISM_NODE").map_or_else(|| PathBuf::from("node"), PathBuf::from);
    let result = ProcessCommand::new(env!("CARGO_BIN_EXE_prism-cli"))
        .args(["run-recipe", "--project"])
        .arg(project)
        .arg("--manifest")
        .arg(&manifest_path)
        .arg("--inputs")
        .arg(&inputs_path)
        .arg("--permissions")
        .arg(&permissions)
        .arg("--node")
        .arg(node)
        .env("PRISM_FFMPEG", &media.ffmpeg)
        .env("PRISM_FFPROBE", &media.ffprobe)
        .output()?;
    if !result.status.success() {
        return Err(format!("{recipe}: {}", String::from_utf8_lossy(&result.stderr)).into());
    }
    Ok(())
}
