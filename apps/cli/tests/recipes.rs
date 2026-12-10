//! Task 9 first-party recipes, run end to end on real media through the CLI.

use prism_commands::{AudioCommand, Command, CommandEngine};
use prism_core::{ClipId, LinkId, MarkerId, MediaAssetId, SequenceId, TitleId, TrackId};
use prism_media::{FfprobeInspector, StreamKind};
use prism_persistence::{load, save_atomic};
use prism_project::{
    Project, RgbaColor, SequenceCanvas, Title, TitleAlignment, TitleFontWeight, TrackKind,
};
use prism_timeline::RationalTime;
use std::{fs, path::Path, path::PathBuf, process::Command as ProcessCommand};
use uuid::Uuid;

type TestResult<T = ()> = Result<T, Box<dyn std::error::Error>>;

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
            std::env::temp_dir().join(format!("prism-recipe-{name}-{}", Uuid::new_v4()));
        fs::create_dir_all(&directory)?;
        Ok(Self {
            ffmpeg,
            ffprobe,
            directory,
        })
    }

    /// Runs `recipe` with `inputs`, granting exactly what its manifest asks.
    fn run(
        &self,
        recipe: &str,
        project: &Path,
        inputs: &serde_json::Value,
        runtime: (&str, &Path),
    ) -> TestResult<String> {
        let manifest_path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join(format!("../../recipes/{recipe}/manifest.json"));
        let manifest: serde_json::Value = serde_json::from_slice(&fs::read(&manifest_path)?)?;
        let permissions = self.directory.join(format!("{recipe}-permissions.json"));
        fs::write(
            &permissions,
            serde_json::to_vec(&serde_json::json!({
                "requested": manifest["permissions"], "granted": manifest["permissions"],
            }))?,
        )?;
        let inputs_path = self.directory.join(format!("{recipe}-inputs.json"));
        fs::write(&inputs_path, serde_json::to_vec(inputs)?)?;
        let result = ProcessCommand::new(env!("CARGO_BIN_EXE_prism-cli"))
            .args(["run-recipe", "--project"])
            .arg(project)
            .arg("--manifest")
            .arg(&manifest_path)
            .arg("--inputs")
            .arg(&inputs_path)
            .arg("--permissions")
            .arg(&permissions)
            .arg(runtime.0)
            .arg(runtime.1)
            .env("PRISM_FFMPEG", &self.ffmpeg)
            .env("PRISM_FFPROBE", &self.ffprobe)
            .output()?;
        if !result.status.success() {
            return Err(format!(
                "{recipe} failed: {}{}",
                String::from_utf8_lossy(&result.stdout),
                String::from_utf8_lossy(&result.stderr)
            )
            .into());
        }
        Ok(String::from_utf8_lossy(&result.stdout).into_owned())
    }

    /// Output video width, height and whether it has audio.
    fn output_shape(&self, path: &Path) -> TestResult<(u32, u32, bool)> {
        let metadata = FfprobeInspector::new(&self.ffprobe).inspect(path)?;
        let (mut width, mut height, mut audio) = (0, 0, false);
        for stream in &metadata.streams {
            match &stream.kind {
                StreamKind::Video(video) => {
                    width = video.width.unwrap_or(0);
                    height = video.height.unwrap_or(0);
                }
                StreamKind::Audio(_) => audio = true,
                StreamKind::Other { .. } => {}
            }
        }
        Ok((width, height, audio))
    }
}

impl Drop for Tools {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.directory);
    }
}

fn runtime(name: &str) -> TestResult<PathBuf> {
    let variable = match name {
        "python" => "PRISM_PYTHON",
        _ => "PRISM_NODE",
    };
    Ok(std::env::var_os(variable)
        .map(PathBuf::from)
        .or_else(|| (name == "node").then(|| PathBuf::from("node")))
        .ok_or(format!("{variable} is not set"))?)
}

fn fixture() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/media/av-ntsc-48k.mp4")
}

