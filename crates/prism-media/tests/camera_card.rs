//! Camera cards (`docs/QUESTIONS.md`, "Camera card ingest"). Opt-in: needs
//! `PRISM_FFMPEG` and `PRISM_FFPROBE`.
//!
//! A three-second recording is split the way a `GoPro` splits one (chapters
//! that each start from zero) and the way an AVCHD camera does (transport
//! stream parts whose timing runs on), beside a separate AVCHD recording and
//! a file that cannot be read. The card must list one recording per take,
//! mark the broken one, join each split take into one three-second movie
//! without re-encoding, and copy the card with every file checked.

use prism_media::{
    FfprobeInspector, IngestRequest, StreamKind, find_card_root, ingest_card, join_recording,
    probe_part, read_card, settle_card,
};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::AtomicBool;

type TestResult<T = ()> = Result<T, Box<dyn std::error::Error>>;

fn tool(name: &str) -> TestResult<PathBuf> {
    Ok(PathBuf::from(
        std::env::var_os(name).ok_or(format!("{name} is not set"))?,
    ))
}

fn run(command: &mut Command) -> TestResult {
    let output = command.output()?;
    if !output.status.success() {
        return Err(String::from_utf8_lossy(&output.stderr).into_owned().into());
    }
    Ok(())
}

/// Splits a `seconds`-long test picture with sound into one-second parts
/// named by `pattern` in `folder`, in `format`.
fn split(
    ffmpeg: &Path,
    folder: &Path,
    pattern: &str,
    format: &str,
    first: u32,
    reset: bool,
) -> TestResult {
    std::fs::create_dir_all(folder)?;
    run(Command::new(ffmpeg)
        .args(["-v", "error", "-y", "-f", "lavfi", "-i"])
        .arg("testsrc2=s=160x90:r=30:d=3")
        .args(["-f", "lavfi", "-i", "sine=f=440:d=3"])
        .args(["-c:v", "mpeg2video", "-g", "15", "-c:a", "aac", "-shortest"])
        .args([
            "-f",
            "segment",
            "-segment_time",
            "1",
            "-segment_format",
            format,
        ])
        .args(["-segment_start_number", &first.to_string()])
        .args(["-reset_timestamps", if reset { "1" } else { "0" }])
        .arg(folder.join(pattern)))
}

fn seconds(ffprobe: &Path, movie: &Path) -> TestResult<f64> {
    let metadata = FfprobeInspector::new(ffprobe).inspect(movie)?;
    Ok(metadata
        .duration
        .ok_or("the joined movie has no duration")?
        .as_seconds_f64())
}

#[test]
#[ignore = "requires PRISM_FFMPEG and PRISM_FFPROBE"]
fn split_recordings_are_found_joined_and_copied() -> TestResult {
    let ffmpeg = tool("PRISM_FFMPEG")?;
    let ffprobe = tool("PRISM_FFPROBE")?;
    let nonce = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)?
        .as_nanos();
    let root =
        std::env::temp_dir().join(format!("prism-card-media-{}-{nonce}", std::process::id()));
    let card = root.join("UNTITLED");
    let gopro = card.join("DCIM/100GOPRO");
    split(&ffmpeg, &gopro, "GX%02d0001.MP4", "mp4", 1, true)?;
    let stream = card.join("PRIVATE/AVCHD/BDMV/STREAM");
    split(&ffmpeg, &stream, "%05d.MTS", "mpegts", 0, false)?;
    // A separate take recorded afterwards starts its own timing.
    run(Command::new(&ffmpeg)
        .args(["-v", "error", "-y", "-f", "lavfi", "-i"])
        .arg("testsrc2=s=160x90:r=30:d=1")
        .args(["-c:v", "mpeg2video", "-f", "mpegts"])
        .arg(stream.join("00003.MTS")))?;
    std::fs::create_dir_all(card.join("DCIM/100MEDIA"))?;
    std::fs::write(card.join("DCIM/100MEDIA/BROKEN.MP4"), b"not a movie")?;

    assert_eq!(find_card_root(&stream), Some(card.clone()));
    let never = AtomicBool::new(false);
    let mut found = read_card(&card)?;
    settle_card(&mut found, &mut |part| {
        probe_part(&ffprobe, part, &never).map_err(|error| error.to_string())
    });
    let summary: Vec<(&str, usize, bool)> = found
        .recordings
        .iter()
        .map(|recording| {
            (
                recording.name.as_str(),
                recording.parts.len(),
                recording.complete(),
            )
        })
        .collect();
    assert_eq!(
        summary,
        [
            ("00000", 3, true),
            ("00003", 1, true),
            ("GX010001", 3, true),
            ("BROKEN", 1, false)
        ]
    );
    let broken = found.recordings[3].problem.clone().unwrap_or_default();
    assert!(broken.starts_with("BROKEN.MP4 cannot be read"), "{broken}");

    let joined = root.join("joined");
    std::fs::create_dir_all(&joined)?;
    for index in [0, 2] {
        let mut recording = found.recordings[index].clone();
        recording.details.model = Some("Test Camera".into());
        let output = joined.join(format!("{}.mov", recording.name));
        join_recording(&ffmpeg, &recording, &output, &never)?;
        let length = seconds(&ffprobe, &output)?;
        assert!(
            (length - 3.0).abs() < 0.15,
            "{}: {length} s",
            recording.name
        );
        let metadata = FfprobeInspector::new(&ffprobe).inspect(&output)?;
        assert_eq!(metadata.camera.model.as_deref(), Some("Test Camera"));
        let kinds: Vec<bool> = metadata
            .streams
            .iter()
            .map(|stream| matches!(stream.kind, StreamKind::Video(_)))
            .collect();
        assert!(kinds.contains(&true), "{}: no picture", recording.name);
        assert!(kinds.contains(&false), "{}: no sound", recording.name);
        assert!(
            join_recording(&ffmpeg, &recording, &output, &never).is_err(),
            "an existing movie is never replaced"
        );
    }

    let outcome = ingest_card(
        &IngestRequest {
            card: found.clone(),
            selected: None,
            destination: root.join("Footage"),
        },
        &mut |_, _| {},
        &never,
    )?;
    assert_eq!(outcome.verified, 8);
    assert!(outcome.failed.is_empty());
    let copied = &outcome.recordings[2];
    assert!(copied.parts[0].starts_with(root.join("Footage/UNTITLED")));
    let output = joined.join("from copy.mov");
    join_recording(&ffmpeg, copied, &output, &never)?;
    assert!((seconds(&ffprobe, &output)? - 3.0).abs() < 0.15);
    std::fs::remove_dir_all(root)?;
    Ok(())
}
