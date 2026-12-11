//! Opt-in check of `export-sequence --loudness` through the CLI binary
//! (`docs/QUESTIONS.md`, "CLI export loudness"): a quiet tone exports at the
//! asked loudness and the command reports what it did; `measure-loudness`
//! reads the same measurement without exporting.

use prism_audio::measure_integrated_loudness;
use prism_commands::{Command, CommandEngine};
use prism_core::{ClipId, MediaAssetId, SequenceId, TrackId};
use prism_persistence::save_atomic;
use prism_project::{Project, SequenceCanvas, TrackKind};
use prism_timeline::RationalTime;
use std::{fs, path::Path, path::PathBuf, process::Command as Process};
use uuid::Uuid;

type TestResult<T = ()> = Result<T, Box<dyn std::error::Error>>;

/// Seconds of media and of timeline.
const SECONDS: i64 = 4;

/// Writes a grey clip with `FFmpeg`'s 1 kHz sine (1/8) at a fifth: a quiet
/// tone, about -38 LUFS once the centre pan law has applied.
fn make_fixture(ffmpeg: &Path, output: &Path) -> TestResult {
    let length = SECONDS.to_string();
    let status = Process::new(ffmpeg)
        .args(["-v", "error", "-y", "-f", "lavfi", "-i"])
        .arg(format!("color=c=gray:s=320x180:r=30:d={length}"))
        .args(["-f", "lavfi", "-i"])
        .arg(format!("sine=f=1000:d={length}:r=48000"))
        .arg("-filter_complex")
        .arg("[1]volume=0.2,aformat=channel_layouts=stereo[a]")
        .args([
            "-map",
            "0",
            "-map",
            "[a]",
            "-c:v",
            "mpeg4",
            "-c:a",
            "pcm_s16le",
        ])
        .arg(output)
        .status()?;
    if !status.success() {
        return Err("ffmpeg could not make the tone".into());
    }
    Ok(())
}

/// A sequence with the clip on a video and an audio track; returns the
/// project, sequence, audio track and audio clip.
fn project(fixture: &Path) -> TestResult<(Project, SequenceId, TrackId, ClipId)> {
    let mut project = Project::new("CLI loudness");
    let (media_id, sequence_id) = (MediaAssetId::new(), SequenceId::new());
    let (video, audio, clip_id) = (TrackId::new(), TrackId::new(), ClipId::new());
    let mut commands = vec![
        Command::ImportMedia {
            id: media_id,
            source_path: fixture.to_string_lossy().into_owned(),
        },
        Command::CreateSequence {
            id: sequence_id,
            name: "Main".to_owned(),
        },
    ];
    for (id, kind) in [(video, TrackKind::Video), (audio, TrackKind::Audio)] {
        commands.push(Command::CreateTrack {
            sequence_id,
            id,
            kind,
        });
    }
    for (track_id, id) in [(video, ClipId::new()), (audio, clip_id)] {
        commands.push(Command::InsertClip {
            sequence_id,
            track_id,
            id,
            media_id,
            timeline_start: RationalTime::ZERO,
            source_start: RationalTime::ZERO,
            source_duration: RationalTime::new(SECONDS, 1)?,
        });
    }
    CommandEngine::execute_transaction(&mut project, "Setup", commands)?;
    project.set_sequence_canvas(sequence_id, SequenceCanvas::new(1920, 1080)?)?;
    Ok((project, sequence_id, audio, clip_id))
}

#[test]
#[ignore = "requires PRISM_FFMPEG and PRISM_FFPROBE"]
fn export_sequence_normalises_to_the_asked_loudness() -> TestResult {
    let ffmpeg = PathBuf::from(std::env::var_os("PRISM_FFMPEG").ok_or("PRISM_FFMPEG is not set")?);
    let ffprobe =
        PathBuf::from(std::env::var_os("PRISM_FFPROBE").ok_or("PRISM_FFPROBE is not set")?);
    let directory = std::env::temp_dir().join(format!("prism-cli-loudness-{}", Uuid::new_v4()));
    fs::create_dir(&directory)?;
    let fixture = directory.join("tone.mov");
    make_fixture(&ffmpeg, &fixture)?;
    let (project, sequence_id, _, _) = project(&fixture)?;
    let project_path = directory.join("edit.prism");
    save_atomic(&project, &project_path)?;
    let output = directory.join("out.mp4");
    let result = Process::new(env!("CARGO_BIN_EXE_prism-cli"))
        .arg("export-sequence")
        .arg("--project")
        .arg(&project_path)
        .args(["--sequence", &sequence_id.as_uuid().to_string()])
        .args([
            "--preset",
            "youtube-1080p",
            "--loudness",
            "-20",
            "--true-peak",
            "-2",
            "--loudness-report",
        ])
        .arg("--output")
        .arg(&output)
        .arg("--ffmpeg")
        .arg(&ffmpeg)
        .arg("--ffprobe")
        .arg(&ffprobe)
        .output()?;
    let stdout = String::from_utf8_lossy(&result.stdout);
    assert!(
        result.status.success(),
        "{stdout}{}",
        String::from_utf8_lossy(&result.stderr)
    );
    assert!(stdout.contains("Loudness: measured"), "{stdout}");
    assert!(stdout.contains("to -20.0 LUFS"), "{stdout}");
    let report_path = directory.join("out.loudness.txt");
    assert!(
        stdout.contains(&format!("Loudness report: {}", report_path.display())),
        "{stdout}"
    );
    let report = fs::read_to_string(&report_path)?;
    assert!(
        report.contains("Target: -20.0 LUFS integrated, true-peak ceiling -2.0 dBTP\n"),
        "{report}"
    );
    let decoded = Process::new(&ffmpeg)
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
    let lufs = measure_integrated_loudness(&stereo, 48_000)?.lufs;
    assert!((lufs + 20.0).abs() < 0.3, "exported at {lufs} LUFS");
    // `measure-loudness` reads the same mix without exporting it.
    let measured = stdout
        .split("Loudness: measured ")
        .nth(1)
        .and_then(|rest| rest.split(" LUFS").next())
        .ok_or("no measurement")?;
    let result = Process::new(env!("CARGO_BIN_EXE_prism-cli"))
        .arg("measure-loudness")
        .arg("--project")
        .arg(&project_path)
        .args(["--sequence", &sequence_id.as_uuid().to_string()])
        .args(["--loudness", "-20", "--true-peak", "-2"])
        .arg("--ffmpeg")
        .arg(&ffmpeg)
        .arg("--ffprobe")
        .arg(&ffprobe)
        .output()?;
    let text = String::from_utf8_lossy(&result.stdout);
    assert!(result.status.success(), "{text}");
    assert!(
        text.starts_with(&format!("Loudness: {measured} LUFS integrated, true peak ")),
        "{text}"
    );
    assert!(
        text.contains("To reach -20.0 LUFS (ceiling -2.0 dBTP): gain +"),
        "{text}"
    );
    fs::remove_dir_all(&directory)?;
    Ok(())
}
