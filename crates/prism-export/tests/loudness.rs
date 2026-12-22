//! Opt-in check that loudness normalisation reaches exported audio
//! (`docs/QUESTIONS.md`, "Loudness matching"): a quiet tone exports at the
//! target loudness, and a target the peak ceiling cannot allow stops at the
//! ceiling.

use prism_audio::{TruePeak, measure_integrated_loudness};
use prism_commands::{Command, CommandEngine};
use prism_core::{ClipId, MediaAssetId, SequenceId, TrackId};
use prism_export::{
    BasicMp4Exporter, LoudnessTarget, SequenceExport, SequenceExportOptions,
    SequenceMp4ExportRequest, measure_sequence_loudness,
};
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
    make_fixture_with(ffmpeg, output, "volume=0.2")
}

/// The tone through `filter` (before the stereo upmix).
fn make_fixture_with(ffmpeg: &Path, output: &Path, filter: &str) -> TestResult {
    let length = SECONDS.to_string();
    let status = Process::new(ffmpeg)
        .args(["-v", "error", "-y", "-f", "lavfi", "-i"])
        .arg(format!("color=c=gray:s=320x180:r=30:d={length}"))
        .args(["-f", "lavfi", "-i"])
        .arg(format!("sine=f=1000:d={length}:r=48000"))
        .arg("-filter_complex")
        .arg(format!("[1]{filter},aformat=channel_layouts=stereo[a]"))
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
    let mut project = Project::new("Loudness");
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
    project.set_sequence_canvas(sequence_id, SequenceCanvas::new(320, 180)?)?;
    Ok((project, sequence_id, audio, clip_id))
}

/// Exports with `target` and returns the export and the output's loudness
/// and sample peak in dBFS.
fn export(
    tools: (&PathBuf, &PathBuf),
    project: &Project,
    sequence_id: SequenceId,
    target: LoudnessTarget,
    output: &Path,
) -> TestResult<(SequenceExport, f64, f32)> {
    export_with(tools, project, sequence_id, (target, false), output)
}

/// [`export`] with the limiter on or off.
fn export_with(
    tools: (&PathBuf, &PathBuf),
    project: &Project,
    sequence_id: SequenceId,
    (target, limiter): (LoudnessTarget, bool),
    output: &Path,
) -> TestResult<(SequenceExport, f64, f32)> {
    let export = BasicMp4Exporter::new(tools.0, tools.1).export_sequence_with_options(
        project,
        sequence_id,
        &SequenceMp4ExportRequest {
            width: 320,
            height: 180,
            frame_rate: RationalTime::new(30, 1)?,
            video_bitrate_kbps: 500,
            audio_bitrate_kbps: 256,
            output: output.to_path_buf(),
        },
        &SequenceExportOptions {
            loudness: Some(target),
            loudness_report: true,
            limiter,
            ..SequenceExportOptions::default()
        },
        None,
        |_| {},
    )?;
    let decoded = Process::new(tools.0)
        .args(["-v", "error", "-nostdin", "-i"])
        .arg(output)
        .args([
            "-map", "0:a:0", "-f", "f32le", "-ac", "2", "-ar", "48000", "-",
        ])
        .output()?;
    if !decoded.status.success() {
        return Err("ffmpeg could not decode the export".into());
    }
    fs::remove_file(output)?;
    let stereo: Vec<f32> = decoded
        .stdout
        .chunks_exact(4)
        .map(|word| f32::from_le_bytes([word[0], word[1], word[2], word[3]]))
        .collect();
    let lufs = measure_integrated_loudness(&stereo, 48_000)?.lufs;
    // Skip the encoder's edges, where AAC priming can overshoot.
    let edge = 9_600.min(stereo.len() / 4);
    let mut true_peak = TruePeak::default();
    true_peak.push(&stereo[edge * 2..stereo.len() - edge * 2]);
    Ok((export, lufs, true_peak.dbtp()))
}

