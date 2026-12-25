//! Task 6 visual-pipeline evidence: a timeline with a transformed clip, a title
//! and keyframed opacity is built only through the script protocol, then the
//! real Studio Program preview path is compared with sequence export.

use super::{PreviewWorker, program_preview_target};
use prism_core::{ClipId, MediaAssetId, SequenceId, TitleId, TrackId};
use prism_project::{AnimatedProperty, Project};
use prism_script::ScriptWorker;
use prism_timeline::RationalTime;
use std::{path::PathBuf, sync::atomic::AtomicBool};

const CANVAS_WIDTH: u32 = 320;
const CANVAS_HEIGHT: u32 = 180;

fn fixture() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/media/av-ntsc-48k.mp4")
}

fn time(value: i64, timescale: u32) -> serde_json::Value {
    serde_json::json!({ "value": value, "timescale": timescale })
}

/// Builds the Task 6 timeline exclusively through a protocol transaction.
fn build_through_protocol(media: &std::path::Path) -> Result<Project, Box<dyn std::error::Error>> {
    let sequence_id = SequenceId::new().as_uuid().to_string();
    let track_id = TrackId::new().as_uuid().to_string();
    let clip_id = ClipId::new().as_uuid().to_string();
    let media_id = MediaAssetId::new().as_uuid().to_string();
    let mut project = Project::new("Task 6 visual pipeline");
    let request = serde_json::json!({
        "requestId": "task6-visual-pipeline",
        "apiVersion": prism_script::API_VERSION,
        "expectedRevision": project.revision(),
        "label": "Build transformed, titled, keyframed timeline",
        "dryRun": false,
        "operations": [
            { "type": "importMedia", "id": media_id, "sourcePath": media.to_string_lossy() },
            { "type": "createSequence", "id": sequence_id, "name": "Main" },
            { "type": "setSequenceCanvas", "sequenceId": sequence_id,
              "width": CANVAS_WIDTH, "height": CANVAS_HEIGHT },
            { "type": "createTrack", "sequenceId": sequence_id, "id": track_id, "kind": "video" },
            { "type": "insertClip", "sequenceId": sequence_id, "trackId": track_id,
              "id": clip_id, "mediaId": media_id, "timelineStart": time(0, 1),
              "sourceStart": time(1, 10), "sourceDuration": time(1, 2) },
            { "type": "setClipTransform", "sequenceId": sequence_id, "trackId": track_id,
              "clipId": clip_id, "transform": {
                  "positionX": 24.0, "positionY": -12.0, "scaleX": 0.75, "scaleY": 0.75,
                  "rotationDegrees": 12.0, "anchorX": 0.5, "anchorY": 0.5, "opacity": 1.0,
                  "cropLeft": 0.1, "cropTop": 0.05, "cropRight": 0.15, "cropBottom": 0.1 } },
            { "type": "setClipKeyframe", "sequenceId": sequence_id, "trackId": track_id,
              "clipId": clip_id, "property": "opacity", "time": time(0, 1), "value": 0.2,
              "interpolation": "easeInOut" },
            { "type": "setClipKeyframe", "sequenceId": sequence_id, "trackId": track_id,
              "clipId": clip_id, "property": "opacity", "time": time(2, 5), "value": 1.0,
              "interpolation": "linear" },
            { "type": "addTitle", "sequenceId": sequence_id, "title": {
                  "id": TitleId::new().as_uuid().to_string(),
                  "text": "Prism\nProgrammable video", "fontFamily": "Inter",
                  "fontSize": 24.0, "fontWeight": "bold", "alignment": "center",
                  "fill": { "red": 1.0, "green": 1.0, "blue": 1.0, "alpha": 1.0 },
                  "stroke": { "color": { "red": 0.0, "green": 0.0, "blue": 0.0, "alpha": 1.0 },
                              "width": 1.0 },
                  "background": { "red": 0.05, "green": 0.1, "blue": 0.2, "alpha": 0.75 },
                  "start": time(1, 10), "duration": time(3, 10) } }
        ]
    });
    ScriptWorker::default().execute_json(
        &mut project,
        &serde_json::to_vec(&request)?,
        &AtomicBool::new(false),
    )?;
    Ok(project)
}

