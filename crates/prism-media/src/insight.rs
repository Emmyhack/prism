//! Media intelligence on this computer (`docs/QUESTIONS.md`, "Media
//! intelligence search"): what a media file shows and says, for search.
//! `FFmpeg` samples three frames as a tiny colour grid (the visual signature)
//! and the first minutes of sound; whisper.cpp, when a model is chosen,
//! transcribes the speech. Nothing leaves the machine.

use crate::{MediaError, SpeechActivity, WhisperTranscriber};
use serde::{Deserialize, Serialize};
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::atomic::AtomicBool;

/// Version of the analysis; older results are redone.
pub const INSIGHT_VERSION: u32 = 1;
/// Grid side of each sampled frame.
pub const GRID: usize = 8;
/// Frames sampled across the media, at these fractions of its length.
pub const SAMPLES: [f64; 3] = [0.1, 0.5, 0.9];
/// Sound analysed, from the start (seconds).
pub const SOUND_SECONDS: u32 = 600;
/// Bytes in a visual signature: RGB for each grid cell of each sample.
pub const SIGNATURE_BYTES: usize = GRID * GRID * 3 * SAMPLES.len();

/// What analysis found in one media file.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct MediaInsight {
    /// [`INSIGHT_VERSION`] when made.
    pub version: u32,
    /// Sampled frames as RGB grids, or empty for media without pictures.
    pub signature: Vec<u8>,
    /// Seconds with sound in the analysed audio.
    pub sound_seconds: f64,
    /// Seconds of audio analysed; zero for media without sound.
    pub audio_seconds: f64,
    /// What is said, as whisper.cpp heard it; empty without a model or
    /// speech.
    pub transcript: String,
    /// Whether a transcript was attempted.
    pub transcribed: bool,
}

impl MediaInsight {
    /// Words describing the pictures and sound, for search: brightness,
    /// colourfulness, the main colour, and sound, silence or speech.
    #[must_use]
    pub fn tags(&self) -> Vec<&'static str> {
        let mut tags = visual_tags(&self.signature);
        if self.audio_seconds > 0.0 {
            if !self.transcript.trim().is_empty() {
                tags.push("speech");
            }
            tags.push(if self.sound_seconds >= 0.5 {
                "sound"
            } else {
                "silent"
            });
        }
        tags
    }

    /// Whether `query` (lower case) is in the transcript or the tags.
    #[must_use]
    pub fn matches(&self, query: &str) -> bool {
        self.transcript.to_lowercase().contains(query)
            || self.tags().iter().any(|tag| tag.contains(query))
    }
}

/// How different two visual signatures look: 0 is identical, 1 is as far
/// apart as colours go; `None` unless both have pictures.
#[must_use]
pub fn visual_distance(a: &[u8], b: &[u8]) -> Option<f64> {
    if a.len() != SIGNATURE_BYTES || b.len() != SIGNATURE_BYTES {
        return None;
    }
    let total: f64 = a
        .iter()
        .zip(b)
        .map(|(x, y)| (f64::from(*x) - f64::from(*y)).powi(2))
        .sum();
    #[allow(clippy::cast_precision_loss)]
    let cells = SIGNATURE_BYTES as f64;
    Some((total / cells).sqrt() / 255.0)
}

/// Hue name for a hue angle in degrees.
fn hue_name(hue: f64) -> &'static str {
    match hue {
        h if !(15.0..345.0).contains(&h) => "red",
        h if h < 45.0 => "orange",
        h if h < 70.0 => "yellow",
        h if h < 160.0 => "green",
        h if h < 200.0 => "cyan",
        h if h < 260.0 => "blue",
        h if h < 300.0 => "purple",
        _ => "pink",
    }
}

/// (hue degrees, saturation 0–1, lightness 0–1) of an RGB cell.
fn hsl(rgb: &[u8]) -> (f64, f64, f64) {
    let [r, g, b] = [rgb[0], rgb[1], rgb[2]].map(|c| f64::from(c) / 255.0);
    let (max, min) = (r.max(g).max(b), r.min(g).min(b));
    let light = f64::midpoint(max, min);
    let chroma = max - min;
    if chroma <= f64::EPSILON {
        return (0.0, 0.0, light);
    }
    let saturation = chroma / (1.0 - (2.0 * light - 1.0).abs()).max(f64::EPSILON);
    let hue = if (max - r).abs() <= f64::EPSILON {
        60.0 * ((g - b) / chroma).rem_euclid(6.0)
    } else if (max - g).abs() <= f64::EPSILON {
        60.0 * ((b - r) / chroma + 2.0)
    } else {
        60.0 * ((r - g) / chroma + 4.0)
    };
    (hue, saturation.min(1.0), light)
}

