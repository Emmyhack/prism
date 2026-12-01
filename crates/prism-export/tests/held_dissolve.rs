//! A dissolve between two untrimmed clips holds the outgoing clip's last
//! frame: neither clip has media beyond the cut, as with freshly imported
//! clips. Opt-in: needs `PRISM_FFMPEG` and `PRISM_FFPROBE`.

use prism_core::{ClipId, MediaAssetId, SequenceId, TrackId, TransitionId};
use prism_export::{BasicMp4Exporter, SequenceMp4ExportRequest};
use prism_project::{
    Clip, ClipTransform, MediaAsset, Project, Sequence, SequenceCanvas, Track, TrackKind,
    Transition, TransitionAlignment, TransitionKind,
};
use prism_timeline::RationalTime;
use std::path::{Path, PathBuf};
use std::process::Command;

type TestResult<T = ()> = Result<T, Box<dyn std::error::Error>>;

fn solid(ffmpeg: &Path, folder: &Path, colour: &str) -> TestResult<PathBuf> {
    let path = folder.join(format!("{colour}.mp4"));
    let status = Command::new(ffmpeg)
        .args(["-v", "error", "-y", "-f", "lavfi", "-i"])
        .arg(format!("color=c={colour}:size=320x180:rate=30:duration=2"))
        .args(["-c:v", "libx264", "-pix_fmt", "yuv420p"])
        .arg(&path)
        .status()?;
    if !status.success() {
        return Err(format!("could not generate {colour}").into());
    }
    Ok(path)
}

/// The centre pixel of the frame at `seconds`, as RGB.
fn pixel(ffmpeg: &Path, file: &Path, seconds: f64) -> TestResult<[u8; 3]> {
    let output = Command::new(ffmpeg)
        .args(["-v", "error", "-ss", &format!("{seconds}"), "-i"])
        .arg(file)
        .args([
            "-frames:v",
            "1",
            "-vf",
            "crop=2:2",
            "-f",
            "rawvideo",
            "-pix_fmt",
            "rgb24",
            "-",
        ])
        .output()?;
    match output.stdout.get(..3) {
        Some([red, green, blue]) => Ok([*red, *green, *blue]),
        _ => Err(format!("no frame at {seconds}s").into()),
    }
}

fn clip(id: ClipId, media_id: MediaAssetId, start: i64) -> Clip {
    Clip {
        speed: prism_project::NORMAL_SPEED,
        id,
        media_id,
        timeline_start: RationalTime::from_integer(start),
        source_start: RationalTime::ZERO,
        source_duration: RationalTime::from_integer(2),
        transform: ClipTransform::default(),
    }
}

#[test]
#[ignore = "requires PRISM_FFMPEG and PRISM_FFPROBE"]
fn a_dissolve_between_untrimmed_clips_holds_the_last_frame() -> TestResult {
    let ffmpeg = PathBuf::from(std::env::var_os("PRISM_FFMPEG").ok_or("PRISM_FFMPEG is not set")?);
    let ffprobe =
        PathBuf::from(std::env::var_os("PRISM_FFPROBE").ok_or("PRISM_FFPROBE is not set")?);
    let folder = std::env::temp_dir().join(format!("prism-held-dissolve-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir(&folder)?;
    let (red, blue) = (
        solid(&ffmpeg, &folder, "red")?,
        solid(&ffmpeg, &folder, "blue")?,
    );
    let (red_id, blue_id) = (MediaAssetId::new(), MediaAssetId::new());
    let (first, second) = (ClipId::new(), ClipId::new());
    let sequence_id = SequenceId::new();
    let mut project = Project::new("Held dissolve");
    for (id, path) in [(red_id, &red), (blue_id, &blue)] {
        project.media.insert(
            id,
            MediaAsset {
                id,
                source_path: path.to_string_lossy().into_owned(),
                proxy_path: None,
                proxy_source_fingerprint: None,
            },
        );
    }
    project.sequences.insert(
        sequence_id,
        Sequence {
            id: sequence_id,
            name: "Main".to_owned(),
            markers: Vec::new(),
            // Both clips use their whole files, so nothing exists after the
            // red clip's end: Studio starts the dissolve at the cut.
            transitions: vec![Transition {
                id: TransitionId::new(),
                outgoing_clip: first,
                incoming_clip: second,
                duration: RationalTime::new(1, 2)?,
                alignment: TransitionAlignment::StartAtCut,
                kind: TransitionKind::Dissolve,
            }],
            titles: Vec::new(),
            tracks: vec![Track {
                id: TrackId::new(),
                kind: TrackKind::Video,
                clips: vec![clip(first, red_id, 0), clip(second, blue_id, 2)],
                locked: false,
                visible: true,
                muted: false,
            }],
        },
    );
    project.validate()?;
    project.set_sequence_canvas(sequence_id, SequenceCanvas::new(320, 180)?)?;
    let output = folder.join("held.mp4");
    BasicMp4Exporter::new(&ffmpeg, &ffprobe).export_sequence(
        &project,
        sequence_id,
        &SequenceMp4ExportRequest {
            width: 320,
            height: 180,
            frame_rate: RationalTime::new(30, 1)?,
            video_bitrate_kbps: 1_000,
            audio_bitrate_kbps: 192,
            output: output.clone(),
        },
    )?;
    let redness = |[r, _, b]: [u8; 3]| i32::from(r) - i32::from(b);
    // Red before the cut, a red/blue blend halfway through the dissolve,
    // blue after it.
    let before = pixel(&ffmpeg, &output, 1.8)?;
    let during = pixel(&ffmpeg, &output, 2.25)?;
    let after = pixel(&ffmpeg, &output, 3.0)?;
    assert!(redness(before) > 150, "red before the cut: {before:?}");
    assert!(
        redness(during).abs() < 100 && during[0] > 60 && during[2] > 60,
        "a blend: {during:?}"
    );
    assert!(redness(after) < -150, "blue after: {after:?}");
    std::fs::remove_dir_all(folder)?;
    Ok(())
}
