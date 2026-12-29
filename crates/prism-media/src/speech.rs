//! Local speech recognition with whisper.cpp (`docs/QUESTIONS.md`,
//! "Transcription"). Audio never leaves the machine: `whisper-cli` reads a
//! 16 kHz mono WAV and a model file on disk and writes timed SRT.

use crate::MediaError;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

/// Largest transcript read back (hours of speech fit well within it).
pub const MAX_TRANSCRIPT_BYTES: u64 = 16 << 20;

/// Runs whisper.cpp's command-line recogniser with one model.
#[derive(Clone, Debug)]
pub struct WhisperTranscriber {
    executable: PathBuf,
    model: PathBuf,
    translate: bool,
}

fn failed(message: impl Into<String>) -> MediaError {
    MediaError::Transcription {
        message: message.into(),
    }
}

impl WhisperTranscriber {
    /// A transcriber running `executable` (`whisper-cli`) with the ggml model
    /// file `model`.
    #[must_use]
    pub fn new(executable: impl Into<PathBuf>, model: impl Into<PathBuf>) -> Self {
        Self {
            executable: executable.into(),
            model: model.into(),
            translate: false,
        }
    }

    /// The same recogniser, translating what is said into English when
    /// `translate` is set (whisper.cpp's `--translate`). Translation needs a
    /// multilingual model; English-only models (`.en`) cannot do it.
    #[must_use]
    pub const fn translating(mut self, translate: bool) -> Self {
        self.translate = translate;
        self
    }

    /// Whether the recogniser translates into English.
    #[must_use]
    pub const fn translates(&self) -> bool {
        self.translate
    }

    /// The whisper.cpp task flags: `-tr` when translating.
    fn task_arguments(&self) -> &'static [&'static str] {
        if self.translate { &["-tr"] } else { &[] }
    }

    /// Transcribes `wav` (16 kHz mono 16-bit PCM) and returns SRT text whose
    /// times count from the start of the file. `language` is a whisper
    /// language code or `auto`. Intermediate files go in `work`, which must
    /// exist. Stops early when `cancelled` is set.
    ///
    /// # Errors
    ///
    /// Returns [`MediaError::Transcription`] when the model is missing, the
    /// recogniser fails or its output is unreadable, and
    /// [`MediaError::ProxyCancelled`] when cancelled.
    pub fn transcribe(
        &self,
        wav: &Path,
        language: &str,
        work: &Path,
        cancelled: &AtomicBool,
    ) -> Result<String, MediaError> {
        if !self.model.is_file() {
            return Err(failed(format!(
                "the speech model {} is missing",
                self.model.display()
            )));
        }
        let base = work.join("transcript");
        let log_path = work.join("whisper.log");
        let log = fs::File::create(&log_path)?;
        let threads = std::thread::available_parallelism().map_or(4, usize::from);
        let mut child = Command::new(&self.executable)
            .arg("-np")
            .arg("-t")
            .arg(threads.to_string())
            .arg("-l")
            .arg(language)
            .args(self.task_arguments())
            .arg("-m")
            .arg(&self.model)
            .arg("-f")
            .arg(wav)
            .arg("-osrt")
            // Full JSON as well, for each word's timing.
            .arg("-ojf")
            .arg("-of")
            .arg(&base)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(log)
            .spawn()
            .map_err(|error| {
                failed(if error.kind() == std::io::ErrorKind::NotFound {
                    format!(
                        "{} was not found; install whisper.cpp (on macOS: brew install \
                         whisper-cpp) or set PRISM_WHISPER",
                        self.executable.display()
                    )
                } else {
                    format!("could not start {}: {error}", self.executable.display())
                })
            })?;
        let status = loop {
            if cancelled.load(Ordering::Acquire) {
                let _ = child.kill();
                let _ = child.wait();
                return Err(MediaError::ProxyCancelled);
            }
            if let Some(status) = child.try_wait()? {
                break status;
            }
            std::thread::sleep(Duration::from_millis(20));
        };
        if !status.success() {
            let log = fs::read_to_string(&log_path).unwrap_or_default();
            let last = log.lines().rev().find(|line| !line.trim().is_empty());
            return Err(failed(last.unwrap_or("the recogniser stopped").trim()));
        }
        let output = base.with_extension("srt");
        let size = fs::metadata(&output)
            .map_err(|_| failed("the recogniser wrote no transcript"))?
            .len();
        if size > MAX_TRANSCRIPT_BYTES {
            return Err(failed("the transcript is too large"));
        }
        Ok(fs::read_to_string(output)?)
    }
}

