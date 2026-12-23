//! Lining up multicam angles from real files. Opt-in: needs `PRISM_FFMPEG`
//! and `PRISM_FFPROBE`.
//!
//! Two cameras record one scene of irregular sound bursts; the second
//! rolls 1.5 s (45 frames at 29.97) later, with timecode to match. Sync by
//! sound and by timecode both find it.

// The test scene is synthesised from small counts and noise.
#![allow(
    clippy::cast_precision_loss,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss
)]

use prism_media::{
    FfmpegReferenceDecoder, FfprobeInspector, MediaProcessControl, delays_from_sound,
    delays_from_timecode,
};
use prism_timeline::RationalTime;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::AtomicBool;
use std::time::Duration;

type TestResult<T = ()> = Result<T, Box<dyn std::error::Error>>;

fn tool(name: &str) -> TestResult<PathBuf> {
    Ok(PathBuf::from(
        std::env::var_os(name).ok_or(format!("{name} is not set"))?,
    ))
}

/// 20 s of quiet hiss broken by bursts at irregular times, as 48 kHz WAV.
fn scene(path: &Path) -> TestResult {
    const RATE: u32 = 48_000;
    let mut state = 0x9e37_79b9_7f4a_7c15_u64;
    let mut noise = move || {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        (state % 20_000) as f32 / 10_000.0 - 1.0
    };
    let mut samples: Vec<f32> = (0..20 * RATE as usize).map(|_| noise() * 0.01).collect();
    let mut at = 9_000;
    while at + 12_000 < samples.len() {
        let length = 2_400 + (noise().abs() * 7_800.0) as usize;
        for (index, sample) in samples[at..at + length].iter_mut().enumerate() {
            *sample += noise() * 0.6 * (1.0 - index as f32 / length as f32);
        }
        at += 15_000 + (noise().abs() * 54_000.0) as usize;
    }
    let data: Vec<u8> = samples
        .iter()
        .flat_map(|sample| ((sample.clamp(-1.0, 1.0) * 32_767.0) as i16).to_le_bytes())
        .collect();
    let mut wav = Vec::with_capacity(44 + data.len());
    wav.extend_from_slice(b"RIFF");
    wav.extend_from_slice(&(36 + data.len() as u32).to_le_bytes());
    wav.extend_from_slice(b"WAVEfmt ");
    wav.extend_from_slice(&16_u32.to_le_bytes());
    wav.extend_from_slice(&1_u16.to_le_bytes());
    wav.extend_from_slice(&1_u16.to_le_bytes());
    wav.extend_from_slice(&RATE.to_le_bytes());
    wav.extend_from_slice(&(RATE * 2).to_le_bytes());
    wav.extend_from_slice(&2_u16.to_le_bytes());
    wav.extend_from_slice(&16_u16.to_le_bytes());
    wav.extend_from_slice(b"data");
    wav.extend_from_slice(&(data.len() as u32).to_le_bytes());
    wav.extend_from_slice(&data);
    std::fs::write(path, wav)?;
    Ok(())
}

/// A camera that rolled `start` seconds into the scene with `timecode`.
fn camera(ffmpeg: &Path, sound: &Path, start: &str, timecode: &str, path: &Path) -> TestResult {
    let status = Command::new(ffmpeg)
        .args(["-v", "error", "-y", "-f", "lavfi", "-i"])
        .arg("testsrc2=s=160x90:r=30000/1001:d=20")
        .arg("-i")
        .arg(sound)
        .args([
            "-ss",
            start,
            "-t",
            "15",
            "-c:v",
            "mpeg4",
            "-c:a",
            "pcm_s16le",
        ])
        .args(["-timecode", timecode])
        .arg(path)
        .status()?;
    if !status.success() {
        return Err(format!("ffmpeg failed making {}", path.display()).into());
    }
    Ok(())
}

#[test]
#[ignore = "requires PRISM_FFMPEG and PRISM_FFPROBE"]
fn angles_line_up_by_sound_and_by_timecode() -> TestResult {
    let (ffmpeg, ffprobe) = (tool("PRISM_FFMPEG")?, tool("PRISM_FFPROBE")?);
    let work = std::env::temp_dir().join(format!("prism-multicam-sync-{}", std::process::id()));
    std::fs::create_dir_all(&work)?;
    let (sound, wide, close) = (
        work.join("scene.wav"),
        work.join("wide.mov"),
        work.join("close.mov"),
    );
    scene(&sound)?;
    camera(&ffmpeg, &sound, "0", "01:00:00;00", &wide)?;
    camera(&ffmpeg, &sound, "1.5015", "01:00:01;15", &close)?;

    let inspector = FfprobeInspector::new(&ffprobe);
    let metadata = [inspector.inspect(&wide)?, inspector.inspect(&close)?];
    assert_eq!(
        delays_from_timecode(&metadata)?,
        vec![RationalTime::ZERO, RationalTime::new(45 * 1_001, 30_000)?]
    );

    let cancelled = AtomicBool::new(false);
    let delays = delays_from_sound(
        &FfmpegReferenceDecoder::new(&ffmpeg),
        &[wide.as_path(), close.as_path()],
        MediaProcessControl {
            timeout: Duration::from_secs(60),
            cancelled: &cancelled,
        },
    )?;
    assert_eq!(delays[0], RationalTime::ZERO);
    let found = delays[1].as_seconds_f64();
    assert!((found - 1.5015).abs() <= 0.002, "found {found} s");

    // The other way round, the first angle is the late one.
    let delays = delays_from_sound(
        &FfmpegReferenceDecoder::new(&ffmpeg),
        &[close.as_path(), wide.as_path()],
        MediaProcessControl {
            timeout: Duration::from_secs(60),
            cancelled: &cancelled,
        },
    )?;
    assert!(
        (delays[0].as_seconds_f64() - 1.5015).abs() <= 0.002,
        "{delays:?}"
    );
    assert_eq!(delays[1], RationalTime::ZERO);
    std::fs::remove_dir_all(&work)?;
    Ok(())
}
