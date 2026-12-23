//! Stabilise (`docs/QUESTIONS.md`, "Stabilise") on real media: a still test
//! picture seen through a crop window that jitters frame by frame is
//! analysed (the measured path follows the known jitter), then exported
//! with Stabilise, which must take most of the jitter out. Opt-in: needs
//! `PRISM_FFMPEG` and `PRISM_FFPROBE`.

use prism_commands::{Command, CommandEngine};
use prism_core::{ClipId, MediaAssetId, SequenceId, TrackId};
use prism_effects::GrayFrame;
use prism_effects::stabilise::estimate_motion;
use prism_export::{BasicMp4Exporter, SequenceMp4ExportRequest, analyse_stabilisation};
use prism_project::{Project, SequenceCanvas, TrackKind, VideoEffect, VideoEffectKind};
use prism_timeline::RationalTime;
use std::path::{Path, PathBuf};
use std::process::Command as Process;

type TestResult<T = ()> = Result<T, Box<dyn std::error::Error>>;

fn tool(name: &str) -> TestResult<PathBuf> {
    Ok(PathBuf::from(
        std::env::var_os(name).ok_or(format!("{name} is not set"))?,
    ))
}

/// The crop window's left edge on frame `n` of the shaky clip, in source
/// pixels (the top moves with [`jitter_y`]).
#[allow(clippy::cast_precision_loss)]
fn jitter_x(n: usize) -> f64 {
    (80.0 + 24.0 * (n as f64 * 2.1).sin()).floor()
}

#[allow(clippy::cast_precision_loss)]
fn jitter_y(n: usize) -> f64 {
    (45.0 + 16.0 * (n as f64 * 2.7).cos()).floor()
}

/// 90 frames at 30 fps of a 640 × 360 window jittering over a still
/// 800 × 450 picture.
fn shaky(ffmpeg: &Path, path: &Path) -> TestResult {
    let status = Process::new(ffmpeg)
        .args(["-v", "error", "-y", "-f", "lavfi", "-i"])
        .arg(
            "testsrc2=s=800x450:r=30:d=1,trim=end_frame=1,loop=loop=89:size=1:start=0,\
             setpts=N/30/TB,crop=640:360:x='floor(80+24*sin(n*2.1))':y='floor(45+16*cos(n*2.7))'",
        )
        .args([
            "-frames:v",
            "90",
            "-c:v",
            "libx264",
            "-pix_fmt",
            "yuv420p",
            "-qp",
            "4",
        ])
        .arg(path)
        .status()?;
    if status.success() {
        Ok(())
    } else {
        Err("could not make the shaky clip".into())
    }
}

/// Every frame of `file` at 320 × 180 grey.
fn frames(ffmpeg: &Path, file: &Path) -> TestResult<Vec<Vec<u8>>> {
    let output = Process::new(ffmpeg)
        .args(["-v", "error", "-i"])
        .arg(file)
        .args([
            "-vf",
            "scale=320:180:flags=area,format=gray",
            "-f",
            "rawvideo",
            "-",
        ])
        .output()?;
    Ok(output
        .stdout
        .chunks_exact(320 * 180)
        .map(<[u8]>::to_vec)
        .collect())
}

/// The mean movement between neighbouring frames, in 320-wide pixels,
/// over frames `range` (away from the ends, where the picture's edge may
/// show).
fn mean_movement(frames: &[Vec<u8>], range: std::ops::Range<usize>) -> TestResult<f32> {
    let mut total = 0.0;
    let mut count = 0.0;
    for index in range {
        let motion = estimate_motion(
            GrayFrame::new(320, 180, &frames[index])?,
            GrayFrame::new(320, 180, &frames[index + 1])?,
        )?;
        total += motion.dx.hypot(motion.dy);
        count += 1.0;
    }
    Ok(total / count)
}