#[test]
fn program_preview_target_evaluates_protocol_keyframes() -> Result<(), Box<dyn std::error::Error>> {
    let project = build_through_protocol(&fixture())?;
    let sequence = project
        .sequences
        .values()
        .next()
        .ok_or("missing sequence")?;
    let clip = &sequence.tracks[0].clips[0];
    let playhead = RationalTime::new(7, 30)?;
    let target = program_preview_target(
        &project,
        sequence,
        playhead,
        super::playback_resolution::PlaybackResolution::Full,
        Some(prism_export::CaptionStyle::default()),
        |asset| PathBuf::from(&asset.source_path),
    )
    .ok_or("no program target under the playhead")?;
    let expected = project.evaluate_clip_property(clip, AnimatedProperty::Opacity, playhead);
    assert!(
        expected > 0.2 && expected < 1.0,
        "opacity {expected} is not mid-ramp"
    );
    assert!((target.evaluated_transform.opacity - expected).abs() < f32::EPSILON);
    assert!((target.static_transform.opacity - 1.0).abs() < f32::EPSILON);
    assert!((target.evaluated_transform.rotation_degrees - 12.0).abs() < f32::EPSILON);
    assert_eq!(
        target.source_time,
        RationalTime::new(1, 10)?.checked_add(playhead)?
    );
    assert_eq!(target.titles.len(), 1);
    assert_eq!(
        (target.canvas.width, target.canvas.height),
        (CANVAS_WIDTH, CANVAS_HEIGHT)
    );
    Ok(())
}

/// The Task 6 timeline at frame 7, exported and decoded, and drawn by
/// the Program preview.
fn export_and_preview(
    project: &Project,
    (ffmpeg, ffprobe): (&std::path::Path, &std::path::Path),
) -> Result<
    (
        prism_media::DecodedVideoFrame,
        prism_media::DecodedVideoFrame,
    ),
    Box<dyn std::error::Error>,
