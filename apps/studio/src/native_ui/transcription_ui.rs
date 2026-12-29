//! Transcribe in Studio (`docs/QUESTIONS.md`, "Transcription"): the
//! sequence's mix is recognised on this machine by whisper.cpp with a model
//! file the user chooses, and the result replaces the sequence's captions
//! in one undoable step. Nothing is sent anywhere. With Translate to
//! English on, whisper.cpp translates the speech as it recognises it
//! (`docs/QUESTIONS.md`, "Caption translation").

use super::{NativeExportRuntime, PrismStudio, media_tool};
use crate::native_ui::active_sequence::ActiveSequence as _;
use prism_core::{MediaAssetId, ProjectId, SequenceId};
use prism_export::{ExportCancellation, ExportError, SequenceTranscriber};
use prism_media::WhisperTranscriber;
use prism_project::Caption;
use std::path::{Path, PathBuf};
use std::sync::mpsc;

/// What a transcription is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum TranscriptTarget {
    /// A sequence's mix, whose captions it replaces.
    Sequence(SequenceId),
    /// One source file, whose transcript it replaces (#718).
    Media(MediaAssetId),
}

/// The worker's part of a transcription: recognising what it is for.
type Work = Box<
    dyn FnOnce(
            &SequenceTranscriber,
            &str,
            &Path,
            &ExportCancellation,
        ) -> Result<Vec<Caption>, ExportError>
        + Send,
>;

/// A transcription running on a worker thread.
pub(super) struct TranscriptionJob {
    receiver: mpsc::Receiver<Result<Vec<Caption>, ExportError>>,
    cancellation: ExportCancellation,
    project: ProjectId,
    pub(super) target: TranscriptTarget,
    /// Whether the captions come back translated into English.
    translated: bool,
}

#[cfg(test)]
impl TranscriptionJob {
    /// A job that has already finished with `result`, for tests.
    pub(super) fn finished(
        result: Result<Vec<Caption>, ExportError>,
        project: ProjectId,
        sequence: SequenceId,
        translated: bool,
    ) -> Self {
        Self::finished_for(
            result,
            project,
            TranscriptTarget::Sequence(sequence),
            translated,
        )
    }

    /// A finished job for `target`, for tests.
    pub(super) fn finished_for(
        result: Result<Vec<Caption>, ExportError>,
        project: ProjectId,
        target: TranscriptTarget,
        translated: bool,
    ) -> Self {
        let (sender, receiver) = mpsc::channel();
        let _ = sender.send(result);
        Self {
            receiver,
            cancellation: ExportCancellation::new(),
            project,
            target,
            translated,
        }
    }
}

impl Drop for TranscriptionJob {
    fn drop(&mut self) {
        self.cancellation.cancel();
    }
}

/// The languages Transcribe offers, as (whisper code, name): `auto` lets
/// the model detect it. whisper.cpp knows more; these are the common ones.
pub(super) const LANGUAGES: [(&str, &str); 18] = [
    ("auto", "Detect automatically"),
    ("en", "English"),
    ("es", "Spanish"),
    ("fr", "French"),
    ("de", "German"),
    ("it", "Italian"),
    ("pt", "Portuguese"),
    ("nl", "Dutch"),
    ("pl", "Polish"),
    ("ru", "Russian"),
    ("uk", "Ukrainian"),
    ("tr", "Turkish"),
    ("ar", "Arabic"),
    ("hi", "Hindi"),
    ("ja", "Japanese"),
    ("ko", "Korean"),
    ("zh", "Chinese"),
    ("yo", "Yoruba"),
];

/// The name of language `code`, if Transcribe offers it.
pub(super) fn language_name(code: &str) -> Option<&'static str> {
    LANGUAGES
        .iter()
        .find(|(each, _)| *each == code)
        .map(|(_, name)| *name)
}

/// Where the chosen language is kept between sessions.
pub(crate) fn default_language_store() -> Option<PathBuf> {
    Some(crate::recent_projects::default_store()?.with_file_name("speech-language.txt"))
}