/// One recognised word, timed in milliseconds from the start of the audio.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RecognisedWord {
    /// When the word starts.
    pub start_ms: i64,
    /// When it ends, at or after `start_ms`.
    pub end_ms: i64,
    /// The word with any punctuation that follows it.
    pub text: String,
}

/// The words of the last transcript written in `work` by
/// [`WhisperTranscriber::transcribe`], from whisper.cpp's full JSON; empty
/// when there is none (older whisper.cpp builds) or it is unreadable.
#[must_use]
pub fn recognised_words(work: &Path) -> Vec<RecognisedWord> {
    let path = work.join("transcript.json");
    let small = fs::metadata(&path).is_ok_and(|meta| meta.len() <= MAX_TRANSCRIPT_BYTES * 4);
    if !small {
        return Vec::new();
    }
    fs::read_to_string(path).map_or_else(|_| Vec::new(), |json| parse_words(&json))
}

/// Words from whisper.cpp's `-ojf` JSON: tokens starting with a space start
/// a word, the rest (word pieces, punctuation) join the word before, and
/// special tokens such as `[_BEG_]` are skipped.
#[must_use]
pub fn parse_words(json: &str) -> Vec<RecognisedWord> {
    let Ok(value) = serde_json::from_str::<serde_json::Value>(json) else {
        return Vec::new();
    };
    let tokens = value
        .get("transcription")
        .and_then(serde_json::Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|segment| segment.get("tokens")?.as_array())
        .flatten();
    let mut words: Vec<RecognisedWord> = Vec::new();
    for token in tokens {
        let text = token
            .get("text")
            .and_then(serde_json::Value::as_str)
            .unwrap_or("");
        if text.starts_with("[_") || text.trim().is_empty() {
            continue;
        }
        let offsets = token.get("offsets");
        let time = |key: &str| offsets?.get(key)?.as_i64();
        let (Some(start), Some(end)) = (time("from"), time("to")) else {
            continue;
        };
        match words.last_mut() {
            Some(word) if !text.starts_with(' ') => {
                word.text.push_str(text);
                word.end_ms = word.end_ms.max(end);
            }
            _ => words.push(RecognisedWord {
                start_ms: start,
                end_ms: end.max(start),
                text: text.trim().to_owned(),
            }),
        }
    }
    words
}

/// Where there is sound in a recording, in 10 ms frames, used to place
/// cues where speech is: whisper starts a cue at the start of the audio it
/// was given even when the first words come later.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SpeechActivity {
    frames: Vec<bool>,
}

/// Frames quieter than this (RMS, dBFS) count as silence.
const SILENCE_DBFS: f64 = -42.0;
/// Frame length in seconds.
const FRAME_SECONDS: f64 = 0.01;
/// Kept around speech so cues don't clip the first and last sounds.
const PAD_SECONDS: f64 = 0.15;