/// A 16:9 sequence: the fixture as a linked A/V pair, a marker, a title,
/// track gain and an audio fade.
fn landscape_project(path: &Path) -> TestResult<SequenceId> {
    let mut project = Project::new("Recipes");
    let (sequence_id, media_id) = (SequenceId::new(), MediaAssetId::new());
    let (video, audio) = (TrackId::new(), TrackId::new());
    let (video_clip, audio_clip) = (ClipId::new(), ClipId::new());
    let mut commands = vec![
        Command::CreateSequence {
            id: sequence_id,
            name: "Landscape".to_owned(),
        },
        Command::ImportMedia {
            id: media_id,
            source_path: fixture().display().to_string(),
        },
        Command::CreateTrack {
            sequence_id,
            id: video,
            kind: TrackKind::Video,
        },
        Command::CreateTrack {
            sequence_id,
            id: audio,
            kind: TrackKind::Audio,
        },
    ];
    for (track_id, id) in [(video, video_clip), (audio, audio_clip)] {
        commands.push(Command::InsertClip {
            sequence_id,
            track_id,
            id,
            media_id,
            timeline_start: RationalTime::ZERO,
            source_start: RationalTime::ZERO,
            source_duration: RationalTime::new(9, 10)?,
        });
    }
    commands.extend([
        Command::LinkClips {
            sequence_id,
            link_id: LinkId::new(),
            clip_ids: vec![video_clip, audio_clip],
        },
        Command::AddMarker {
            sequence_id,
            id: MarkerId::new(),
            time: RationalTime::new(1, 2)?,
            label: "Hook".to_owned(),
        },
        Command::AddTitle {
            sequence_id,
            title: Title {
                id: TitleId::new(),
                text: "Prism".to_owned(),
                font_family: "Helvetica".to_owned(),
                font_size: 48.0,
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
                start: RationalTime::ZERO,
                duration: RationalTime::new(1, 2)?,
            },
        },
        Command::Audio(AudioCommand::SetTrackGain {
            sequence_id,
            track_id: audio,
            gain: 0.8,
        }),
        Command::Audio(AudioCommand::SetClipFades {
            sequence_id,
            track_id: audio,
            clip_id: audio_clip,
            fade_in: RationalTime::new(1, 10)?,
            fade_out: RationalTime::ZERO,
        }),
    ]);
    CommandEngine::execute_transaction(&mut project, "Landscape", commands)?;
    project.set_sequence_canvas(sequence_id, SequenceCanvas::new(1920, 1080)?)?;
    project.set_sequence_frame_rate(sequence_id, RationalTime::from_integer(24))?;
    save_atomic(&project, path)?;
    Ok(sequence_id)
}

#[test]
#[ignore = "requires PRISM_FFMPEG, PRISM_FFPROBE, Node 23.6+ (PRISM_NODE or PATH) and the media fixture"]
fn vertical_conversion_builds_and_exports_a_covering_vertical_copy() -> TestResult {
    let tools = Tools::new("vertical")?;
    let project_path = tools.directory.join("project.prism");
    let source_id = landscape_project(&project_path)?;
    let output = tools.directory.join("vertical.mp4");
    tools.run(
        "vertical-conversion",
        &project_path,
        &serde_json::json!({ "output": output, "focus": 0.5 }),
        ("--node", &runtime("node")?),
    )?;
    let project = load(&project_path)?;
    assert_eq!(project.sequences.len(), 2);
    let (vertical_id, vertical) = project
        .sequences
        .iter()
        .find(|(id, _)| **id != source_id)
        .ok_or("missing vertical sequence")?;
    assert_eq!(vertical.name, "Landscape · Vertical");
    let canvas = project
        .sequence_canvas(*vertical_id)
        .ok_or("missing canvas")?;
    assert_eq!((canvas.width, canvas.height), (1080, 1920));
    assert_eq!(
        project.sequence_frame_rate(*vertical_id),
        Some(RationalTime::from_integer(24))
    );
    let video = &vertical.tracks[0].clips[0];
    // 320x180 fits as 1080x607.5 and must grow by 1920/607.5 to cover.
    let cover = 1920.0 / 607.5;
    assert!(
        (video.transform.scale_x - cover).abs() < 1e-4,
        "{}",
        video.transform.scale_x
    );
    let overflow = 1080.0 * cover - 1080.0;
    assert!((video.transform.position_x + 0.5 * overflow / 2.0).abs() < 1e-2);
    let audio_track = vertical.tracks[1].id;
    assert!((project.track_audio(audio_track).gain - 0.8).abs() < 1e-6);
    assert_eq!(
        project.clip_fades(vertical.tracks[1].clips[0].id).fade_in,
        RationalTime::new(1, 10)?
    );
    assert_eq!(vertical.markers.len(), 1);
    assert_eq!(vertical.titles.len(), 1);
    assert_eq!(
        project.link_of_clip(video.id).map(|link| link.clips.len()),
        Some(2)
    );
    assert_eq!(tools.output_shape(&output)?, (1080, 1920, true));
    Ok(())
}