#[test]
#[ignore = "requires PRISM_FFMPEG and PRISM_FFPROBE"]
fn exports_reach_the_loudness_target_within_the_peak_ceiling() -> TestResult {
    let ffmpeg = PathBuf::from(std::env::var_os("PRISM_FFMPEG").ok_or("PRISM_FFMPEG is not set")?);
    let ffprobe =
        PathBuf::from(std::env::var_os("PRISM_FFPROBE").ok_or("PRISM_FFPROBE is not set")?);
    let directory = std::env::temp_dir().join(format!("prism-loudness-{}", Uuid::new_v4()));
    fs::create_dir(&directory)?;
    let fixture = directory.join("tone.mov");
    make_fixture(&ffmpeg, &fixture)?;
    let (project, sequence_id, _, _) = project(&fixture)?;
    let output = directory.join("mix.mp4");
    let tools = (&ffmpeg, &ffprobe);

    let measured = measure_sequence_loudness(
        (&ffmpeg, &ffprobe),
        &project,
        sequence_id,
        LoudnessTarget::WEB,
        false,
        None,
    )?
    .ok_or("the tone is silent")?;
    // K-weighting lifts 1 kHz by about 0.7 dB, which cancels the -0.691
    // offset, so a stereo 1 kHz sine measures its own peak level.
    assert!(
        (measured.measured_lufs - f64::from(measured.true_peak_dbtp)).abs() < 0.1,
        "{measured:?}"
    );
    assert!(measured.measured_lufs < -30.0, "{measured:?}");

    let (web, lufs, _) = export(tools, &project, sequence_id, LoudnessTarget::WEB, &output)?;
    let report = web.loudness.ok_or("no loudness report")?;
    assert!(!report.peak_limited);
    assert!(
        (report.gain_db - measured.gain_db).abs() < 1e-3,
        "measuring matches export"
    );
    assert!((lufs + 14.0).abs() < 0.3, "exported at {lufs} LUFS");
    // The report beside the export says the same.
    let written = web.loudness_report.ok_or("no report file")?;
    assert_eq!(written, directory.join("mix.loudness.txt"));
    let text = fs::read_to_string(&written)?;
    assert!(text.contains("File: mix.mp4\n"), "{text}");
    assert!(
        text.contains(&format!("Gain applied: {:+.1} dB\n", report.gain_db)),
        "{text}"
    );
    assert!(text.contains("Result: -14.0 LUFS integrated"), "{text}");
    fs::remove_file(written)?;

    // -5 LUFS would put the tone's peaks at -5 dBTP, over a -6 ceiling; the
    // decoded export's true peak lands on the ceiling.
    let capped = LoudnessTarget {
        lufs: -5.0,
        true_peak_ceiling_dbtp: -6.0,
    };
    let (held, lufs, peak) = export(tools, &project, sequence_id, capped, &output)?;
    assert!(held.loudness.ok_or("no loudness report")?.peak_limited);
    let text = fs::read_to_string(held.loudness_report.ok_or("no report file")?)?;
    assert!(text.contains("ceiling held the gain back"), "{text}");
    assert!((peak + 6.0).abs() < 0.3, "true peak {peak} dBTP");
    assert!(lufs < -6.0, "held below the target at {lufs} LUFS");
    fs::remove_dir_all(&directory)?;
    Ok(())
}

#[test]
#[ignore = "requires PRISM_FFMPEG and PRISM_FFPROBE"]
fn the_limiter_reaches_the_target_past_the_ceiling() -> TestResult {
    let ffmpeg = PathBuf::from(std::env::var_os("PRISM_FFMPEG").ok_or("PRISM_FFMPEG is not set")?);
    let ffprobe =
        PathBuf::from(std::env::var_os("PRISM_FFPROBE").ok_or("PRISM_FFPROBE is not set")?);
    let directory = std::env::temp_dir().join(format!("prism-limiter-{}", Uuid::new_v4()));
    fs::create_dir(&directory)?;
    // A quiet tone with a burst 24 dB louder for one audio frame (about
    // 20 ms) every second: its
    // peaks sit far above its loudness, so the ceiling would hold a Web
    // export back by several dB.
    let fixture = directory.join("bursts.mov");
    make_fixture_with(
        &ffmpeg,
        &fixture,
        "volume=0.4,volume='if(lt(mod(t,1),0.01),16,1)':eval=frame",
    )?;
    let (project, sequence_id, _, _) = project(&fixture)?;
    let tools = (&ffmpeg, &ffprobe);
    let output = directory.join("held.mp4");
    let (held, held_lufs, _) = export(tools, &project, sequence_id, LoudnessTarget::WEB, &output)?;
    let held_report = held.loudness.ok_or("no loudness report")?;
    assert!(held_report.peak_limited, "{held_report:?}");
    assert!(held_lufs < -16.0, "held back at {held_lufs} LUFS");
    fs::remove_file(held.loudness_report.ok_or("no report file")?)?;

    let output = directory.join("limited.mp4");
    let (limited, lufs, peak) = export_with(
        tools,
        &project,
        sequence_id,
        (LoudnessTarget::WEB, true),
        &output,
    )?;
    let report = limited.loudness.ok_or("no loudness report")?;
    assert!(!report.peak_limited, "{report:?}");
    assert!(report.limiting_db > 2.0, "{report:?}");
    assert!((report.output_lufs() + 14.0).abs() < 0.3, "{report:?}");
    // Decoded: at the target, peaks at the ceiling (AAC adds a little).
    assert!((lufs + 14.0).abs() < 0.5, "exported at {lufs} LUFS");
    assert!(peak < -0.7, "true peak {peak} dBTP");
    let text = fs::read_to_string(limited.loudness_report.ok_or("no report file")?)?;
    assert!(
        text.contains("Limiter: peaks turned down by up to"),
        "{text}"
    );
    fs::remove_dir_all(&directory)?;
    Ok(())
}
