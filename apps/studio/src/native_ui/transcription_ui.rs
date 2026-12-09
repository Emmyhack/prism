//! Transcribe in Studio (`docs/QUESTIONS.md`, "Transcription"): the
//! sequence's mix is recognised on this machine by whisper.cpp with a model
//! file the user chooses, and the result replaces the sequence's captions
//! in one undoable step. Nothing is sent anywhere.

use super::{NativeExportRuntime, PrismStudio, media_tool};
use crate::native_ui::active_sequence::ActiveSequence as _;
use prism_core::{ProjectId, SequenceId};
use prism_export::{ExportCancellation, ExportError, SequenceTranscriber};
use prism_media::WhisperTranscriber;
use prism_project::Caption;
use std::path::{Path, PathBuf};
use std::sync::mpsc;

/// A transcription running on a worker thread.
pub(super) struct TranscriptionJob {
    receiver: mpsc::Receiver<Result<Vec<Caption>, ExportError>>,
    cancellation: ExportCancellation,
    project: ProjectId,
    sequence: SequenceId,
}

#[cfg(test)]
impl TranscriptionJob {
    /// A job that has already finished with `result`, for tests.
    pub(super) fn finished(
        result: Result<Vec<Caption>, ExportError>,
        project: ProjectId,
        sequence: SequenceId,
    ) -> Self {
        let (sender, receiver) = mpsc::channel();
        let _ = sender.send(result);
        Self {
            receiver,
            cancellation: ExportCancellation::new(),
            project,
            sequence,
        }
    }
}

impl Drop for TranscriptionJob {
    fn drop(&mut self) {
        self.cancellation.cancel();
    }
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
fn whisper_executable() -> PathBuf {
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
    /// `caption.transcribe` (start, or cancel one running) and
    /// `caption.speech_model` (choose the model file).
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
            _ => Err("Unknown transcription action".to_owned()),
        }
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

    fn start_transcription(&self, ui: &PrismStudio) -> Result<(), String> {
        let model = self
            .speech_model
            .borrow()
            .clone()
            .ok_or("Choose a speech model first (Captions › Speech Model…)")?;
        let (project, sequence) = {
            let project = self.project.borrow();
            let project = project.as_ref().ok_or("Open a project first")?;
            let sequence = *project
                .active_sequence_key()
                .ok_or("Import media to create a sequence first")?;
            (project.clone(), sequence)
        };
        let cancellation = ExportCancellation::new();
        let worker_cancellation = cancellation.clone();
        let (sender, receiver) = mpsc::channel();
        let transcriber = SequenceTranscriber::new(
            media_tool("ffmpeg"),
            media_tool("ffprobe"),
            WhisperTranscriber::new(whisper_executable(), model),
        );
        let work = std::env::temp_dir().join(format!(
            "prism-transcribe-{}-{}",
            std::process::id(),
            prism_core::CaptionId::new().as_uuid()
        ));
        std::thread::Builder::new()
            .name("prism-transcribe".to_owned())
            .spawn(move || {
                let result = std::fs::create_dir_all(&work)
                    .map_err(ExportError::from)
                    .and_then(|()| {
                        transcriber.transcribe(
                            &project,
                            sequence,
                            "auto",
                            &work,
                            &worker_cancellation,
                        )
                    });
                let _ = std::fs::remove_dir_all(&work);
                let _ = sender.send(result);
            })
            .map_err(|error| error.to_string())?;
        let project_id = self
            .project
            .borrow()
            .as_ref()
            .map(|project| project.id)
            .ok_or("Open a project first")?;
        *self.transcription.borrow_mut() = Some(TranscriptionJob {
            receiver,
            cancellation,
            project: project_id,
            sequence,
        });
        ui.set_feedback("Transcribing the sequence on this computer…".into());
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
        let same_project = self.project.borrow().as_ref().is_some_and(|project| {
            project.id == job.project && project.sequences.contains_key(&job.sequence)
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
            Ok(captions) => self.replace_captions(
                ui,
                job.sequence,
                captions,
                "Transcribe sequence",
                "Transcribed",
            ),
        };
        if let Err(message) = outcome {
            ui.set_feedback(message.into());
        }
    }
}