/// Brightness ("dark", "bright"), "colourful" or "monochrome", and the main
/// colour of a visual signature.
#[must_use]
pub fn visual_tags(signature: &[u8]) -> Vec<&'static str> {
    if signature.len() != SIGNATURE_BYTES {
        return Vec::new();
    }
    let cells: Vec<(f64, f64, f64)> = signature.chunks_exact(3).map(hsl).collect();
    #[allow(clippy::cast_precision_loss)]
    let count = cells.len() as f64;
    let light = cells.iter().map(|cell| cell.2).sum::<f64>() / count;
    let saturation = cells.iter().map(|cell| cell.1).sum::<f64>() / count;
    let mut tags = Vec::new();
    if light < 0.25 {
        tags.push("dark");
    } else if light > 0.65 {
        tags.push("bright");
    }
    if saturation < 0.12 {
        tags.push("monochrome");
        return tags;
    }
    if saturation > 0.45 {
        tags.push("colourful");
    }
    // The hue holding most of the saturated, visible cells.
    let mut votes: Vec<(&'static str, f64)> = Vec::new();
    for (hue, sat, lit) in cells {
        if sat < 0.2 || !(0.12..0.92).contains(&lit) {
            continue;
        }
        let name = hue_name(hue);
        match votes.iter_mut().find(|vote| vote.0 == name) {
            Some(vote) => vote.1 += sat,
            None => votes.push((name, sat)),
        }
    }
    if let Some((name, _)) = votes.into_iter().max_by(|a, b| a.1.total_cmp(&b.1)) {
        tags.push(name);
    }
    tags
}

/// One sampled frame at `seconds`, as a [`GRID`]×[`GRID`] RGB grid.
fn grid_at(ffmpeg: &Path, source: &Path, seconds: f64) -> Result<Vec<u8>, MediaError> {
    let output = Command::new(ffmpeg)
        .args(["-v", "error", "-nostdin", "-ss"])
        .arg(format!("{seconds:.3}"))
        .arg("-i")
        .arg(source)
        .args(["-frames:v", "1", "-vf"])
        .arg(format!("scale={GRID}:{GRID}:flags=area"))
        .args(["-f", "rawvideo", "-pix_fmt", "rgb24", "-"])
        .stdin(Stdio::null())
        .output()?;
    if !output.status.success() || output.stdout.len() != GRID * GRID * 3 {
        return Err(MediaError::Decoder {
            status: output.status.code().unwrap_or(-1),
            stderr: String::from_utf8_lossy(&output.stderr).trim().to_owned(),
        });
    }
    Ok(output.stdout)
}

/// The visual signature of `source` (`duration` seconds long; zero for a
/// still), or empty when it has no pictures.
fn signature(ffmpeg: &Path, source: &Path, duration: f64) -> Vec<u8> {
    let mut signature = Vec::with_capacity(SIGNATURE_BYTES);
    for fraction in SAMPLES {
        match grid_at(ffmpeg, source, duration.max(0.0) * fraction) {
            Ok(grid) => signature.extend(grid),
            Err(_) => return Vec::new(),
        }
    }
    signature
}

/// Writes the first [`SOUND_SECONDS`] of `source`'s sound as 16 kHz mono
/// WAV; false when it has no sound.
fn sound_wav(ffmpeg: &Path, source: &Path, wav: &Path) -> Result<bool, MediaError> {
    let status = Command::new(ffmpeg)
        .args(["-v", "error", "-nostdin", "-y", "-i"])
        .arg(source)
        .args(["-t", &SOUND_SECONDS.to_string()])
        .args(["-vn", "-ac", "1", "-ar", "16000", "-c:a", "pcm_s16le"])
        .arg(wav)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()?;
    Ok(status.success() && wav.metadata().is_ok_and(|meta| meta.len() > 44))
}

