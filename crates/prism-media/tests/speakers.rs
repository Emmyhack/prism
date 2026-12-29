//! Speaker identification on real speech (#720): two different voices
//! spoken by the macOS `say` command, alternating, are told apart, and one
//! voice throughout stays one speaker. Opt-in: needs `PRISM_FFMPEG` and
//! `say`; without `say` it reports that and passes.

use prism_media::identify_speakers;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::process::Command;

type TestResult<T = ()> = Result<T, Box<dyn std::error::Error>>;

/// Speaks `line` in `voice` into a 16 kHz mono WAV; false without `say`.
fn speak(ffmpeg: &Path, voice: &str, line: &str, out: &Path) -> TestResult<bool> {
    let aiff = out.with_extension("aiff");
    let said = Command::new("say")
        .args(["-v", voice, "-o"])
        .arg(&aiff)
        .arg(line)
        .status();
    if !said.is_ok_and(|status| status.success()) {
        return Ok(false);
    }
    let status = Command::new(ffmpeg)
        .args(["-v", "error", "-y", "-i"])
        .arg(&aiff)
        .args(["-ac", "1", "-ar", "16000", "-c:a", "pcm_s16le"])
        .arg(out)
        .status()?;
    Ok(status.success())
}

/// Joins `parts` with half a second of silence after each, returning the
/// joined file and each part's (start, end) in seconds.
fn join(ffmpeg: &Path, parts: &[PathBuf], out: &Path) -> TestResult<Vec<(f64, f64)>> {
    let mut stretches = Vec::new();
    let mut at = 0.0;
    let mut inputs = Vec::new();
    for part in parts {
        let (_, samples) = read(part)?;
        #[allow(clippy::cast_precision_loss)]
        let length = samples as f64 / 16_000.0;
        stretches.push((at, at + length));
        at += length + 0.5;
        inputs.push(part.clone());
    }
    let mut command = Command::new(ffmpeg);
    command.args(["-v", "error", "-y"]);
    for input in &inputs {
        command.arg("-i").arg(input);
    }
    let mut pads = String::new();
    let mut joined = String::new();
    for index in 0..inputs.len() {
        let _ = write!(pads, "[{index}:a]apad=pad_dur=0.5[p{index}];");
        let _ = write!(joined, "[p{index}]");
    }
    command
        .arg("-filter_complex")
        .arg(format!(
            "{pads}{joined}concat=n={}:v=0:a=1[out]",
            inputs.len()
        ))
        .args([
            "-map",
            "[out]",
            "-ac",
            "1",
            "-ar",
            "16000",
            "-c:a",
            "pcm_s16le",
        ])
        .arg(out);
    assert!(command.status()?.success(), "could not join the speech");
    Ok(stretches)
}

/// The sample count of a 16-bit mono WAV (data chunk size / 2).
fn read(path: &Path) -> TestResult<(u32, usize)> {
    let bytes = std::fs::read(path)?;
    let mut at = 12;
    while let Some(header) = bytes.get(at..at + 8) {
        let size = u32::from_le_bytes([header[4], header[5], header[6], header[7]]) as usize;
        if &header[..4] == b"data" {
            return Ok((16_000, size.min(bytes.len() - at - 8) / 2));
        }
        at += 8 + size + size % 2;
    }
    Err("no data chunk".into())
}

#[test]
#[ignore = "requires PRISM_FFMPEG and the macOS say command"]
fn two_real_voices_are_told_apart() -> TestResult {
    let ffmpeg = PathBuf::from(std::env::var_os("PRISM_FFMPEG").ok_or("PRISM_FFMPEG is not set")?);
    let folder = std::env::temp_dir().join(format!("prism-speakers-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(&folder)?;
    let lines = [
        (
            "Daniel",
            "Good morning, and welcome to the programme about rivers.",
        ),
        (
            "Samantha",
            "Thanks for having me, I have been looking forward to this.",
        ),
        (
            "Daniel",
            "Tell us how the flooding changed the valley last spring.",
        ),
        (
            "Samantha",
            "The water rose quickly and the farms lost most of their crops.",
        ),
        (
            "Daniel",
            "That must have been a very difficult time for everyone.",
        ),
    ];
    let mut parts = Vec::new();
    for (index, (voice, line)) in lines.iter().enumerate() {
        let part = folder.join(format!("part{index}.wav"));
        if !speak(&ffmpeg, voice, line, &part)? {
            eprintln!("skipped: the say command or the {voice} voice is unavailable");
            return Ok(());
        }
        parts.push(part);
    }
    let both = folder.join("both.wav");
    let stretches = join(&ffmpeg, &parts, &both)?;
    assert_eq!(identify_speakers(&both, &stretches)?, vec![0, 1, 0, 1, 0]);

    let daniel: Vec<PathBuf> = [0, 2, 4]
        .iter()
        .map(|&index| parts[index].clone())
        .collect();
    let one = folder.join("one.wav");
    let stretches = join(&ffmpeg, &daniel, &one)?;
    assert_eq!(identify_speakers(&one, &stretches)?, vec![0, 0, 0]);
    std::fs::remove_dir_all(&folder)?;
    Ok(())
}
