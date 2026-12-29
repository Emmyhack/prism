//! Transcribes a sequence's mix into captions on this machine
//! (`docs/QUESTIONS.md`, "Transcription"): the mix export would encode is
//! rendered to 16 kHz mono, whisper.cpp recognises it, and each cue is
//! trimmed to the sound inside it so captions appear when people speak.

use super::{ExportCancellation, ExportError};
use crate::mix_export::render_sequence_speech_wav;
use prism_core::{CaptionId, SequenceId};
use prism_media::{MediaError, RecognisedWord, SpeechActivity, WhisperTranscriber};
use prism_project::{Caption, CaptionWord, Project};
use prism_timeline::RationalTime;
use std::path::{Path, PathBuf};

/// Renders and transcribes sequences with local tools.
#[derive(Clone, Debug)]
pub struct SequenceTranscriber {
    ffmpeg: PathBuf,
    ffprobe: PathBuf,
    whisper: WhisperTranscriber,
    /// Whether captions are labelled with who speaks them (#720).
    speakers: bool,
}

/// Whisper's markers for stretches without words, such as `[BLANK_AUDIO]`
/// or `(music)`; they aren't captions.
fn is_marker(text: &str) -> bool {
    let text = text.trim();
    text.is_empty()
        || (text.starts_with('[') && text.ends_with(']'))
        || (text.starts_with('(') && text.ends_with(')'))
}

/// `seconds` as an exact time in milliseconds.
fn millis(seconds: f64) -> Result<RationalTime, ExportError> {
    #[allow(clippy::cast_possible_truncation)]
    let value = (seconds * 1000.0).round() as i64;
    RationalTime::new(value, 1000).map_err(|error| ExportError::Transcription(error.to_string()))
}

/// The recognised words spoken during the cue `from..to` (their middles
/// inside it), timed from `start` and kept in order inside `start..end`.
/// Empty when they don't fit, so the caption falls back to estimated timing.
fn cue_words(
    words: &[RecognisedWord],
    (from, to): (f64, f64),
    (start, end): (RationalTime, RationalTime),
) -> Vec<CaptionWord> {
    let mut previous = start;
    let mut timed = Vec::new();
    for word in words {
        #[allow(clippy::cast_precision_loss)]
        let middle = (word.start_ms + word.end_ms) as f64 / 2000.0;
        if middle < from || middle >= to {
            continue;
        }
        let at = |ms: i64| RationalTime::new(ms, 1000).ok();
        let (Some(word_start), Some(word_end)) = (at(word.start_ms), at(word.end_ms)) else {
            return Vec::new();
        };
        // Whisper's times can run early, before the sound the cue was
        // trimmed to; such a word keeps its length from where it can start.
        let spoken = word_end
            .checked_sub(word_start)
            .unwrap_or(RationalTime::ZERO);
        let word_start = word_start.max(previous).min(end);
        let word_end = if word_end > word_start {
            word_end
        } else {
            word_start.checked_add(spoken).unwrap_or(word_start)
        }
        .min(end);
        let (Ok(offset), Ok(length)) = (
            word_start.checked_sub(start),
            word_end.checked_sub(word_start),
        ) else {
            return Vec::new();
        };
        if !length.is_positive() {
            return Vec::new();
        }
        previous = word_end;
        timed.push(CaptionWord {
            offset,
            duration: length,
            text: word.text.clone(),
        });
    }
    timed
}

/// Trims `cues` to the sound inside them, drops markers, and keeps them in
/// order without overlaps inside `0..duration`. Each keeps the `words`
/// spoken during it, timed.
fn place(
    cues: Vec<Caption>,
    words: &[RecognisedWord],
    activity: &SpeechActivity,
    duration: RationalTime,
) -> Result<Vec<Caption>, ExportError> {
    let mut placed: Vec<Caption> = Vec::new();
    for cue in cues {
        if is_marker(&cue.text) {
            continue;
        }
        let start = cue.start.as_seconds_f64();
        let end = cue.start.checked_add(cue.duration)?.as_seconds_f64();
        let spoken = (start, end);
        let (start, end) = activity.trim(start, end).unwrap_or((start, end));
        let mut start = millis(start)?;
        let end = millis(end)?.min(duration);
        if let Some(previous) = placed.last() {
            start = start.max(previous.start.checked_add(previous.duration)?);
        }
        if end <= start {
            continue;
        }
        let timed = cue_words(words, spoken, (start, end));
        let text = if timed.is_empty() {
            cue.text.trim().to_owned()
        } else {
            timed
                .iter()
                .map(|word| word.text.as_str())
                .collect::<Vec<_>>()
                .join(" ")
        };
        placed.push(Caption {
            id: CaptionId::new(),
            start,
            duration: end.checked_sub(start)?,
            text,
            words: timed,
            style: None,
            speaker: None,
        });
    }
    Ok(placed)
}

