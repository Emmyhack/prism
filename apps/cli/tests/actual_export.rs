//! Opt-in executable-level export workflow.

use prism_commands::{Command, CommandEngine};
use prism_core::{ClipId, MediaAssetId, SequenceId, TrackId};
use prism_media::FfprobeInspector;
use prism_persistence::{load, save_atomic};
use prism_project::{Project, SequenceCanvas, TrackKind};
use prism_timeline::RationalTime;
use std::{fs, path::PathBuf, process::Command as ProcessCommand};
use uuid::Uuid;

#[test]
#[ignore = "requires PRISM_FFMPEG, PRISM_FFPROBE, PRISM_PYTHON, and the generated media fixture"]
fn podcast_folder_recipe_runs_from_folder_to_mp4() -> Result<(), Box<dyn std::error::Error>> {
    let ffmpeg = PathBuf::from(std::env::var_os("PRISM_FFMPEG").ok_or("PRISM_FFMPEG is not set")?);
    let ffprobe =
        PathBuf::from(std::env::var_os("PRISM_FFPROBE").ok_or("PRISM_FFPROBE is not set")?);
    let python = PathBuf::from(std::env::var_os("PRISM_PYTHON").ok_or("PRISM_PYTHON is not set")?);
    let fixture =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/media/av-ntsc-48k.mp4");
    let recipe = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../recipes/podcast-folder/manifest.json");
    let directory = std::env::temp_dir().join(format!("prism-wedge-recipe-{}", Uuid::new_v4()));
    let media = directory.join("media");
    fs::create_dir_all(&media)?;
    fs::copy(&fixture, media.join("one.mp4"))?;
    fs::copy(&fixture, media.join("two.mp4"))?;
    fs::copy(&fixture, media.join("intro.mp4"))?;
    let project = directory.join("recipe.prism");
    let output = directory.join("recipe.mp4");
    let config = directory.join("config.json");
    let inputs = directory.join("inputs.json");
    let permissions = directory.join("permissions.json");
    fs::write(
        &config,
        r#"{"intro":"intro.mp4","order":["one.mp4","two.mp4"],"transitionSeconds":0.1}"#,
    )?;
    fs::write(
        &inputs,
        serde_json::to_vec(&serde_json::json!({
            "folder": media, "config": config, "output": output, "preset": "square-1080x1080"
        }))?,
    )?;
    fs::write(
        &permissions,
        r#"{"requested":["export.create","filesystem.read","filesystem.write","media.import","media.read","project.read","project.write"],"granted":["export.create","filesystem.read","filesystem.write","media.import","media.read","project.read","project.write"]}"#,
    )?;
    let result = ProcessCommand::new(env!("CARGO_BIN_EXE_prism-cli"))
        .args(["run-recipe", "--project"])
        .arg(&project)
        .args(["--manifest"])
        .arg(&recipe)
        .args(["--inputs"])
        .arg(&inputs)
        .args(["--permissions"])
        .arg(&permissions)
        .args(["--python"])
        .arg(&python)
        .env("PRISM_FFMPEG", &ffmpeg)
        .env("PRISM_FFPROBE", &ffprobe)
        .output()?;
    if !result.status.success() {
        return Err(format!("recipe failed: {}", String::from_utf8_lossy(&result.stderr)).into());
    }
    let saved = load(&project)?;
    let sequence = saved.sequences.values().next().ok_or("missing sequence")?;
    assert_eq!(sequence.transitions.len(), 2);
    assert_eq!(sequence.tracks.len(), 2);
    let metadata = FfprobeInspector::new(ffprobe).inspect(&output)?;
    assert!(
        metadata
            .streams
            .iter()
            .any(|stream| matches!(stream.kind, prism_media::StreamKind::Video(_)))
    );
    assert!(
        metadata
            .streams
            .iter()
            .any(|stream| matches!(stream.kind, prism_media::StreamKind::Audio(_)))
    );
    fs::remove_dir_all(directory)?;
    Ok(())
}

