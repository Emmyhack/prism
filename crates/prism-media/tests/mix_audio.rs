//! Opt-in verification of mix-format audio decoding against real `FFmpeg`.
//!
//! Fixtures are generated into a temporary directory with `PRISM_FFMPEG`.

use prism_media::{
    FfmpegReferenceDecoder, MIX_SAMPLE_RATE, MediaError, MediaProcessControl, MixAudioRequest,
};
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::time::Duration;

type TestResult<T = ()> = Result<T, Box<dyn std::error::Error>>;

const SECONDS: usize = 3;
const RATE: usize = MIX_SAMPLE_RATE as usize;

struct Fixtures {
    directory: PathBuf,
    ffmpeg: std::ffi::OsString,
}

impl Fixtures {
    fn new(name: &str) -> TestResult<Self> {
        let ffmpeg = std::env::var_os("PRISM_FFMPEG").ok_or("PRISM_FFMPEG is not set")?;
        let directory =
            std::env::temp_dir().join(format!("prism-mix-audio-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&directory)?;
        Ok(Self { directory, ffmpeg })
    }

    /// Generates `file` from a lavfi filter graph.
    fn generate(&self, file: &str, graph: &str) -> TestResult<PathBuf> {
        let path = self.directory.join(file);
        let status = std::process::Command::new(&self.ffmpeg)
            .args(["-v", "error", "-y", "-filter_complex", graph])
            .arg(&path)
            .status()?;
        if !status.success() {
            return Err(format!("fixture generation failed for {file}").into());
        }
        Ok(path)
    }

    fn decoder(&self) -> FfmpegReferenceDecoder {
        FfmpegReferenceDecoder::new(&self.ffmpeg)
    }
}

impl Drop for Fixtures {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.directory);
    }
}

fn decode(
    decoder: &FfmpegReferenceDecoder,
    path: &Path,
    source_channels: u32,
    start_frame: u64,
    frames: usize,
    preroll_frames: usize,
) -> Result<Vec<f32>, MediaError> {
    decoder.decode_mix_audio_with_control(
        MixAudioRequest {
            path,
            audio_ordinal: 0,
            source_channels,
            start_frame,
            frames,
            preroll_frames,
            speed: prism_timeline::RationalTime::from_integer(1),
            maintain_pitch: true,
        },
        MediaProcessControl {
            timeout: Duration::from_secs(30),
            cancelled: &AtomicBool::new(false),
        },
    )
}

/// Decodes `SECONDS` one-second windows and joins them.
fn chunked(
    decoder: &FfmpegReferenceDecoder,
    path: &Path,
    source_channels: u32,
) -> TestResult<Vec<f32>> {
    let mut joined = Vec::new();
    for second in 0..SECONDS {
        let start = u64::try_from(second * RATE)?;
        joined.extend(decode(decoder, path, source_channels, start, RATE, 4_800)?);
    }
    Ok(joined)
}

fn peak(samples: impl Iterator<Item = f32>) -> f32 {
    samples.fold(0.0, |peak, sample| peak.max(sample.abs()))
}

#[test]
#[ignore = "requires PRISM_FFMPEG"]
fn mono_44k_source_feeds_both_channels_at_full_level_and_joins_smoothly() -> TestResult {
    let fixtures = Fixtures::new("mono")?;
    // A 440 Hz sine (amplitude 1/8) halved: peak 0.0625.
    let path = fixtures.generate(
        "mono-44k.wav",
        "sine=frequency=440:sample_rate=44100:duration=3,volume=0.5",
    )?;
    let decoder = fixtures.decoder();
    let whole = decode(&decoder, &path, 1, 0, SECONDS * RATE, 0)?;
    assert_eq!(whole.len(), SECONDS * RATE * 2);
    assert!(
        whole
            .chunks_exact(2)
            .all(|frame| frame[0].to_bits() == frame[1].to_bits()),
        "mono is identical in both channels"
    );
    let left_peak = peak(whole.iter().step_by(2).copied());
    assert!(
        (left_peak - 0.0625).abs() < 0.001,
        "mono is not attenuated, peak {left_peak}"
    );

    // Resampled windows decoded separately with preroll join the whole.
    let joined = chunked(&decoder, &path, 1)?;
    assert_eq!(joined.len(), whole.len());
    let worst = whole
        .iter()
        .zip(&joined)
        .map(|(a, b)| (a - b).abs())
        .fold(0.0_f32, f32::max);
    assert!(worst < 1e-4, "chunk joins differ by up to {worst}");
    Ok(())
}

#[test]
#[ignore = "requires PRISM_FFMPEG"]
fn stereo_48k_source_keeps_channels_and_chunks_exactly() -> TestResult {
    let fixtures = Fixtures::new("stereo")?;
    // Left: 440 Hz sine; right: silence.
    let path = fixtures.generate(
        "stereo-48k.wav",
        "sine=frequency=440:sample_rate=48000:duration=3[l];\
         anullsrc=r=48000:cl=mono,atrim=duration=3[r];[l][r]amerge=inputs=2",
    )?;
    let decoder = fixtures.decoder();
    let whole = decode(&decoder, &path, 2, 0, SECONDS * RATE, 0)?;
    assert_eq!(whole.len(), SECONDS * RATE * 2);
    assert!(peak(whole.iter().step_by(2).copied()) > 0.1);
    assert!(peak(whole.iter().skip(1).step_by(2).copied()) < 1e-6);
    assert_eq!(
        chunked(&decoder, &path, 2)?,
        whole,
        "48 kHz windows are bit-identical to one decode"
    );

    // A window past the end returns only the remaining frames.
    let tail = decode(&decoder, &path, 2, 2 * 48_000 + 24_000, RATE, 4_800)?;
    assert_eq!(tail.len(), 24_000 * 2);
    assert_eq!(tail[..], whole[(2 * RATE + 24_000) * 2..]);

    let cancelled = AtomicBool::new(true);
    let result = decoder.decode_mix_audio_with_control(
        MixAudioRequest {
            path: &path,
            audio_ordinal: 0,
            source_channels: 2,
            start_frame: 0,
            frames: RATE,
            preroll_frames: 0,
            speed: prism_timeline::RationalTime::from_integer(1),
            maintain_pitch: true,
        },
        MediaProcessControl {
            timeout: Duration::from_secs(30),
            cancelled: &cancelled,
        },
    );
    assert!(matches!(result, Err(MediaError::OperationCancelled)));
    Ok(())
}

#[test]
#[ignore = "requires PRISM_FFMPEG and the generated media fixture"]
fn aac_windows_inside_and_after_the_priming_delay_align_with_one_decode() -> TestResult {
    let ffmpeg = std::env::var_os("PRISM_FFMPEG").ok_or("PRISM_FFMPEG is not set")?;
    let fixture =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/media/av-ntsc-48k.mp4");
    let decoder = FfmpegReferenceDecoder::new(ffmpeg);
    // The fixture's audio is one second of mono AAC with 1,024 priming samples.
    let whole = decode(&decoder, &fixture, 1, 0, RATE, 0)?;
    assert_eq!(whole.len(), RATE * 2);
    for start in [1_usize, 480, 1_023, 1_024, 1_200, 4_800, 24_000] {
        let window = decode(&decoder, &fixture, 1, u64::try_from(start)?, 4_800, 4_800)?;
        assert_eq!(window.len(), 4_800 * 2, "window at {start}");
        let worst = window
            .iter()
            .zip(&whole[start * 2..])
            .map(|(a, b)| (a - b).abs())
            .fold(0.0_f32, f32::max);
        assert!(worst < 1e-4, "window at {start} differs by {worst}");
    }
    Ok(())
}