/// The rate and samples of a 16-bit mono PCM WAV file.
///
/// # Errors
///
/// Returns [`MediaError::Transcription`] when the file is not 16-bit mono
/// PCM WAV, and I/O errors.
pub(crate) fn read_wav16(path: &Path) -> Result<(u32, Vec<i16>), MediaError> {
    let bytes = fs::read(path)?;
    let invalid = || failed("the speech audio is not 16-bit mono WAV");
    if bytes.get(..4) != Some(b"RIFF") || bytes.get(8..12) != Some(b"WAVE") {
        return Err(invalid());
    }
    let (mut at, mut rate, mut data) = (12, None, None);
    while let Some(header) = bytes.get(at..at + 8) {
        let size = u32::from_le_bytes([header[4], header[5], header[6], header[7]]);
        let size = usize::try_from(size).map_err(|_| invalid())?;
        let body = bytes.get(at + 8..at + 8 + size).unwrap_or(&bytes[at + 8..]);
        match &header[..4] {
            b"fmt " => {
                let field = |range: std::ops::Range<usize>| body.get(range).ok_or_else(invalid);
                let format = field(0..2)?;
                let channels = field(2..4)?;
                let bits = field(14..16)?;
                if format != [1, 0] || channels != [1, 0] || bits != [16, 0] {
                    return Err(invalid());
                }
                let r = field(4..8)?;
                rate = Some(u32::from_le_bytes([r[0], r[1], r[2], r[3]]));
            }
            b"data" => data = Some(body),
            _ => {}
        }
        at += 8 + size + size % 2;
    }
    let (Some(rate), Some(data)) = (rate, data) else {
        return Err(invalid());
    };
    let samples: Vec<i16> = data
        .chunks_exact(2)
        .map(|pair| i16::from_le_bytes([pair[0], pair[1]]))
        .collect();
    Ok((rate, samples))
}

impl SpeechActivity {
    /// Activity of mono 16-bit `samples` at `rate` Hz.
    #[must_use]
    pub fn from_samples(samples: &[i16], rate: u32) -> Self {
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let frame = ((f64::from(rate) * FRAME_SECONDS) as usize).max(1);
        let threshold = 10_f64.powf(SILENCE_DBFS / 20.0) * f64::from(i16::MAX);
        let frames = samples
            .chunks(frame)
            .map(|chunk| {
                let energy: f64 = chunk.iter().map(|&s| f64::from(s) * f64::from(s)).sum();
                #[allow(clippy::cast_precision_loss)]
                let rms = (energy / chunk.len() as f64).sqrt();
                rms >= threshold
            })
            .collect();
        Self { frames }
    }

    /// Activity of a 16-bit mono PCM WAV file such as
    /// `render_sequence_speech_wav` writes.
    ///
    /// # Errors
    ///
    /// Returns [`MediaError::Transcription`] when the file is not 16-bit mono
    /// PCM WAV, and I/O errors.
    pub fn from_wav(path: &Path) -> Result<Self, MediaError> {
        let (rate, samples) = read_wav16(path)?;
        Ok(Self::from_samples(&samples, rate))
    }

    /// How many seconds have sound.
    #[must_use]
    pub fn active_seconds(&self) -> f64 {
        #[allow(clippy::cast_precision_loss)]
        let frames = self.frames.iter().filter(|&&frame| frame).count() as f64;
        frames * FRAME_SECONDS
    }

