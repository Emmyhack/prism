//! Keyframed motion during continuous Program playback (`docs/QUESTIONS.md`,
//! "Keyframed visual motion during continuous playback"): a clip whose
//! position, scale, rotation and opacity are keyframed plays through one
//! continuous decoder, each frame finished with the transform at that frame,
//! and matches export frame by frame.

use super::{PreviewWorker, program_preview_target};
use prism_commands::{Command, CommandEngine};
use prism_core::{ClipId, MediaAssetId, SequenceId, TrackId};
use prism_project::{AnimatedProperty, KeyframeInterpolation, Project, SequenceCanvas, TrackKind};
use prism_timeline::RationalTime;
use std::path::PathBuf;

type TestResult<T = ()> = Result<T, Box<dyn std::error::Error>>;

const WIDTH: u32 = 320;
const HEIGHT: u32 = 180;

/// One 0.9 s clip of the fixture whose position, scale, rotation and
/// opacity move linearly from its start to 0.8 s.
fn moving_clip(media: &std::path::Path) -> TestResult<(Project, SequenceId)> {
    let (media_id, sequence_id, track_id, clip_id) = (
        MediaAssetId::new(),
        SequenceId::new(),
        TrackId::new(),
        ClipId::new(),
    );
    let mut commands = vec![
        Command::ImportMedia {
            id: media_id,
            source_path: media.to_string_lossy().into_owned(),
        },
        Command::CreateSequence {
            id: sequence_id,
            name: "Main".to_owned(),
        },
        Command::SetSequenceCanvas {
            sequence_id,
            canvas: SequenceCanvas::new(WIDTH, HEIGHT)?,
        },
        Command::CreateTrack {
            sequence_id,
            id: track_id,
            kind: TrackKind::Video,
        },
        Command::InsertClip {
            sequence_id,
            track_id,
            id: clip_id,
            media_id,
            timeline_start: RationalTime::ZERO,
            source_start: RationalTime::ZERO,
            source_duration: RationalTime::new(9, 10)?,
        },
    ];
    for (property, from, to) in [
        (AnimatedProperty::PositionX, 0.0, 60.0),
        (AnimatedProperty::PositionY, 0.0, -20.0),
        (AnimatedProperty::ScaleX, 1.0, 0.6),
        (AnimatedProperty::ScaleY, 1.0, 0.6),
        (AnimatedProperty::Rotation, 0.0, 25.0),
        (AnimatedProperty::Opacity, 1.0, 0.5),
    ] {
        for (time, value) in [(RationalTime::ZERO, from), (RationalTime::new(4, 5)?, to)] {
            commands.push(Command::SetClipKeyframe {
                sequence_id,
                track_id,
                clip_id,
                property,
                time,
                value,
                interpolation: KeyframeInterpolation::Linear,
            });
        }
    }
    let mut project = Project::new("Playback motion");
    CommandEngine::execute_transaction(&mut project, "Build", commands)?;
    Ok((project, sequence_id))
}