/// Labels `captions` (timed from the start of `wav`) "Speaker 1",
/// "Speaker 2" and so on when more than one voice is heard; one voice
/// leaves them unlabelled.
fn label_speakers(wav: &Path, captions: &mut [Caption]) -> Result<(), ExportError> {
    if captions.len() < 2 {
        return Ok(());
    }
    let stretches: Vec<(f64, f64)> = captions
        .iter()
        .map(|caption| {
            let start = caption.start.as_seconds_f64();
            (start, start + caption.duration.as_seconds_f64())
        })
        .collect();
    let speakers = prism_media::identify_speakers(wav, &stretches)
        .map_err(|error| ExportError::Transcription(error.to_string()))?;
    if speakers.iter().all(|&speaker| speaker == 0) {
        return Ok(());
    }
    for (caption, speaker) in captions.iter_mut().zip(speakers) {
        caption.speaker = Some(format!("Speaker {}", speaker + 1));
    }
    Ok(())
}

impl SequenceTranscriber {
    /// A transcriber using `ffmpeg` and `ffprobe` to render the mix and
    /// `whisper` to recognise it.
    #[must_use]
    pub fn new(
        ffmpeg: impl Into<PathBuf>,
        ffprobe: impl Into<PathBuf>,
        whisper: WhisperTranscriber,
    ) -> Self {
        Self {
            ffmpeg: ffmpeg.into(),
            ffprobe: ffprobe.into(),
            whisper,
            speakers: false,
        }
    }

    /// The same transcriber, labelling each caption with its speaker
    /// ("Speaker 1", "Speaker 2", …) when it hears more than one voice.
    #[must_use]
    pub const fn identifying_speakers(mut self, speakers: bool) -> Self {
        self.speakers = speakers;
        self
    }

    /// Captions for what is said in `sequence_id`, at sequence times; empty
    /// when nothing is audible, in English when the recogniser translates.
    /// `language` is a whisper language code or `auto`; working files go in `work`, which must exist.
    ///
    /// # Errors
    ///
    /// Returns [`ExportError::Transcription`] when recognition fails,
    /// [`ExportError::Cancelled`] when cancelled, and rendering errors.
    pub fn transcribe(
        &self,
        project: &Project,
        sequence_id: SequenceId,
        language: &str,
        work: &Path,
        cancellation: &ExportCancellation,
    ) -> Result<Vec<Caption>, ExportError> {
        let duration = project
            .sequences
            .get(&sequence_id)
            .ok_or(ExportError::SequenceNotFound)?
            .duration()?;
        let wav = work.join("speech.wav");
        let tools = (self.ffmpeg.as_path(), self.ffprobe.as_path());
        if !render_sequence_speech_wav(tools, project, sequence_id, &wav, Some(cancellation))? {
            return Ok(Vec::new());
        }
        self.recognise(&wav, language, work, cancellation, duration)
    }

    /// Transcribes one media file's sound (`docs/QUESTIONS.md`, "Source
    /// transcripts (#718)") as captions timed in the file's own time, up to
    /// `duration`. Returns no captions when the file has no sound.
    ///
    /// # Errors
    ///
    /// Returns [`ExportError`] when the sound cannot be read, recognition
    /// fails or is cancelled.
    pub fn transcribe_media(
        &self,
        source: &Path,
        duration: RationalTime,
        language: &str,
        work: &Path,
        cancellation: &ExportCancellation,
    ) -> Result<Vec<Caption>, ExportError> {
        // A file without sound has nothing to recognise.
        let streams = std::process::Command::new(&self.ffprobe)
            .args(["-v", "error", "-select_streams", "a"])
            .args(["-show_entries", "stream=index", "-of", "csv=p=0"])
            .arg(source)
            .output()?;
        if !streams.status.success() {
            return Err(ExportError::AudioDecode(
                String::from_utf8_lossy(&streams.stderr).trim().to_owned(),
            ));
        }
        if String::from_utf8_lossy(&streams.stdout).trim().is_empty() {
            return Ok(Vec::new());
        }
        let wav = work.join("speech.wav");
        let converted = std::process::Command::new(&self.ffmpeg)
            .args(["-v", "error", "-nostdin", "-y", "-i"])
            .arg(source)
            .args([
                "-vn",
                "-map",
                "0:a:0",
                "-ac",
                "1",
                "-ar",
                "16000",
                "-c:a",
                "pcm_s16le",
            ])
            .arg(&wav)
            .output()?;
        if cancellation.is_cancelled() {
            return Err(ExportError::Cancelled);
        }
        if !converted.status.success() {
            return Err(ExportError::AudioDecode(
                String::from_utf8_lossy(&converted.stderr).trim().to_owned(),
            ));
        }
        self.recognise(&wav, language, work, cancellation, duration)
    }