#[test]
#[ignore = "requires PRISM_FFMPEG, PRISM_FFPROBE, Node (PRISM_NODE or PATH) and the media fixture"]
fn youtube_starter_assembles_titles_chapters_and_exports() -> TestResult {
    let tools = Tools::new("youtube")?;
    let media = tools.directory.join("media");
    fs::create_dir_all(&media)?;
    for name in ["intro.mp4", "main.mp4", "outro.mp4"] {
        fs::copy(fixture(), media.join(name))?;
    }
    let project_path = tools.directory.join("project.prism");
    let output = tools.directory.join("youtube.mp4");
    tools.run(
        "youtube-starter",
        &project_path,
        &serde_json::json!({
            "intro": media.join("intro.mp4"), "main": media.join("main.mp4"),
            "outro": media.join("outro.mp4"), "title": "Welcome to Prism",
            "chapters": "Start@0|Deep dive@0.5", "fadeSeconds": 0.25, "output": output,
        }),
        ("--node", &runtime("node")?),
    )?;
    let project = load(&project_path)?;
    let (sequence_id, sequence) = project.sequences.iter().next().ok_or("missing sequence")?;
    assert_eq!(sequence.name, "YouTube Starter");
    assert_eq!(
        project
            .sequence_canvas(*sequence_id)
            .map(|canvas| (canvas.width, canvas.height)),
        Some((1920, 1080))
    );
    let [video, audio] = &sequence.tracks[..] else {
        return Err("expected one video and one audio track".into());
    };
    assert_eq!((video.clips.len(), audio.clips.len()), (3, 3));
    assert_eq!(
        project.clip_links().count(),
        3,
        "each part is a linked A/V pair"
    );
    // The main part starts where the intro ends.
    let main_start = video.clips[1].timeline_start;
    let times: Vec<RationalTime> = sequence.markers.iter().map(|marker| marker.time).collect();
    assert_eq!(
        times,
        vec![
            main_start,
            main_start.checked_add(RationalTime::new(1, 2)?)?
        ]
    );
    assert_eq!(sequence.titles.len(), 1);
    assert_eq!(sequence.titles[0].text, "Welcome to Prism");
    let quarter = RationalTime::new(1, 4)?;
    assert_eq!(project.clip_fades(audio.clips[0].id).fade_in, quarter);
    assert_eq!(project.clip_fades(audio.clips[2].id).fade_out, quarter);
    assert_eq!(tools.output_shape(&output)?, (1920, 1080, true));
    Ok(())
}

impl Tools {
    fn generate(&self, name: &str, arguments: &[&str]) -> TestResult<PathBuf> {
        let path = self.directory.join(name);
        let status = ProcessCommand::new(&self.ffmpeg)
            .args(["-v", "error", "-y"])
            .args(arguments)
            .arg(&path)
            .status()?;
        if !status.success() {
            return Err(format!("could not generate {name}").into());
        }
        Ok(path)
    }
}