/// The spoken text of SRT cues, without numbers, timings or bracketed
/// sound descriptions such as `[MUSIC]`.
fn srt_words(srt: &str) -> String {
    srt.lines()
        .map(str::trim)
        .filter(|line| {
            let numbering = line.chars().all(|c| c.is_ascii_digit());
            let described = (line.starts_with('[') && line.ends_with(']'))
                || (line.starts_with('(') && line.ends_with(')'));
            !(line.is_empty() || line.contains("-->") || numbering || described)
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// Settings for [`analyse`].
pub struct InsightRequest<'a> {
    /// `ffmpeg` executable.
    pub ffmpeg: &'a Path,
    /// Media file to analyse.
    pub source: &'a Path,
    /// Its length in seconds (zero for stills).
    pub duration: f64,
    /// whisper.cpp and a language code, to transcribe speech.
    pub speech: Option<(&'a WhisperTranscriber, &'a str)>,
    /// An existing folder for working files.
    pub work: &'a Path,
}

/// Analyses one media file.
///
/// # Errors
///
/// Returns [`MediaError::ProxyCancelled`] when cancelled, and transcription
/// failures. Media without pictures or sound is not an error.
pub fn analyse(
    request: &InsightRequest<'_>,
    cancelled: &AtomicBool,
) -> Result<MediaInsight, MediaError> {
    let mut insight = MediaInsight {
        version: INSIGHT_VERSION,
        signature: signature(request.ffmpeg, request.source, request.duration),
        ..MediaInsight::default()
    };
    if cancelled.load(std::sync::atomic::Ordering::Acquire) {
        return Err(MediaError::ProxyCancelled);
    }
    let wav = request.work.join("insight.wav");
    if sound_wav(request.ffmpeg, request.source, &wav)? {
        let activity = SpeechActivity::from_wav(&wav)?;
        insight.sound_seconds = activity.active_seconds();
        let bytes = wav.metadata()?.len().saturating_sub(44);
        #[allow(clippy::cast_precision_loss)]
        let seconds = bytes as f64 / 32_000.0;
        insight.audio_seconds = seconds;
        if let Some((whisper, language)) = request.speech
            && insight.sound_seconds >= 0.5
        {
            let srt = whisper.transcribe(&wav, language, request.work, cancelled)?;
            insight.transcript = srt_words(&srt);
            insight.transcribed = true;
        }
    }
    let _ = std::fs::remove_file(&wav);
    Ok(insight)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn flat(rgb: [u8; 3]) -> Vec<u8> {
        rgb.repeat(SIGNATURE_BYTES / 3)
    }

    #[test]
    fn tags_name_brightness_colour_and_sound() {
        assert_eq!(visual_tags(&flat([10, 10, 12])), vec!["dark", "monochrome"]);
        assert_eq!(
            visual_tags(&flat([230, 230, 230])),
            vec!["bright", "monochrome"]
        );
        assert_eq!(visual_tags(&flat([30, 60, 220])), vec!["colourful", "blue"]);
        assert_eq!(
            visual_tags(&flat([40, 170, 60])),
            vec!["colourful", "green"]
        );
        assert!(visual_tags(&[1, 2, 3]).is_empty());
        let insight = MediaInsight {
            signature: flat([200, 40, 40]),
            audio_seconds: 4.0,
            sound_seconds: 3.0,
            transcript: "Welcome to the harbour".to_owned(),
            ..MediaInsight::default()
        };
        assert_eq!(insight.tags(), vec!["colourful", "red", "speech", "sound"]);
        assert!(insight.matches("harbour") && insight.matches("red"));
        assert!(!insight.matches("forest"));
        let quiet = MediaInsight {
            audio_seconds: 4.0,
            ..MediaInsight::default()
        };
        assert_eq!(quiet.tags(), vec!["silent"]);
    }

    #[test]
    fn srt_words_keep_only_what_is_said() {
        let srt = "1\n00:00:00,000 --> 00:00:02,000\n[MUSIC]\n\n2\n00:00:02,000 --> \
                   00:00:04,000\n Welcome aboard.\n\n3\n00:00:04,000 --> 00:00:05,000\n\
                   Mind the 3 steps\n";
        assert_eq!(srt_words(srt), "Welcome aboard. Mind the 3 steps");
    }

    #[test]
    fn distance_is_zero_for_the_same_look_and_grows_apart() -> Result<(), &'static str> {
        let blue = flat([30, 60, 220]);
        let navy = flat([20, 40, 160]);
        let red = flat([220, 40, 30]);
        let same = visual_distance(&blue, &blue).ok_or("distance")?;
        let near = visual_distance(&blue, &navy).ok_or("distance")?;
        let far = visual_distance(&blue, &red).ok_or("distance")?;
        assert!(same.abs() < f64::EPSILON && near < far && far <= 1.0);
        assert_eq!(visual_distance(&blue, &[]), None);
        Ok(())
    }
}