#[test]
#[ignore = "requires PRISM_FFMPEG, PRISM_FFPROBE, and the generated media fixture"]
#[allow(clippy::too_many_lines)]
fn cli_loads_saved_project_and_exports_selected_track() -> Result<(), Box<dyn std::error::Error>> {
    let ffmpeg = PathBuf::from(std::env::var_os("PRISM_FFMPEG").ok_or("PRISM_FFMPEG is not set")?);
    let ffprobe =
        PathBuf::from(std::env::var_os("PRISM_FFPROBE").ok_or("PRISM_FFPROBE is not set")?);
    let fixture =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/media/av-ntsc-48k.mp4");
    let test_directory = std::env::temp_dir().join(format!("prism-cli-test-{}", Uuid::new_v4()));
    fs::create_dir(&test_directory)?;
    let project_path = test_directory.join("workflow.prism");
    let output_path = test_directory.join("cli.mp4");
    let mut project = Project::new("CLI workflow");
    let media_id = MediaAssetId::new();
    let sequence_id = SequenceId::new();
    let track_id = TrackId::new();
    CommandEngine::execute_transaction(
        &mut project,
        "Build CLI timeline",
        vec![
            Command::ImportMedia {
                id: media_id,
                source_path: fixture.to_string_lossy().into_owned(),
            },
            Command::CreateSequence {
                id: sequence_id,
                name: "Main".to_owned(),
            },
            Command::SetSequenceCanvas {
                sequence_id,
                canvas: SequenceCanvas::new(320, 180)?,
            },
            Command::CreateTrack {
                sequence_id,
                id: track_id,
                kind: TrackKind::Video,
            },
            Command::InsertClip {
                sequence_id,
                track_id,
                id: ClipId::new(),
                media_id,
                timeline_start: RationalTime::new(1, 5)?,
                source_start: RationalTime::new(1, 4)?,
                source_duration: RationalTime::new(2, 5)?,
            },
        ],
    )?;
    save_atomic(&project, &project_path)?;

    let inspection = ProcessCommand::new(env!("CARGO_BIN_EXE_prism-cli"))
        .arg("inspect")
        .arg("--project")
        .arg(&project_path)
        .output()?;
    if !inspection.status.success() {
        return Err(format!(
            "CLI inspection failed: {}",
            String::from_utf8_lossy(&inspection.stderr)
        )
        .into());
    }
    let inspection: serde_json::Value = serde_json::from_slice(&inspection.stdout)?;
    assert_eq!(inspection["formatVersion"], 1);
    assert_eq!(
        inspection["sequences"][0]["id"],
        sequence_id.as_uuid().to_string()
    );
    assert_eq!(
        inspection["sequences"][0]["tracks"][0]["id"],
        track_id.as_uuid().to_string()
    );

    let process = ProcessCommand::new(env!("CARGO_BIN_EXE_prism-cli"))
        .arg("export-track")
        .arg("--project")
        .arg(&project_path)
        .arg("--sequence")
        .arg(sequence_id.as_uuid().to_string())
        .arg("--track")
        .arg(track_id.as_uuid().to_string())
        .arg("--output")
        .arg(&output_path)
        .arg("--width")
        .arg("320")
        .arg("--height")
        .arg("180")
        .arg("--fps")
        .arg("30/1")
        .arg("--ffmpeg")
        .arg(&ffmpeg)
        .arg("--ffprobe")
        .arg(&ffprobe)
        .output()?;
    if !process.status.success() {
        return Err(format!("CLI failed: {}", String::from_utf8_lossy(&process.stderr)).into());
    }
    let stdout = String::from_utf8(process.stdout)?;
    assert!(stdout.contains("Exported"));
    let metadata = FfprobeInspector::new(ffprobe).inspect(&output_path)?;
    assert!(metadata.duration.is_some_and(RationalTime::is_positive));
    assert_eq!(metadata.streams.len(), 1);

    fs::remove_file(&output_path)?;
    fs::remove_file(&project_path)?;
    fs::remove_dir(&test_directory)?;
    Ok(())
}

#[test]
#[ignore = "requires PRISM_FFMPEG, PRISM_FFPROBE, and the generated media fixture"]
fn cli_inspects_media_and_commits_first_video_sequence() -> Result<(), Box<dyn std::error::Error>> {
    let ffprobe =
        PathBuf::from(std::env::var_os("PRISM_FFPROBE").ok_or("PRISM_FFPROBE is not set")?);
    let fixture =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/media/av-ntsc-48k.mp4");
    let test_directory =
        std::env::temp_dir().join(format!("prism-cli-edit-test-{}", Uuid::new_v4()));
    fs::create_dir(&test_directory)?;
    let project_path = test_directory.join("edit.prism");
    let binary = env!("CARGO_BIN_EXE_prism-cli");
    let created = ProcessCommand::new(binary)
        .args(["create-project", "--project"])
        .arg(&project_path)
        .args(["--name", "CLI edit"])
        .output()?;
    assert!(created.status.success());
    let edited = ProcessCommand::new(binary)
        .args(["create-video-sequence", "--project"])
        .arg(&project_path)
        .arg("--media")
        .arg(&fixture)
        .args([
            "--sequence-name",
            "Main",
            "--source-start",
            "1/4",
            "--duration",
            "1/2",
            "--ffprobe",
        ])
        .arg(&ffprobe)
        .output()?;
    if !edited.status.success() {
        return Err(String::from_utf8_lossy(&edited.stderr).into_owned().into());
    }
    let inspected = ProcessCommand::new(binary)
        .args(["inspect", "--project"])
        .arg(&project_path)
        .output()?;
    let json: serde_json::Value = serde_json::from_slice(&inspected.stdout)?;
    assert_eq!(json["revision"], 1);
    assert_eq!(json["media"].as_array().map(Vec::len), Some(1));
    assert_eq!(json["sequences"].as_array().map(Vec::len), Some(1));
    let clip = &json["sequences"][0]["tracks"][0]["clips"][0];
    assert_eq!(clip["sourceStart"]["value"], 1);
    assert_eq!(clip["sourceStart"]["timescale"], 4);
    assert_eq!(clip["sourceDuration"]["value"], 1);
    assert_eq!(clip["sourceDuration"]["timescale"], 2);
    fs::remove_file(&project_path)?;
    fs::remove_dir(&test_directory)?;
    Ok(())
}