/// Six seconds of picture and two speakers sharing a silence from 2.2 to
/// 4.5 s, saved as a project; returns its path, sequence and tracks.
fn podcast_episode(tools: &Tools) -> TestResult<(PathBuf, SequenceId, Vec<TrackId>)> {
    let video = tools.generate(
        "video.mp4",
        &[
            "-f",
            "lavfi",
            "-i",
            "testsrc=size=320x180:rate=30:duration=6",
            "-pix_fmt",
            "yuv420p",
        ],
    )?;
    // Speaker A talks 0-2 s and 4.5-6 s; speaker B (quieter) talks 1-2.2 s.
    let speaker_a = tools.generate(
        "a.wav",
        &[
            "-f",
            "lavfi",
            "-i",
            "aevalsrc='if(lt(t,2)+gte(t,4.5),0.25*sin(2*PI*220*t),0)':s=48000:d=6",
        ],
    )?;
    let speaker_b = tools.generate(
        "b.wav",
        &[
            "-f",
            "lavfi",
            "-i",
            "aevalsrc='if(gte(t,1)*lt(t,2.2),0.08*sin(2*PI*330*t),0)':s=48000:d=6",
        ],
    )?;
    let mut project = Project::new("Podcast");
    let sequence_id = SequenceId::new();
    let mut commands = vec![Command::CreateSequence {
        id: sequence_id,
        name: "Episode".to_owned(),
    }];
    let mut tracks = Vec::new();
    for (path, kind) in [
        (&video, TrackKind::Video),
        (&speaker_a, TrackKind::Audio),
        (&speaker_b, TrackKind::Audio),
    ] {
        let (media_id, track_id) = (MediaAssetId::new(), TrackId::new());
        tracks.push(track_id);
        commands.extend([
            Command::ImportMedia {
                id: media_id,
                source_path: path.display().to_string(),
            },
            Command::CreateTrack {
                sequence_id,
                id: track_id,
                kind,
            },
            Command::InsertClip {
                sequence_id,
                track_id,
                id: ClipId::new(),
                media_id,
                timeline_start: RationalTime::ZERO,
                source_start: RationalTime::ZERO,
                source_duration: RationalTime::from_integer(6),
            },
        ]);
    }
    CommandEngine::execute_transaction(&mut project, "Episode", commands)?;
    project.set_sequence_canvas(sequence_id, SequenceCanvas::new(1920, 1080)?)?;
    let project_path = tools.directory.join("episode.prism");
    save_atomic(&project, &project_path)?;
    Ok((project_path, sequence_id, tracks))
}

#[test]
#[ignore = "requires PRISM_FFMPEG, PRISM_FFPROBE, PRISM_PYTHON"]
fn podcast_cleanup_removes_shared_silence_fades_cuts_and_levels_speakers() -> TestResult {
    let tools = Tools::new("podcast")?;
    let (project_path, sequence_id, tracks) = podcast_episode(&tools)?;
    let output = tools.directory.join("episode.mp4");
    tools.run(
        "podcast-cleanup",
        &project_path,
        &serde_json::json!({ "output": output }),
        ("--python", &runtime("python")?),
    )?;
    let cleaned = load(&project_path)?;
    let sequence = cleaned
        .sequences
        .get(&sequence_id)
        .ok_or("missing sequence")?;
    // The shared silence 2.2-4.5 s, less 0.2 s padding each side, is gone.
    let removed = 6.0 - sequence.duration()?.as_seconds_f64();
    assert!((1.85..=1.95).contains(&removed), "removed {removed} s");
    for track in &sequence.tracks {
        assert_eq!(track.clips.len(), 2, "every track is cut once");
        let gap = track.clips[1].timeline_start.checked_sub(
            track.clips[0]
                .timeline_start
                .checked_add(track.clips[0].source_duration)?,
        )?;
        assert_eq!(gap, RationalTime::ZERO, "the gap is closed");
    }
    // The cut is on a 30 fps frame boundary and both sides of it fade.
    let cut = sequence.tracks[0].clips[1].timeline_start;
    let frames = cut.to_ticks(30, prism_timeline::RoundingMode::Floor)?;
    assert_eq!(RationalTime::new(frames, 30)?, cut, "the cut is on a frame");
    for track in &sequence.tracks[1..] {
        let fade = RationalTime::new(1, 50)?;
        assert_eq!(cleaned.clip_fades(track.clips[0].id).fade_out, fade);
        assert_eq!(cleaned.clip_fades(track.clips[1].id).fade_in, fade);
    }
    // Speaker B is about 10 dB quieter, so it gets about 3x speaker A's gain.
    let (gain_a, gain_b) = (
        cleaned.track_audio(tracks[1]).gain,
        cleaned.track_audio(tracks[2]).gain,
    );
    let ratio = gain_b / gain_a;
    assert!((2.8..=3.5).contains(&ratio), "gain ratio {ratio}");
    let (width, height, audio) = tools.output_shape(&output)?;
    assert_eq!((width, height, audio), (1920, 1080, true));
    Ok(())
}