    /// The part of `start..end` (seconds) that has sound, padded slightly
    /// and kept inside `start..end`; `None` when it is all silence.
    #[must_use]
    pub fn trim(&self, start: f64, end: f64) -> Option<(f64, f64)> {
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let index =
            |seconds: f64| ((seconds / FRAME_SECONDS).max(0.0) as usize).min(self.frames.len());
        let (first, last) = (
            index(start),
            index((end / FRAME_SECONDS).ceil() * FRAME_SECONDS),
        );
        let active = self.frames.get(first..last)?;
        let on = active.iter().position(|&frame| frame)?;
        let off = active.iter().rposition(|&frame| frame)?;
        #[allow(clippy::cast_precision_loss)]
        let seconds = |frame: usize| (first + frame) as f64 * FRAME_SECONDS;
        Some((
            (seconds(on) - PAD_SECONDS).max(start),
            (seconds(off + 1) + PAD_SECONDS).min(end),
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn work(name: &str) -> Result<PathBuf, std::io::Error> {
        let work = std::env::temp_dir().join(format!("prism-speech-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&work);
        fs::create_dir_all(&work)?;
        Ok(work)
    }

    /// A stand-in recogniser: a shell script that writes a fixed SRT where
    /// `-of` says, or fails, as `body` decides.
    #[cfg(unix)]
    fn fake(work: &Path, body: &str) -> Result<PathBuf, std::io::Error> {
        use std::os::unix::fs::PermissionsExt;
        let script = work.join("whisper-cli");
        fs::write(
            &script,
            format!(
                "#!/bin/sh\nwhile [ $# -gt 0 ]; do if [ \"$1\" = -of ]; then out=\"$2\"; fi; shift; done\n{body}\n"
            ),
        )?;
        fs::set_permissions(&script, fs::Permissions::from_mode(0o755))?;
        Ok(script)
    }

    #[cfg(unix)]
    #[test]
    fn reads_the_transcript_and_reports_failures() -> Result<(), Box<dyn std::error::Error>> {
        let work = work("fake")?;
        let model = work.join("model.bin");
        fs::write(&model, b"model")?;
        let never = AtomicBool::new(false);
        let script = fake(
            &work,
            "printf '1\\n00:00:00,000 --> 00:00:01,500\\n Hello\\n' > \"$out.srt\"",
        )?;
        let srt = WhisperTranscriber::new(&script, &model).transcribe(
            &work.join("audio.wav"),
            "auto",
            &work,
            &never,
        )?;
        assert!(srt.contains("00:00:01,500") && srt.contains("Hello"));

        let script = fake(&work, "echo 'error: failed to read audio' >&2; exit 3")?;
        let error = WhisperTranscriber::new(&script, &model)
            .transcribe(&work.join("audio.wav"), "auto", &work, &never)
            .err()
            .ok_or("a failing recogniser succeeded")?;
        assert!(
            error.to_string().contains("failed to read audio"),
            "{error}"
        );

        let absent = WhisperTranscriber::new(work.join("no-whisper-cli"), &model)
            .transcribe(&work.join("audio.wav"), "auto", &work, &never)
            .err()
            .ok_or("a missing recogniser succeeded")?;
        assert!(
            absent.to_string().contains("install whisper.cpp"),
            "{absent}"
        );

        let missing = WhisperTranscriber::new(&script, work.join("nope.bin"))
            .transcribe(&work.join("audio.wav"), "auto", &work, &never)
            .err()
            .ok_or("a missing model succeeded")?;
        assert!(missing.to_string().contains("nope.bin"), "{missing}");

        let script = fake(&work, "sleep 30")?;
        let cancelled = AtomicBool::new(true);
        assert!(matches!(
            WhisperTranscriber::new(&script, &model).transcribe(
                &work.join("audio.wav"),
                "auto",
                &work,
                &cancelled
            ),
            Err(MediaError::ProxyCancelled)
        ));
        fs::remove_dir_all(work)?;
        Ok(())
    }

    #[cfg(unix)]
    #[test]
    fn translation_asks_whisper_for_english() -> Result<(), Box<dyn std::error::Error>> {
        use std::os::unix::fs::PermissionsExt;
        let work = work("translate")?;
        let model = work.join("model.bin");
        fs::write(&model, b"model")?;
        let script = work.join("whisper-cli");
        let arguments = work.join("arguments.txt");
        fs::write(
            &script,
            format!(
                "#!/bin/sh\necho \"$@\" > '{}'\nwhile [ $# -gt 0 ]; do if [ \"$1\" = -of ]; \
                 then out=\"$2\"; fi; shift; done\nprintf '1\\n00:00:00,000 --> \
                 00:00:01,000\\n Hello\\n' > \"$out.srt\"\n",
                arguments.display()
            ),
        )?;
        fs::set_permissions(&script, fs::Permissions::from_mode(0o755))?;
        let never = AtomicBool::new(false);
        let plain = WhisperTranscriber::new(&script, &model);
        assert!(!plain.translates());
        plain.transcribe(&work.join("audio.wav"), "fr", &work, &never)?;
        assert!(!fs::read_to_string(&arguments)?.contains(" -tr "));
        let english = plain.translating(true);
        assert!(english.translates());
        english.transcribe(&work.join("audio.wav"), "fr", &work, &never)?;
        assert!(fs::read_to_string(&arguments)?.contains("-l fr -tr "));
        let _ = fs::remove_dir_all(&work);
        Ok(())
    }

    #[test]
    fn words_join_their_pieces_and_skip_special_tokens() {
        let json = r#"{"transcription": [
            {"text": " Hello, world", "tokens": [
                {"text": "[_BEG_]", "offsets": {"from": 0, "to": 0}},
                {"text": " Hel", "offsets": {"from": 0, "to": 200}},
                {"text": "lo", "offsets": {"from": 200, "to": 400}},
                {"text": ",", "offsets": {"from": 400, "to": 420}},
                {"text": " world", "offsets": {"from": 500, "to": 900}},
                {"text": "[_TT_45]", "offsets": {"from": 900, "to": 900}}
            ]}
        ]}"#;
        let words = parse_words(json);
        let summary: Vec<_> = words
            .iter()
            .map(|word| (word.text.as_str(), word.start_ms, word.end_ms))
            .collect();
        assert_eq!(summary, [("Hello,", 0, 420), ("world", 500, 900)]);
        assert!(parse_words("not json").is_empty());
        assert!(recognised_words(Path::new("/nowhere")).is_empty());
    }

    #[test]
    fn activity_trims_cues_to_the_sound_inside_them() -> Result<(), Box<dyn std::error::Error>> {
        // 1 s silence, 1 s tone, 1 s silence at 16 kHz.
        let rate = 16_000;
        let mut samples = vec![0_i16; 48_000];
        for (index, sample) in samples[16_000..32_000].iter_mut().enumerate() {
            #[allow(clippy::cast_precision_loss, clippy::cast_possible_truncation)]
            let value = ((index as f64) * 0.1).sin() * 8_000.0;
            #[allow(clippy::cast_possible_truncation)]
            {
                *sample = value as i16;
            }
        }
        let activity = SpeechActivity::from_samples(&samples, rate);
        let (start, end) = activity.trim(0.0, 3.0).ok_or("no sound found")?;
        assert!((start - 0.85).abs() < 0.02, "start {start}");
        assert!((end - 2.15).abs() < 0.02, "end {end}");
        // Trimming never leaves the cue, and silence gives nothing.
        assert_eq!(activity.trim(1.5, 1.8), Some((1.5, 1.8)));
        assert_eq!(activity.trim(2.5, 3.0), None);
        assert_eq!(activity.trim(5.0, 6.0), None);

        // The same through a WAV file.
        let work = work("activity")?;
        let path = work.join("tone.wav");
        let mut wav = Vec::new();
        let data_len = u32::try_from(samples.len() * 2)?;
        wav.extend_from_slice(b"RIFF");
        wav.extend_from_slice(&(36 + data_len).to_le_bytes());
        wav.extend_from_slice(b"WAVEfmt ");
        wav.extend_from_slice(&16_u32.to_le_bytes());
        wav.extend_from_slice(&[1, 0, 1, 0]);
        wav.extend_from_slice(&rate.to_le_bytes());
        wav.extend_from_slice(&(rate * 2).to_le_bytes());
        wav.extend_from_slice(&[2, 0, 16, 0]);
        wav.extend_from_slice(b"data");
        wav.extend_from_slice(&data_len.to_le_bytes());
        for sample in &samples {
            wav.extend_from_slice(&sample.to_le_bytes());
        }
        fs::write(&path, &wav)?;
        assert_eq!(SpeechActivity::from_wav(&path)?, activity);
        fs::write(&path, b"RIFF0000WAVEjunk")?;
        assert!(SpeechActivity::from_wav(&path).is_err());
        fs::remove_dir_all(work)?;
        Ok(())
    }
}