#[test]
#[ignore = "requires PRISM_FFPROBE and the generated media fixture"]
#[allow(clippy::too_many_lines)]
fn cli_adds_a_second_video_clip_to_existing_track() -> Result<(), Box<dyn std::error::Error>> {
    let ffprobe =
        PathBuf::from(std::env::var_os("PRISM_FFPROBE").ok_or("PRISM_FFPROBE is not set")?);
    let fixture =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/media/av-ntsc-48k.mp4");
    let test_directory =
        std::env::temp_dir().join(format!("prism-cli-append-test-{}", Uuid::new_v4()));
    fs::create_dir(&test_directory)?;
    let project_path = test_directory.join("append.prism");
    let binary = env!("CARGO_BIN_EXE_prism-cli");
    let created = ProcessCommand::new(binary)
        .args(["create-project", "--project"])
        .arg(&project_path)
        .args(["--name", "CLI append"])
        .output()?;
    assert!(created.status.success());
    let sequence = ProcessCommand::new(binary)
        .args(["create-video-sequence", "--project"])
        .arg(&project_path)
        .arg("--media")
        .arg(&fixture)
        .args([
            "--sequence-name",
            "Main",
            "--source-start",
            "0/1",
            "--duration",
            "1/4",
            "--ffprobe",
        ])
        .arg(&ffprobe)
        .output()?;
    assert!(sequence.status.success());
    let inspected = ProcessCommand::new(binary)
        .args(["inspect", "--project"])
        .arg(&project_path)
        .output()?;
    assert!(inspected.status.success());
    let json: serde_json::Value = serde_json::from_slice(&inspected.stdout)?;
    let track_id = json["sequences"][0]["tracks"][0]["id"]
        .as_str()
        .ok_or("missing track id")?;
    let appended = ProcessCommand::new(binary)
        .args(["add-video-clip", "--project"])
        .arg(&project_path)
        .args(["--track", track_id, "--media"])
        .arg(&fixture)
        .args([
            "--source-start",
            "1/2",
            "--timeline-start",
            "1/4",
            "--duration",
            "1/4",
            "--ffprobe",
        ])
        .arg(&ffprobe)
        .output()?;
    if !appended.status.success() {
        return Err(String::from_utf8_lossy(&appended.stderr)
            .into_owned()
            .into());
    }
    let appended_json: serde_json::Value = serde_json::from_slice(
        &ProcessCommand::new(binary)
            .args(["inspect", "--project"])
            .arg(&project_path)
            .output()?
            .stdout,
    )?;
    let clip_id = appended_json["sequences"][0]["tracks"][0]["clips"][1]["id"]
        .as_str()
        .ok_or("missing appended clip id")?;
    let moved = ProcessCommand::new(binary)
        .args(["move-video-clip", "--project"])
        .arg(&project_path)
        .args([
            "--track",
            track_id,
            "--clip",
            clip_id,
            "--timeline-start",
            "1/2",
        ])
        .output()?;
    if !moved.status.success() {
        return Err(String::from_utf8_lossy(&moved.stderr).into_owned().into());
    }
    let trimmed = ProcessCommand::new(binary)
        .args(["trim-video-clip", "--project"])
        .arg(&project_path)
        .args([
            "--track",
            track_id,
            "--clip",
            clip_id,
            "--timeline-start",
            "3/4",
            "--source-start",
            "1/4",
            "--duration",
            "1/8",
        ])
        .output()?;
    if !trimmed.status.success() {
        return Err(String::from_utf8_lossy(&trimmed.stderr).into_owned().into());
    }
    let split = ProcessCommand::new(binary)
        .args(["split-video-clip", "--project"])
        .arg(&project_path)
        .args([
            "--track",
            track_id,
            "--clip",
            clip_id,
            "--timeline-position",
            "13/16",
        ])
        .output()?;
    if !split.status.success() {
        return Err(String::from_utf8_lossy(&split.stderr).into_owned().into());
    }
    let split_json: serde_json::Value = serde_json::from_slice(
        &ProcessCommand::new(binary)
            .args(["inspect", "--project"])
            .arg(&project_path)
            .output()?
            .stdout,
    )?;
    let right_clip_id = split_json["sequences"][0]["tracks"][0]["clips"][2]["id"]
        .as_str()
        .ok_or("missing split clip id")?;
    let deleted = ProcessCommand::new(binary)
        .args(["delete-video-clip", "--project"])
        .arg(&project_path)
        .args(["--track", track_id, "--clip", right_clip_id])
        .output()?;
    if !deleted.status.success() {
        return Err(String::from_utf8_lossy(&deleted.stderr).into_owned().into());
    }
    let inspected = ProcessCommand::new(binary)
        .args(["inspect", "--project"])
        .arg(&project_path)
        .output()?;
    let json: serde_json::Value = serde_json::from_slice(&inspected.stdout)?;
    let revision = json["revision"].as_u64().ok_or("missing revision")?;
    let clips = json["sequences"][0]["tracks"][0]["clips"]
        .as_array()
        .ok_or("missing clips")?;
    assert_eq!(clips.len(), 2);
    assert_eq!(clips[1]["timelineStart"]["value"], 3);
    assert_eq!(clips[1]["timelineStart"]["timescale"], 4);
    assert_eq!(clips[1]["sourceStart"]["value"], 1);
    assert_eq!(clips[1]["sourceStart"]["timescale"], 4);
    assert_eq!(clips[1]["sourceDuration"]["value"], 1);
    assert_eq!(clips[1]["sourceDuration"]["timescale"], 16);
    let request_path = test_directory.join("dry-run.json");
    let request = serde_json::json!({
        "requestId": "cli-dry-run",
        "apiVersion": "1",
        "expectedRevision": json["revision"],
        "label": "Validate move",
        "dryRun": true,
        "operations": [{
            "type": "moveClip",
            "sequenceId": json["sequences"][0]["id"],
            "trackId": track_id,
            "clipId": clips[0]["id"],
            "timelineStart": {"value": 0, "timescale": 1}
        }]
    });
    fs::write(&request_path, serde_json::to_vec(&request)?)?;
    let scripted = ProcessCommand::new(binary)
        .args(["script-transaction", "--project"])
        .arg(&project_path)
        .args(["--request"])
        .arg(&request_path)
        .output()?;
    if !scripted.status.success() {
        return Err(String::from_utf8_lossy(&scripted.stderr)
            .into_owned()
            .into());
    }
    assert!(String::from_utf8(scripted.stdout)?.contains("Validated"));
    let commit_request_path = test_directory.join("commit.json");
    let commit_request = serde_json::json!({
        "requestId": "cli-commit",
        "apiVersion": "1",
        "expectedRevision": json["revision"],
        "label": "Commit move",
        "dryRun": false,
        "operations": [{
            "type": "moveClip",
            "sequenceId": json["sequences"][0]["id"],
            "trackId": track_id,
            "clipId": clips[0]["id"],
            "timelineStart": {"value": 1, "timescale": 8}
        }]
    });
    fs::write(&commit_request_path, serde_json::to_vec(&commit_request)?)?;
    let committed = ProcessCommand::new(binary)
        .args(["script-transaction", "--project"])
        .arg(&project_path)
        .args(["--request"])
        .arg(&commit_request_path)
        .output()?;
    if !committed.status.success() {
        return Err(String::from_utf8_lossy(&committed.stderr)
            .into_owned()
            .into());
    }
    assert!(String::from_utf8(committed.stdout)?.contains("Committed"));
    let committed_inspection = ProcessCommand::new(binary)
        .args(["inspect", "--project"])
        .arg(&project_path)
        .output()?;
    let committed_json: serde_json::Value = serde_json::from_slice(&committed_inspection.stdout)?;
    assert_eq!(committed_json["revision"], revision + 1);
    assert_eq!(
        committed_json["sequences"][0]["tracks"][0]["clips"][0]["timelineStart"]["value"],
        1
    );
    assert_eq!(
        committed_json["sequences"][0]["tracks"][0]["clips"][0]["timelineStart"]["timescale"],
        8
    );
    let stale = ProcessCommand::new(binary)
        .args(["script-transaction", "--project"])
        .arg(&project_path)
        .args(["--request"])
        .arg(&request_path)
        .output()?;
    assert!(!stale.status.success());
    assert!(String::from_utf8(stale.stderr)?.contains("revision conflict"));
    fs::remove_file(&request_path)?;
    fs::remove_file(&commit_request_path)?;
    fs::remove_file(&project_path)?;
    fs::remove_dir(&test_directory)?;
    Ok(())
}