#[test]
#[ignore = "requires PRISM_FFMPEG, PRISM_FFPROBE, PRISM_PYTHON"]
fn podcast_cleanup_can_export_at_its_loudness_target() -> TestResult {
    let tools = Tools::new("podcast-loudness")?;
    let (project_path, _, _) = podcast_episode(&tools)?;
    let output = tools.directory.join("episode.mp4");
    tools.run(
        "podcast-cleanup",
        &project_path,
        &serde_json::json!({
            "output": output, "targetLufs": -20, "normaliseExport": true,
            "loudnessReport": true, "limitPeaks": true,
        }),
        ("--python", &runtime("python")?),
    )?;
    let decoded = ProcessCommand::new(&tools.ffmpeg)
        .args(["-v", "error", "-nostdin", "-i"])
        .arg(&output)
        .args([
            "-map", "0:a:0", "-f", "f32le", "-ac", "2", "-ar", "48000", "-",
        ])
        .output()?;
    let stereo: Vec<f32> = decoded
        .stdout
        .chunks_exact(4)
        .map(|word| f32::from_le_bytes([word[0], word[1], word[2], word[3]]))
        .collect();
    let lufs = prism_audio::measure_integrated_loudness(&stereo, 48_000)?.lufs;
    assert!((lufs + 20.0).abs() < 0.5, "exported at {lufs} LUFS");
    let report = std::fs::read_to_string(tools.directory.join("episode.loudness.txt"))?;
    assert!(report.contains("File: episode.mp4\n"), "{report}");
    assert!(
        report.contains("Target: -20.0 LUFS integrated, true-peak ceiling -1.0 dBTP\n"),
        "{report}"
    );
    Ok(())
}

#[test]
#[ignore = "requires PRISM_FFMPEG, PRISM_FFPROBE, Node 23.6+ (PRISM_NODE or PATH) and the media fixture"]
fn social_export_pack_exports_three_shapes_in_one_run() -> TestResult {
    let tools = Tools::new("social")?;
    let project_path = tools.directory.join("project.prism");
    let source_id = landscape_project(&project_path)?;
    let prefix = tools.directory.join("episode");
    let stdout = tools.run(
        "social-export-pack",
        &project_path,
        &serde_json::json!({ "outputPrefix": prefix }),
        ("--node", &runtime("node")?),
    )?;
    assert_eq!(stdout.matches("Exported ").count(), 3, "{stdout}");
    let project = load(&project_path)?;
    // The 1920x1080 source exports as it is; vertical and square are new copies.
    assert_eq!(project.sequences.len(), 3);
    let mut canvases: Vec<(u32, u32)> = project
        .sequences
        .keys()
        .filter(|id| **id != source_id)
        .filter_map(|id| project.sequence_canvas(*id))
        .map(|canvas| (canvas.width, canvas.height))
        .collect();
    canvases.sort_unstable();
    assert_eq!(canvases, vec![(1080, 1080), (1080, 1920)]);
    for (name, shape) in [
        ("youtube", (1920, 1080)),
        ("vertical", (1080, 1920)),
        ("square", (1080, 1080)),
    ] {
        let output = tools.directory.join(format!("episode-{name}.mp4"));
        assert_eq!(
            tools.output_shape(&output)?,
            (shape.0, shape.1, true),
            "{name}"
        );
    }
    Ok(())
}
