//! Transcribes a sequence's mix into captions on this machine
//! (`docs/QUESTIONS.md`, "Transcription"): the mix export would encode is
//! rendered to 16 kHz mono, whisper.cpp recognises it, and each cue is
//! trimmed to the sound inside it so captions appear when people speak.

use super::{ExportCancellation, ExportError};
use crate::mix_export::render_sequence_speech_wav;
use prism_core::{CaptionId, SequenceId};
use prism_media::{MediaError, SpeechActivity, WhisperTranscriber};
use prism_project::{Caption, Project};
use prism_timeline::RationalTime;
use std::path::{Path, PathBuf};

/// Renders and transcribes sequences with local tools.
#[derive(Clone, Debug)]
pub struct SequenceTranscriber {
    ffmpeg: PathBuf,
    ffprobe: PathBuf,
    whisper: WhisperTranscriber,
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

/// Trims `cues` to the sound inside them, drops markers, and keeps them in
/// order without overlaps inside `0..duration`.
fn place(
    cues: Vec<Caption>,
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
        let (start, end) = activity.trim(start, end).unwrap_or((start, end));
        let mut start = millis(start)?;
        let end = millis(end)?.min(duration);
        if let Some(previous) = placed.last() {
            start = start.max(previous.start.checked_add(previous.duration)?);
        }
        if end <= start {
            continue;
        }
        placed.push(Caption {
            id: CaptionId::new(),
            start,
            duration: end.checked_sub(start)?,
            text: cue.text.trim().to_owned(),
        });
    }
    Ok(placed)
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
        }
    }

    /// Captions for what is said in `sequence_id`, at sequence times; empty
    /// when nothing is audible. `language` is a whisper language code or
    /// `auto`; working files go in `work`, which must exist.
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
        let srt = self
            .whisper
            .transcribe(&wav, language, work, cancellation.flag())
            .map_err(|error| match error {
                MediaError::ProxyCancelled => ExportError::Cancelled,
                MediaError::Transcription { message } => ExportError::Transcription(message),
                other => ExportError::Transcription(other.to_string()),
            })?;
        let cues = prism_project::read_srt(&srt)
            .map_err(|error| ExportError::Transcription(error.to_string()))?;
        let activity = SpeechActivity::from_wav(&wav)
            .map_err(|error| ExportError::Transcription(error.to_string()))?;
        place(cues, &activity, duration)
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
        let placed = place(cues, &activity, RationalTime::from_integer(8))?;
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
        assert!(is_marker("(music)") && is_marker("  ") && !is_marker("[a] b"));
        Ok(())
    }
}
