//! Media intelligence on real files. Opt-in: needs `PRISM_FFMPEG`.
//!
//! A blue clip with a tone is tagged blue and sound, a green silent clip
//! green and silent, and the two blue clips look closer than blue and green.

use prism_media::{InsightRequest, MediaInsight, analyse_media, visual_distance};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::AtomicBool;

type TestResult<T = ()> = Result<T, Box<dyn std::error::Error>>;

fn ffmpeg() -> TestResult<PathBuf> {
    Ok(PathBuf::from(
        std::env::var_os("PRISM_FFMPEG").ok_or("PRISM_FFMPEG is not set")?,
    ))
}

fn clip(ffmpeg: &Path, path: &Path, colour: &str, audio: &str) -> TestResult {
    let status = Command::new(ffmpeg)
        .args(["-v", "error", "-y", "-f", "lavfi", "-i"])
        .arg(format!("color=c={colour}:s=160x90:r=30:d=2"))
        .args(["-f", "lavfi", "-i", audio])
        .args([
            "-shortest",
            "-c:v",
            "libx264",
            "-pix_fmt",
            "yuv420p",
            "-c:a",
            "aac",
        ])
        .arg(path)
        .status()?;
    if !status.success() {
        return Err("could not generate a clip".into());
    }
    Ok(())
}

fn insight(ffmpeg: &Path, source: &Path, work: &Path) -> TestResult<MediaInsight> {
    let request = InsightRequest {
        ffmpeg,
        source,
        duration: 2.0,
        speech: None,
        work,
    };
    Ok(analyse_media(&request, &AtomicBool::new(false))?)
}

#[test]
#[ignore = "requires PRISM_FFMPEG"]
fn clips_are_tagged_and_compared_by_look() -> TestResult {
    let ffmpeg = ffmpeg()?;
    let work = std::env::temp_dir().join(format!("prism-insight-{}", std::process::id()));
    std::fs::create_dir_all(&work)?;
    let (blue, navy, green) = (
        work.join("blue.mp4"),
        work.join("navy.mp4"),
        work.join("green.mp4"),
    );
    let tone = "sine=f=440:r=48000:d=2";
    let quiet = "anullsrc=r=48000:cl=mono:d=2";
    clip(&ffmpeg, &blue, "0x1e3cdc", tone)?;
    clip(&ffmpeg, &navy, "0x1428a0", tone)?;
    clip(&ffmpeg, &green, "0x28aa3c", quiet)?;
    let blue = insight(&ffmpeg, &blue, &work)?;
    let navy = insight(&ffmpeg, &navy, &work)?;
    let green = insight(&ffmpeg, &green, &work)?;
    let _ = std::fs::remove_dir_all(&work);

    assert!(blue.tags().contains(&"blue"), "{:?}", blue.tags());
    assert!(blue.tags().contains(&"sound"), "{:?}", blue.tags());
    assert!(green.tags().contains(&"green"), "{:?}", green.tags());
    assert!(green.tags().contains(&"silent"), "{:?}", green.tags());
    assert!(!blue.transcribed && blue.transcript.is_empty());
    let near = visual_distance(&blue.signature, &navy.signature).ok_or("no signature")?;
    let far = visual_distance(&blue.signature, &green.signature).ok_or("no signature")?;
    assert!(near < far, "{near} < {far}");
    Ok(())
}

/// What is said in a file is found by its words. Also needs
/// `PRISM_WHISPER`, `PRISM_WHISPER_MODEL` and the macOS `say` command;
/// without them it reports that and passes.
#[test]
#[ignore = "requires PRISM_FFMPEG, PRISM_WHISPER and PRISM_WHISPER_MODEL"]
fn spoken_words_are_found() -> TestResult {
    let ffmpeg = ffmpeg()?;
    let variable = |name| std::env::var_os(name).filter(|value| !value.is_empty());
    let (Some(whisper), Some(model)) = (variable("PRISM_WHISPER"), variable("PRISM_WHISPER_MODEL"))
    else {
        eprintln!("skipped: PRISM_WHISPER and PRISM_WHISPER_MODEL are not set");
        return Ok(());
    };
    let work = std::env::temp_dir().join(format!("prism-insight-speech-{}", std::process::id()));
    std::fs::create_dir_all(&work)?;
    let spoken = work.join("spoken.aiff");
    let said = Command::new("say")
        .arg("-o")
        .arg(&spoken)
        .arg("The quick brown fox jumps over the lazy dog.")
        .status();
    if !said.is_ok_and(|status| status.success()) {
        eprintln!("skipped: the say command is unavailable");
        return Ok(());
    }
    let whisper = prism_media::WhisperTranscriber::new(whisper, model);
    let request = InsightRequest {
        ffmpeg: &ffmpeg,
        source: &spoken,
        duration: 3.0,
        speech: Some((&whisper, "en")),
        work: &work,
    };
    let found = analyse_media(&request, &AtomicBool::new(false))?;
    let _ = std::fs::remove_dir_all(&work);
    assert!(found.transcribed && found.signature.is_empty());
    assert!(found.matches("lazy dog"), "{:?}", found.transcript);
    assert!(found.tags().contains(&"speech"), "{:?}", found.tags());
    Ok(())
}