fn project(media_path: &Path) -> TestResult<(Project, SequenceId, MediaAssetId)> {
    let mut project = Project::new("Steady");
    let (media, sequence_id, track, clip) = (
        MediaAssetId::new(),
        SequenceId::new(),
        TrackId::new(),
        ClipId::new(),
    );
    CommandEngine::execute_transaction(
        &mut project,
        "Build",
        vec![
            Command::ImportMedia {
                id: media,
                source_path: media_path.to_string_lossy().into_owned(),
            },
            Command::CreateSequence {
                id: sequence_id,
                name: "Main".to_owned(),
            },
            Command::CreateTrack {
                sequence_id,
                id: track,
                kind: TrackKind::Video,
            },
            Command::InsertClip {
                sequence_id,
                track_id: track,
                id: clip,
                media_id: media,
                timeline_start: RationalTime::ZERO,
                source_start: RationalTime::ZERO,
                source_duration: RationalTime::from_integer(3),
            },
            Command::SetClipEffects {
                sequence_id,
                track_id: track,
                clip_id: clip,
                effects: vec![VideoEffect::new(VideoEffectKind::Stabilise {
                    smoothing: 1.0,
                    crop: 1.0,
                })],
            },
        ],
    )?;
    project.set_sequence_canvas(sequence_id, SequenceCanvas::new(640, 360)?)?;
    Ok((project, sequence_id, media))
}

#[test]
#[ignore = "requires PRISM_FFMPEG and PRISM_FFPROBE"]
fn stabilise_follows_the_shake_and_takes_it_out() -> TestResult {
    let (ffmpeg, ffprobe) = (tool("PRISM_FFMPEG")?, tool("PRISM_FFPROBE")?);
    let folder = std::env::temp_dir().join(format!("prism-stabilise-{}", std::process::id()));
    std::fs::create_dir_all(&folder)?;
    let source = folder.join("shaky.mp4");
    shaky(&ffmpeg, &source)?;

    // The analysis follows the window: moving it right moves the picture
    // left, at half size in the 320-wide analysis.
    let cache = folder.join("cache");
    let analysis = analyse_stabilisation((&ffmpeg, &ffprobe), &source, Some(&cache), None, |_| {})?;
    // The second time it comes from the cache, the same.
    let again = analyse_stabilisation((&ffmpeg, &ffprobe), &source, Some(&cache), None, |_| {})?;
    assert_eq!(again, analysis);
    assert_eq!(std::fs::read_dir(&cache)?.count(), 1);
    assert_eq!((analysis.width, analysis.height), (320, 180));
    assert_eq!(analysis.path.len(), 90);
    assert_eq!(analysis.frame_duration, RationalTime::new(1, 30)?);
    // Each step between frames is measured to under a pixel; the path, a
    // sum of steps, may drift a little, which smoothing does not mind.
    let expected = |n: usize| {
        (
            -(jitter_x(n) - jitter_x(0)) / 2.0,
            -(jitter_y(n) - jitter_y(0)) / 2.0,
        )
    };
    let mut worst: (f64, f64) = (0.0, 0.0);
    for n in 1..analysis.path.len() {
        let (now, before) = (analysis.path[n], analysis.path[n - 1]);
        let (want, wanted_before) = (expected(n), expected(n - 1));
        let step_error = (f64::from(now[0] - before[0]) - (want.0 - wanted_before.0))
            .hypot(f64::from(now[1] - before[1]) - (want.1 - wanted_before.1));
        let drift = (f64::from(now[0]) - want.0).hypot(f64::from(now[1]) - want.1);
        worst = (worst.0.max(step_error), worst.1.max(drift));
        assert!(
            (now[2] - before[2]).abs() < 0.006,
            "frame {n} turned: {now:?} after {before:?}"
        );
    }
    assert!(
        worst.0 < 0.9 && worst.1 < 5.0,
        "worst step error and drift: {worst:?}"
    );

    // Exported with Stabilise (analysed by the export itself), the picture
    // barely moves.
    let (project, sequence_id, media) = project(&source)?;
    assert!(project.stabilisation_analysis(media).is_none());
    let output = folder.join("steady.mp4");
    BasicMp4Exporter::new(&ffmpeg, &ffprobe).export_sequence_with_control(
        &project,
        sequence_id,
        &SequenceMp4ExportRequest {
            width: 640,
            height: 360,
            frame_rate: RationalTime::new(30, 1)?,
            video_bitrate_kbps: 8_000,
            audio_bitrate_kbps: 192,
            output: output.clone(),
        },
        None,
        |_| {},
    )?;
    let before = mean_movement(&frames(&ffmpeg, &source)?, 10..79)?;
    let after = mean_movement(&frames(&ffmpeg, &output)?, 10..79)?;
    assert!(before > 8.0, "the source shakes: {before}");
    assert!(after < before * 0.25, "stabilised {after} against {before}");
    std::fs::remove_dir_all(&folder)?;
    Ok(())
}