/// The language chosen before, else `auto`. The store holds the code on
/// its first line and `translate` on the second when Translate to English
/// is on.
pub(super) fn saved_language(store: Option<&Path>) -> String {
    store
        .and_then(|store| std::fs::read_to_string(store).ok())
        .and_then(|text| text.lines().next().map(|code| code.trim().to_owned()))
        .filter(|code| language_name(code).is_some())
        .unwrap_or_else(|| "auto".to_owned())
}

/// Whether Translate to English was on before.
pub(super) fn saved_translation(store: Option<&Path>) -> bool {
    saved_flag(store, "translate")
}

/// Whether Identify Speakers was on: it is unless the store says
/// `no-speakers` after the language.
pub(super) fn saved_speakers(store: Option<&Path>) -> bool {
    !saved_flag(store, "no-speakers")
}

/// Whether the store's lines after the language include `flag`.
fn saved_flag(store: Option<&Path>, flag: &str) -> bool {
    store
        .and_then(|store| std::fs::read_to_string(store).ok())
        .is_some_and(|text| text.lines().skip(1).any(|line| line.trim() == flag))
}

/// Whether `model` is one of whisper.cpp's English-only models
/// (`ggml-base.en.bin` and the like), which cannot hear other languages.
fn english_only(model: &Path) -> bool {
    model
        .file_name()
        .is_some_and(|name| name.to_string_lossy().to_lowercase().ends_with(".en.bin"))
}

/// Where the chosen model's path is kept between sessions.
pub(crate) fn default_model_store() -> Option<PathBuf> {
    Some(crate::recent_projects::default_store()?.with_file_name("speech-model.txt"))
}

/// The speech model: `PRISM_WHISPER_MODEL`, else the one chosen before.
pub(super) fn saved_model(store: Option<&Path>) -> Option<PathBuf> {
    if let Some(path) = std::env::var_os("PRISM_WHISPER_MODEL").filter(|value| !value.is_empty()) {
        return Some(PathBuf::from(path));
    }
    let text = std::fs::read_to_string(store?).ok()?;
    let path = PathBuf::from(text.trim());
    path.is_absolute().then_some(path)
}

/// The `whisper-cli` executable: `PRISM_WHISPER`, one packaged with Prism,
/// or a usual install location (apps opened from the Finder don't see the
/// shell's `PATH`).
pub(super) fn whisper_executable() -> PathBuf {
    let found = media_tool("whisper-cli");
    if found.is_absolute() {
        return found;
    }
    [
        "/opt/homebrew/bin/whisper-cli",
        "/usr/local/bin/whisper-cli",
    ]
    .into_iter()
    .map(PathBuf::from)
    .find(|path| path.is_file())
    .unwrap_or(found)
}

/// Asks for a whisper.cpp model file (never during tests).
fn choose_model() -> Option<PathBuf> {
    if cfg!(test) {
        return None;
    }
    rfd::FileDialog::new()
        .set_title("Choose Speech Model (whisper.cpp ggml .bin)")
        .add_filter("whisper.cpp model", &["bin"])
        .pick_file()
}

impl NativeExportRuntime {
    /// `caption.transcribe` (start, or cancel one running),
    /// `caption.speech_model` (choose the model file) and
    /// `caption.language.<code>` (choose the language) and
    /// `caption.translate_english` (turn translation on or off).
    pub(super) fn transcription_command(
        &self,
        command: &str,
        ui: &PrismStudio,
    ) -> Result<(), String> {
        match command {
            "caption.speech_model" => {
                let Some(path) = choose_model() else {
                    return Ok(());
                };
                self.set_speech_model(ui, &path)
            }
            "caption.transcribe" => {
                if self.transcription.borrow_mut().take().is_some() {
                    ui.set_feedback("Transcription cancelled".into());
                    return Ok(());
                }
                if self.speech_model.borrow().is_none() {
                    let Some(path) = choose_model() else {
                        return Ok(());
                    };
                    self.set_speech_model(ui, &path)?;
                }
                self.start_transcription(ui)
            }
            "media.transcribe" => {
                if self.transcription.borrow_mut().take().is_some() {
                    ui.set_feedback("Transcription cancelled".into());
                    return Ok(());
                }
                if self.speech_model.borrow().is_none() {
                    let Some(path) = choose_model() else {
                        return Ok(());
                    };
                    self.set_speech_model(ui, &path)?;
                }
                self.start_media_transcription(ui)
            }
            "caption.identify_speakers" => {
                let speakers = !self.speech_speakers.get();
                self.speech_speakers.set(speakers);
                self.save_speech_settings()?;
                ui.set_feedback(
                    if speakers {
                        "Transcribe will label who speaks"
                    } else {
                        "Transcribe will not label speakers"
                    }
                    .into(),
                );
                Ok(())
            }
            "caption.translate_english" => {
                let translate = !self.speech_translate.get();
                self.speech_translate.set(translate);
                self.save_speech_settings()?;
                ui.set_feedback(
                    if translate {
                        "Transcribe will translate the speech into English"
                    } else {
                        "Transcribe will keep the spoken language"
                    }
                    .into(),
                );
                Ok(())
            }
            language if language.starts_with("caption.language.") => {
                self.set_speech_language(ui, &language["caption.language.".len()..])
            }
            _ => Err("Unknown transcription action".to_owned()),
        }
    }