/// Waits up to five seconds for the worker's next frame.
fn next_frame(worker: &PreviewWorker) -> TestResult<prism_media::DecodedVideoFrame> {
    let started = std::time::Instant::now();
    loop {
        if let Some(result) = worker.poll_decoded() {
            return Ok(result?.0);
        }
        if started.elapsed() > std::time::Duration::from_secs(5) {
            return Err("playback exceeded five seconds".into());
        }
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
}

fn mean_difference(left: &[u8], right: &[u8]) -> f64 {
    let total: u64 = left
        .iter()
        .zip(right)
        .map(|(a, b)| u64::from(a.abs_diff(*b)))
        .sum();
    #[allow(clippy::cast_precision_loss)]
    let mean = total as f64 / left.len().max(1) as f64;
    mean
}

#[test]
#[ignore = "requires PRISM_FFMPEG, PRISM_FFPROBE, and the generated media fixture"]
fn keyframed_clips_animate_during_playback_as_in_export() -> TestResult {
    let ffmpeg = PathBuf::from(std::env::var_os("PRISM_FFMPEG").ok_or("PRISM_FFMPEG is not set")?);
    let ffprobe =
        PathBuf::from(std::env::var_os("PRISM_FFPROBE").ok_or("PRISM_FFPROBE is not set")?);
    let fixture =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/media/av-ntsc-48k.mp4");
    let (project, sequence_id) = moving_clip(&fixture)?;
    let sequence = &project.sequences[&sequence_id];
    let directory =
        std::env::temp_dir().join(format!("prism-playback-motion-{}", sequence_id.as_uuid()));
    std::fs::create_dir(&directory)?;
    let output = directory.join("motion.mp4");
    let frame_rate = RationalTime::from_integer(30);
    prism_export::BasicMp4Exporter::new(&ffmpeg, &ffprobe).export_sequence(
        &project,
        sequence_id,
        &prism_export::SequenceMp4ExportRequest {
            width: WIDTH,
            height: HEIGHT,
            frame_rate,
            video_bitrate_kbps: 4_000,
            audio_bitrate_kbps: 192,
            output: output.clone(),
        },
    )?;
    let decoder = prism_media::FfmpegReferenceDecoder::new(&ffmpeg);
    // One worker plays the 26 exported frames in order, as Studio requests
    // them.
    let worker = PreviewWorker::new();
    let mut played = Vec::new();
    let started = std::time::Instant::now();
    for frame in 0..26 {
        let time = RationalTime::new(frame, 30)?;
        let target = program_preview_target(
            &project,
            sequence,
            time,
            super::playback_resolution::PlaybackResolution::Full,
            None,
            |asset| PathBuf::from(&asset.source_path),
        )
        .ok_or("no clip under the playhead")?;
        assert!(target.animated_transform && !target.animated_effects);
        worker.request_playback(
            target.path.clone(),
            target.source_time,
            frame_rate,
            target.static_look(),
            target.timeline_time,
            Vec::new(),
            target.canvas,
        );
        played.push((time, next_frame(&worker)?));
    }
    let elapsed = started.elapsed();
    let mut worst: f64 = 0.0;
    for (time, frame) in &played {
        let exported = decoder.decode_video_frame_rgba(&output, 0, *time, WIDTH, HEIGHT)?;
        let mean = mean_difference(&exported.rgba, &frame.rgba);
        worst = worst.max(mean);
        // The keyframed preview/export tolerance (`docs/FEATURE_STATUS.md`).
        assert!(
            mean <= 6.0,
            "playback at {time:?} differs from export by {mean:.2}"
        );
    }
    // The clip really moves: its first and last played frames differ.
    assert!(mean_difference(&played[0].1.rgba, &played[25].1.rgba) > 20.0);
    println!(
        "26 played frames in {:.0} ms; worst mean difference from export {worst:.2}",
        elapsed.as_secs_f64() * 1000.0
    );
    std::fs::remove_file(&output)?;
    std::fs::remove_dir(&directory)?;
    Ok(())
}

/// Frame times of continuous playback at 1080p for a still clip and the
/// same clip keyframed, for `docs/PERFORMANCE_BASELINES.md`.
#[test]
#[ignore = "benchmark; run in release with PRISM_FFMPEG, PRISM_FFPROBE and --nocapture"]
fn keyframed_playback_frame_times_at_1080p() -> TestResult {
    let ffmpeg = PathBuf::from(std::env::var_os("PRISM_FFMPEG").ok_or("PRISM_FFMPEG is not set")?);
    let directory = std::env::temp_dir().join(format!(
        "prism-motion-bench-{}",
        SequenceId::new().as_uuid()
    ));
    std::fs::create_dir(&directory)?;
    let source = directory.join("source.mp4");
    let status = std::process::Command::new(&ffmpeg)
        .args([
            "-v",
            "error",
            "-f",
            "lavfi",
            "-i",
            "testsrc2=size=1920x1080:rate=30",
        ])
        .args([
            "-t", "5", "-c:v", "libx264", "-preset", "veryfast", "-pix_fmt", "yuv420p",
        ])
        .arg(&source)
        .status()?;
    if !status.success() {
        return Err("could not generate the 1080p source".into());
    }
    for keyframed in [false, true] {
        let (mut project, sequence_id) = moving_clip(&source)?;
        let canvas = SequenceCanvas::new(1920, 1080)?;
        project.set_sequence_canvas(sequence_id, canvas)?;
        if !keyframed {
            let clip_id = project.sequences[&sequence_id].tracks[0].clips[0].id;
            project.set_clip_keyframes(clip_id, Vec::new());
        }
        let sequence = &project.sequences[&sequence_id];
        let worker = PreviewWorker::new();
        let mut times = Vec::new();
        for frame in 0..26 {
            let time = RationalTime::new(frame, 30)?;
            let target = program_preview_target(
                &project,
                sequence,
                time,
                super::playback_resolution::PlaybackResolution::Full,
                None,
                |asset| PathBuf::from(&asset.source_path),
            )
            .ok_or("no clip under the playhead")?;
            let started = std::time::Instant::now();
            worker.request_playback(
                target.path.clone(),
                target.source_time,
                RationalTime::from_integer(30),
                target.static_look(),
                target.timeline_time,
                Vec::new(),
                target.canvas,
            );
            next_frame(&worker)?;
            times.push(started.elapsed().as_secs_f64() * 1000.0);
        }
        // The first frame opens the decoder; the rest are steady playback.
        let steady = &times[1..];
        #[allow(clippy::cast_precision_loss)]
        let mean = steady.iter().sum::<f64>() / steady.len() as f64;
        let worst = steady.iter().copied().fold(0.0, f64::max);
        println!(
            "keyframed={keyframed}: first frame {:.1} ms, then mean {mean:.1} ms, worst {worst:.1} ms",
            times[0]
        );
    }
    std::fs::remove_dir_all(&directory)?;
    Ok(())
}