> {
    let sequence = project
        .sequences
        .values()
        .next()
        .ok_or("missing sequence")?;
    let directory = std::env::temp_dir().join(format!(
        "prism-task6-visual-pipeline-{}",
        SequenceId::new().as_uuid()
    ));
    std::fs::create_dir(&directory)?;
    let output = directory.join("visual-pipeline.mp4");
    prism_export::BasicMp4Exporter::new(ffmpeg, ffprobe).export_sequence(
        project,
        sequence.id,
        &prism_export::SequenceMp4ExportRequest {
            width: CANVAS_WIDTH,
            height: CANVAS_HEIGHT,
            frame_rate: RationalTime::from_integer(30),
            video_bitrate_kbps: 1_000,
            audio_bitrate_kbps: 192,
            output: output.clone(),
        },
    )?;
    // Frame 7 at 30 fps: the title is visible and opacity is mid-ramp.
    let playhead = RationalTime::new(7, 30)?;
    let exported = prism_media::FfmpegReferenceDecoder::new(ffmpeg).decode_video_frame_rgba(
        &output,
        0,
        playhead,
        CANVAS_WIDTH,
        CANVAS_HEIGHT,
    )?;

    let target = program_preview_target(
        project,
        sequence,
        playhead,
        super::playback_resolution::PlaybackResolution::Full,
        Some(prism_export::CaptionStyle::default()),
        |asset| PathBuf::from(&asset.source_path),
    )
    .ok_or("no program target under the playhead")?;
    let worker = PreviewWorker::new();
    worker.request_program(
        target.path,
        target.source_time,
        target.evaluated_transform,
        target.timeline_time,
        target.titles,
        target.canvas,
    );
    let started = std::time::Instant::now();
    let previewed = loop {
        if let Some(result) = worker.poll_decoded() {
            break result?.0;
        }
        if started.elapsed() > std::time::Duration::from_secs(5) {
            return Err("program preview exceeded five seconds".into());
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    };
    std::fs::remove_file(&output)?;
    std::fs::remove_dir(&directory)?;

    Ok((exported, previewed))
}

#[test]
#[ignore = "requires PRISM_FFMPEG, PRISM_FFPROBE, and the generated media fixture"]
fn protocol_built_visual_timeline_preview_matches_export() -> Result<(), Box<dyn std::error::Error>>
{
    let ffmpeg = PathBuf::from(std::env::var_os("PRISM_FFMPEG").ok_or("PRISM_FFMPEG is not set")?);
    let ffprobe =
        PathBuf::from(std::env::var_os("PRISM_FFPROBE").ok_or("PRISM_FFPROBE is not set")?);
    let project = build_through_protocol(&fixture())?;
    let (exported, previewed) = export_and_preview(&project, (&ffmpeg, &ffprobe))?;
    assert_eq!(
        (previewed.width, previewed.height),
        (exported.width, exported.height)
    );
    let absolute_error: u64 = exported
        .rgba
        .iter()
        .zip(&previewed.rgba)
        .map(|(left, right)| u64::from(left.abs_diff(*right)))
        .sum();
    // Display only; the assertion below uses exact integer arithmetic.
    #[allow(clippy::cast_precision_loss)]
    let mean_error = absolute_error as f64 / exported.rgba.len() as f64;
    eprintln!(
        "task6 visual pipeline: export={} preview={} mean_abs_error={mean_error:.4}",
        exported.sha256(),
        previewed.sha256()
    );
    assert!(
        absolute_error <= u64::try_from(exported.rgba.len())?.saturating_mul(7),
        "preview/export mean absolute pixel error exceeded 7: {mean_error:.4}"
    );
    // Exact bytes depend on the FFmpeg build, so instead of pinned
    // hashes, a second export and preview of the same project must repeat
    // them (#544).
    let (again_exported, again_previewed) = export_and_preview(&project, (&ffmpeg, &ffprobe))?;
    assert_eq!(exported.sha256(), again_exported.sha256(), "export repeats");
    assert_eq!(
        previewed.sha256(),
        again_previewed.sha256(),
        "preview repeats"
    );
    Ok(())
}

#[test]
fn a_held_clip_targets_its_held_frame_for_preview_and_playback()
-> Result<(), Box<dyn std::error::Error>> {
    let mut project = build_through_protocol(&fixture())?;
    let (sequence_id, clip_id) = {
        let sequence = project.sequences.values().next().ok_or("no sequence")?;
        (sequence.id, sequence.tracks[0].clips[0].id)
    };
    project.set_clip_hold(clip_id, Some(RationalTime::new(1, 10)?));
    let sequence = &project.sequences[&sequence_id];
    for playhead in [RationalTime::new(1, 30)?, RationalTime::new(7, 30)?] {
        let target = program_preview_target(
            &project,
            sequence,
            playhead,
            super::playback_resolution::PlaybackResolution::Full,
            Some(prism_export::CaptionStyle::default()),
            |asset| PathBuf::from(&asset.source_path),
        )
        .ok_or("no program target under the playhead")?;
        assert!(target.held, "playback shows a still frame");
        assert_eq!(target.source_time, RationalTime::new(1, 10)?);
    }
    Ok(())
}

/// Mean |R-G| + |G-B| over an RGBA frame.
fn colourfulness(rgba: &[u8]) -> f64 {
    let pixels = rgba.chunks_exact(4);
    let count = pixels.len().max(1);
    let total: u64 = pixels
        .map(|pixel| {
            u64::from(pixel[0].abs_diff(pixel[1])) + u64::from(pixel[1].abs_diff(pixel[2]))
        })
        .sum();
    #[allow(clippy::cast_precision_loss)]
    let mean = total as f64 / count as f64;
    mean
}

/// Waits up to five seconds for the worker's next frame.
fn next_frame(
    worker: &PreviewWorker,
) -> Result<prism_media::DecodedVideoFrame, Box<dyn std::error::Error>> {
    let started = std::time::Instant::now();
    loop {
        if let Some(result) = worker.poll_decoded() {
            return Ok(result?.0);
        }
        if started.elapsed() > std::time::Duration::from_secs(5) {
            return Err("preview exceeded five seconds".into());
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
}

#[test]
#[ignore = "requires PRISM_FFMPEG, PRISM_FFPROBE, and the generated media fixture"]
fn clip_effects_show_in_paused_preview_and_playback_as_in_export()
-> Result<(), Box<dyn std::error::Error>> {
    use prism_project::{VideoEffect, VideoEffectKind};
    let ffmpeg = PathBuf::from(std::env::var_os("PRISM_FFMPEG").ok_or("PRISM_FFMPEG is not set")?);
    let ffprobe =
        PathBuf::from(std::env::var_os("PRISM_FFPROBE").ok_or("PRISM_FFPROBE is not set")?);
    let mut project = build_through_protocol(&fixture())?;
    let sequence_id = *project.sequences.keys().next().ok_or("missing sequence")?;
    let clip_id = project.sequences[&sequence_id].tracks[0].clips[0].id;
    project.set_clip_effects(
        clip_id,
        vec![
            VideoEffect::new(VideoEffectKind::BlackAndWhite),
            VideoEffect::new(VideoEffectKind::GaussianBlur { radius: 6.0 }),
        ],
    );
    project.validate()?;
    let sequence = &project.sequences[&sequence_id];
    let directory = std::env::temp_dir().join(format!(
        "prism-effects-preview-{}",
        SequenceId::new().as_uuid()
    ));
    std::fs::create_dir(&directory)?;
    let output = directory.join("effects.mp4");
    prism_export::BasicMp4Exporter::new(&ffmpeg, &ffprobe).export_sequence(
        &project,
        sequence_id,
        &prism_export::SequenceMp4ExportRequest {
            width: CANVAS_WIDTH,
            height: CANVAS_HEIGHT,
            frame_rate: RationalTime::from_integer(30),
            video_bitrate_kbps: 1_000,
            audio_bitrate_kbps: 192,
            output: output.clone(),
        },
    )?;
    // Frame 13 at 30 fps: past the title and the opacity ramp.
    let playhead = RationalTime::new(13, 30)?;
    let exported = prism_media::FfmpegReferenceDecoder::new(&ffmpeg).decode_video_frame_rgba(
        &output,
        0,
        playhead,
        CANVAS_WIDTH,
        CANVAS_HEIGHT,
    )?;
    let target = program_preview_target(
        &project,
        sequence,
        playhead,
        super::playback_resolution::PlaybackResolution::Full,
        Some(prism_export::CaptionStyle::default()),
        |asset| PathBuf::from(&asset.source_path),
    )
    .ok_or("no program target under the playhead")?;
    assert!(target.effects.contains("hue=s=0"), "{}", target.effects);

    let worker = PreviewWorker::new();
    worker.request_program(
        target.path.clone(),
        target.source_time,
        target.evaluated_look(),
        target.timeline_time,
        target.titles.clone(),
        target.canvas,
    );
    let paused = next_frame(&worker)?;
    let playing = PreviewWorker::new();
    playing.request_playback(
        target.path.clone(),
        target.source_time,
        RationalTime::from_integer(30),
        target.static_look(),
        target.timeline_time,
        target.titles.clone(),
        target.canvas,
    );
    let played = next_frame(&playing)?;
    std::fs::remove_file(&output)?;
    std::fs::remove_dir(&directory)?;

    let absolute_error: u64 = exported
        .rgba
        .iter()
        .zip(&paused.rgba)
        .map(|(left, right)| u64::from(left.abs_diff(*right)))
        .sum();
    assert!(
        absolute_error <= u64::try_from(exported.rgba.len())?.saturating_mul(7),
        "paused preview and export differ"
    );
    assert!(colourfulness(&exported.rgba) < 4.0, "export is grey");
    assert!(colourfulness(&paused.rgba) < 4.0, "paused preview is grey");
    assert!(colourfulness(&played.rgba) < 4.0, "playback is grey");
    Ok(())
}

#[test]
#[ignore = "requires PRISM_FFMPEG, PRISM_FFPROBE, and the generated media fixture"]
fn program_playback_decodes_at_each_selected_resolution() -> Result<(), Box<dyn std::error::Error>>
{
    use super::playback_resolution::PlaybackResolution;
    let project = build_through_protocol(&fixture())?;
    let sequence = project
        .sequences
        .values()
        .next()
        .ok_or("missing sequence")?;
    let playhead = RationalTime::new(7, 30)?;
    let worker = PreviewWorker::new();
    for (resolution, divisor) in [
        (PlaybackResolution::Full, 1),
        (PlaybackResolution::Half, 2),
        (PlaybackResolution::Quarter, 4),
    ] {
        let target = program_preview_target(
            &project,
            sequence,
            playhead,
            resolution,
            Some(prism_export::CaptionStyle::default()),
            |asset| PathBuf::from(&asset.source_path),
        )
        .ok_or("missing playback target")?;
        #[allow(clippy::cast_precision_loss)]
        let factor = 1.0 / divisor as f32;
        assert!((target.titles[0].0.font_size - 24.0 * factor).abs() < f32::EPSILON);
        assert!((target.static_transform.position_x - 24.0 * factor).abs() < f32::EPSILON);
        let look = target.static_look();
        worker.request_playback(
            target.path,
            target.source_time,
            project
                .sequence_frame_rate(sequence.id)
                .ok_or("missing frame rate")?,
            look,
            target.timeline_time,
            target.titles,
            target.canvas,
        );
        let frame = next_frame(&worker)?;
        assert_eq!(
            (frame.width, frame.height),
            (CANVAS_WIDTH / divisor, CANVAS_HEIGHT / divisor),
        );
    }
    assert_eq!(
        project
            .sequence_canvas(sequence.id)
            .ok_or("missing canvas")?
            .height,
        CANVAS_HEIGHT
    );
    Ok(())
}

#[test]
fn program_preview_target_follows_a_time_remap() -> Result<(), Box<dyn std::error::Error>> {
    use prism_commands::{Command, CommandEngine};
    use prism_timeline::RetimePoint;
    let s = RationalTime::from_integer;
    let half = RationalTime::new(1, 2)?;
    let (media_id, sequence_id, track_id, clip_id) = (
        MediaAssetId::new(),
        SequenceId::new(),
        TrackId::new(),
        ClipId::new(),
    );
    let point = |t: i64, source: RationalTime| RetimePoint {
        timeline_time: s(t),
        source_time: source,
    };
    let mut project = Project::new("Remap preview");
    CommandEngine::execute_transaction(
        &mut project,
        "Remap",
        vec![
            Command::ImportMedia {
                id: media_id,
                source_path: "clip.mov".to_owned(),
            },
            Command::CreateSequence {
                id: sequence_id,
                name: "Main".to_owned(),
            },
            Command::CreateTrack {
                sequence_id,
                id: track_id,
                kind: prism_project::TrackKind::Video,
            },
            Command::InsertClip {
                sequence_id,
                track_id,
                id: clip_id,
                media_id,
                timeline_start: RationalTime::ZERO,
                source_start: s(1),
                source_duration: s(4),
            },
            // Half speed, a 2 s freeze, then 3.5x.
            Command::SetClipTimeRemap {
                sequence_id,
                track_id,
                clip_id,
                points: Some(vec![
                    point(0, RationalTime::ZERO),
                    point(1, half),
                    point(3, half),
                    point(4, s(4)),
                ]),
            },
        ],
    )?;
    let sequence = &project.sequences[&sequence_id];
    let target = |time| {
        program_preview_target(
            &project,
            sequence,
            time,
            super::playback_resolution::PlaybackResolution::Full,
            None,
            |asset| PathBuf::from(&asset.source_path),
        )
        .ok_or("no program target")
    };
    let ramp = target(half)?;
    assert_eq!(ramp.source_time, RationalTime::new(5, 4)?);
    assert_eq!((ramp.speed, ramp.held), (half, false));
    let frozen = target(s(2))?;
    assert_eq!(frozen.source_time, RationalTime::new(3, 2)?);
    assert!(frozen.held, "a freeze plays like a frame hold");
    let fast = target(RationalTime::new(7, 2)?)?;
    assert_eq!(fast.source_time, RationalTime::new(13, 4)?);
    assert_eq!((fast.speed, fast.held), (RationalTime::new(7, 2)?, false));
    Ok(())
}