    /// Transcribes in language `code` from now on, and remembers it.
    pub(super) fn set_speech_language(&self, ui: &PrismStudio, code: &str) -> Result<(), String> {
        let name = language_name(code).ok_or_else(|| format!("Unknown language {code}"))?;
        code.clone_into(&mut self.speech_language.borrow_mut());
        self.save_speech_settings()?;
        ui.set_feedback(if code == "auto" {
            "Transcribe will detect the language".into()
        } else {
            format!("Transcribe will listen for {name}").into()
        });
        Ok(())
    }

    /// Remembers the language and whether to translate.
    fn save_speech_settings(&self) -> Result<(), String> {
        let Some(store) = self.speech_language_store.borrow().clone() else {
            return Ok(());
        };
        if let Some(folder) = store.parent() {
            std::fs::create_dir_all(folder).map_err(|error| error.to_string())?;
        }
        let mut text = self.speech_language.borrow().clone();
        if self.speech_translate.get() {
            text.push_str("\ntranslate");
        }
        if !self.speech_speakers.get() {
            text.push_str("\nno-speakers");
        }
        std::fs::write(store, text).map_err(|error| error.to_string())
    }

    /// Uses `path` as the speech model from now on and remembers it.
    pub(super) fn set_speech_model(&self, ui: &PrismStudio, path: &Path) -> Result<(), String> {
        if !path.is_file() {
            return Err(format!("{} is not a file", path.display()));
        }
        if let Some(store) = self.speech_model_store.borrow().as_ref() {
            if let Some(folder) = store.parent() {
                std::fs::create_dir_all(folder).map_err(|error| error.to_string())?;
            }
            std::fs::write(store, path.display().to_string()).map_err(|e| e.to_string())?;
        }
        *self.speech_model.borrow_mut() = Some(path.to_path_buf());
        let name = path
            .file_name()
            .map_or_else(String::new, |name| name.to_string_lossy().into_owned());
        ui.set_feedback(format!("Transcribe will use {name}").into());
        Ok(())
    }

    /// The chosen model, language and translation, refused when the model
    /// cannot do what is asked.
    pub(super) fn speech_settings(&self) -> Result<(PathBuf, String, bool), String> {
        let model = self
            .speech_model
            .borrow()
            .clone()
            .ok_or("Choose a speech model first (Captions › Speech Model…)")?;
        let language = self.speech_language.borrow().clone();
        let translated = self.speech_translate.get();
        if translated && english_only(&model) {
            return Err(
                "English-only models (.en) cannot translate; choose a multilingual model \
                 to translate into English"
                    .to_owned(),
            );
        }
        if !matches!(language.as_str(), "auto" | "en") && english_only(&model) {
            return Err(format!(
                "{} only knows English; choose a multilingual model (one without .en) to \
                 transcribe {}",
                model
                    .file_name()
                    .map_or_else(String::new, |name| name.to_string_lossy().into_owned()),
                language_name(&language).unwrap_or("that language")
            ));
        }
        Ok((model, language, translated))
    }