    /// Recognises the 16 kHz mono speech in `wav` and places its captions
    /// within `duration`.
    fn recognise(
        &self,
        wav: &Path,
        language: &str,
        work: &Path,
        cancellation: &ExportCancellation,
        duration: RationalTime,
    ) -> Result<Vec<Caption>, ExportError> {
        let srt = self
            .whisper
            .transcribe(wav, language, work, cancellation.flag())
            .map_err(|error| match error {
                MediaError::ProxyCancelled => ExportError::Cancelled,
                MediaError::Transcription { message } => ExportError::Transcription(message),
                other => ExportError::Transcription(other.to_string()),
            })?;
        let cues = prism_project::read_srt(&srt)
            .map_err(|error| ExportError::Transcription(error.to_string()))?;
        let activity = SpeechActivity::from_wav(wav)
            .map_err(|error| ExportError::Transcription(error.to_string()))?;
        // Translated text does not follow the spoken words one for one, so
        // its word times would mislead; the captions keep estimated timing.
        let words = if self.whisper.translates() {
            Vec::new()
        } else {
            prism_media::recognised_words(work)
        };
        let mut captions = place(cues, &words, &activity, duration)?;
        if self.speakers {
            label_speakers(wav, &mut captions)?;
        }
        Ok(captions)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cue(start: (i64, u32), end: (i64, u32), text: &str) -> Result<Caption, ExportError> {
        let start = RationalTime::new(start.0, start.1)?;
        Ok(Caption {
            id: CaptionId::new(),
            start,
            duration: RationalTime::new(end.0, end.1)?.checked_sub(start)?,
            text: text.to_owned(),
            words: Vec::new(),
            style: None,
            speaker: None,
        })
    }

    #[test]
    fn cues_are_trimmed_to_sound_without_markers_or_overlaps() -> Result<(), ExportError> {
        // Sound from 2 s to 4 s and from 6 s to 7 s, at 100 Hz frames.
        let mut samples = vec![0_i16; 800];
        for frame in (200..400).chain(600..700) {
            samples[frame] = 8_000;
        }
        let activity = SpeechActivity::from_samples(&samples, 100);
        let cues = vec![
            cue((0, 1), (5, 1), " Hello there. ")?,
            cue((5, 1), (6, 1), "[BLANK_AUDIO]")?,
            cue((5, 1), (9, 1), "Again")?,
        ];
        let word = |start_ms, end_ms, text: &str| RecognisedWord {
            start_ms,
            end_ms,
            text: text.to_owned(),
        };
        // Whisper puts "Hello" before the sound starts at 1.85 s.
        let words = [
            word(1000, 1500, "Hello"),
            word(2000, 3000, "there."),
            word(6000, 6500, "Again"),
        ];
        let placed = place(cues, &words, &activity, RationalTime::from_integer(8))?;
        let times: Vec<(RationalTime, RationalTime, &str)> = placed
            .iter()
            .map(|caption| (caption.start, caption.duration, caption.text.as_str()))
            .collect();
        let ms = |value| RationalTime::new(value, 1000);
        assert_eq!(
            times,
            vec![
                (ms(1850)?, ms(2300)?, "Hello there."),
                (ms(5850)?, ms(1300)?, "Again")
            ]
        );
        let ms = |value| RationalTime::new(value, 1000);
        let first: Vec<_> = placed[0]
            .words
            .iter()
            .map(|word| (word.offset, word.duration, word.text.as_str()))
            .collect();
        assert_eq!(
            first,
            vec![(ms(0)?, ms(500)?, "Hello"), (ms(500)?, ms(650)?, "there.")],
            "the early word starts with the sound and keeps its length"
        );
        assert_eq!(placed[1].words.len(), 1);
        assert!(placed.iter().all(Caption::is_valid));
        assert!(is_marker("(music)") && is_marker("  ") && !is_marker("[a] b"));
        Ok(())
    }
}