    /// Starts `work` on a worker thread for `target`.
    pub(super) fn spawn_transcription(
        &self,
        target: TranscriptTarget,
        work: Work,
    ) -> Result<bool, String> {
        let (model, language, translated) = self.speech_settings()?;
        let project_id = self
            .project
            .borrow()
            .as_ref()
            .map(|project| project.id)
            .ok_or("Open a project first")?;
        let cancellation = ExportCancellation::new();
        let worker_cancellation = cancellation.clone();
        let (sender, receiver) = mpsc::channel();
        let transcriber = SequenceTranscriber::new(
            media_tool("ffmpeg"),
            media_tool("ffprobe"),
            WhisperTranscriber::new(whisper_executable(), model).translating(translated),
        )
        .identifying_speakers(self.speech_speakers.get());
        let folder = std::env::temp_dir().join(format!(
            "prism-transcribe-{}-{}",
            std::process::id(),
            prism_core::CaptionId::new().as_uuid()
        ));
        std::thread::Builder::new()
            .name("prism-transcribe".to_owned())
            .spawn(move || {
                let result = std::fs::create_dir_all(&folder)
                    .map_err(ExportError::from)
                    .and_then(|()| work(&transcriber, &language, &folder, &worker_cancellation));
                let _ = std::fs::remove_dir_all(&folder);
                let _ = sender.send(result);
            })
            .map_err(|error| error.to_string())?;
        *self.transcription.borrow_mut() = Some(TranscriptionJob {
            receiver,
            cancellation,
            project: project_id,
            target,
            translated,
        });
        Ok(translated)
    }

    fn start_transcription(&self, ui: &PrismStudio) -> Result<(), String> {
        let (project, sequence) = {
            let project = self.project.borrow();
            let project = project.as_ref().ok_or("Open a project first")?;
            let sequence = *project
                .active_sequence_key()
                .ok_or("Import media to create a sequence first")?;
            (project.clone(), sequence)
        };
        let translated = self.spawn_transcription(
            TranscriptTarget::Sequence(sequence),
            Box::new(move |transcriber, language, work, cancellation| {
                transcriber.transcribe(&project, sequence, language, work, cancellation)
            }),
        )?;
        ui.set_feedback(
            if translated {
                "Transcribing and translating the sequence on this computer…"
            } else {
                "Transcribing the sequence on this computer…"
            }
            .into(),
        );
        Ok(())
    }

    /// Finishes a transcription; called from the poll loop.
    pub(super) fn poll_transcription(&self, ui: &PrismStudio) {
        let result = match self.transcription.borrow().as_ref() {
            Some(job) => match job.receiver.try_recv() {
                Ok(result) => result,
                Err(mpsc::TryRecvError::Empty) => return,
                Err(mpsc::TryRecvError::Disconnected) => {
                    Err(ExportError::Transcription("the worker stopped".to_owned()))
                }
            },
            None => return,
        };
        let Some(job) = self.transcription.borrow_mut().take() else {
            return;
        };
        let sequence = match job.target {
            TranscriptTarget::Sequence(sequence) => sequence,
            TranscriptTarget::Media(media_id) => {
                let outcome = self.finish_media_transcript(ui, job.project, media_id, result);
                if let Err(message) = outcome {
                    ui.set_feedback(message.into());
                }
                return;
            }
        };
        let same_project = self.project.borrow().as_ref().is_some_and(|project| {
            project.id == job.project && project.sequences.contains_key(&sequence)
        });
        let outcome = match result {
            Err(ExportError::Cancelled) => return,
            Err(ExportError::Transcription(message)) => {
                Err(format!("Could not transcribe: {message}"))
            }
            Err(error) => Err(format!("Could not transcribe: {error}")),
            Ok(_) if !same_project => Err("The project changed; transcribe again".to_owned()),
            Ok(captions) if captions.is_empty() => {
                Err("No speech was found in the sequence".to_owned())
            }
            Ok(captions) if job.translated => self.replace_captions(
                ui,
                sequence,
                captions,
                "Translate sequence into English",
                "Translated into English:",
            ),
            Ok(captions) => {
                self.replace_captions(ui, sequence, captions, "Transcribe sequence", "Transcribed")
            }
        };
        if let Err(message) = outcome {
            ui.set_feedback(message.into());
        }
    }
}
