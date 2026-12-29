//! Source transcripts (`docs/QUESTIONS.md`, "Source transcripts (#718)"):
//! Transcribe on a Project item recognises that one file's speech on this
//! computer and keeps it with the media, timed in the file's own time. The
//! Text panel's Source view shows the words of the media in the Source
//! monitor; selecting words marks them as the source In and Out, ready to
//! insert or overwrite into the sequence.

use super::transcription_ui::TranscriptTarget;
use super::{NativeExportRuntime, PrismStudio, source_length};
use prism_commands::Command;
use prism_core::{MediaAssetId, ProjectId};
use prism_export::ExportError;
use prism_project::{Caption, TranscriptWord, transcript_words};
use std::path::PathBuf;

impl NativeExportRuntime {
    /// Transcribes the selected Project item's speech.
    pub(super) fn start_media_transcription(&self, ui: &PrismStudio) -> Result<(), String> {
        let media_id = self.selected_media_id(ui)?;
        let (path, name) = {
            let project = self.project.borrow();
            let project = project.as_ref().ok_or("Open a project first")?;
            let asset = project.media.get(&media_id).ok_or("Select media first")?;
            if asset.is_nested_sequence() {
                return Err("Transcribe a nested sequence by opening it".to_owned());
            }
            (
                PathBuf::from(&asset.source_path),
                super::multicam_ui::media_name(project, media_id),
            )
        };
        let translated = self.spawn_transcription(
            TranscriptTarget::Media(media_id),
            Box::new(move |transcriber, language, work, cancellation| {
                let duration = source_length(&path)
                    .map_err(ExportError::Transcription)?
                    .ok_or_else(|| {
                        ExportError::Transcription("a still image has no speech".to_owned())
                    })?;
                transcriber.transcribe_media(&path, duration, language, work, cancellation)
            }),
        )?;
        ui.set_feedback(
            format!(
                "{} {name} on this computer…",
                if translated {
                    "Transcribing and translating"
                } else {
                    "Transcribing"
                }
            )
            .into(),
        );
        Ok(())
    }

    /// Keeps a finished source transcription as one undoable step.
    pub(super) fn finish_media_transcript(
        &self,
        ui: &PrismStudio,
        project_id: ProjectId,
        media_id: MediaAssetId,
        result: Result<Vec<Caption>, ExportError>,
    ) -> Result<(), String> {
        let name = {
            let project = self.project.borrow();
            match project.as_ref() {
                Some(project)
                    if project.id == project_id && project.media.contains_key(&media_id) =>
                {
                    super::multicam_ui::media_name(project, media_id)
                }
                _ => return Err("The project changed; transcribe again".to_owned()),
            }
        };
        let captions = match result {
            Err(ExportError::Cancelled) => return Ok(()),
            Err(ExportError::Transcription(message)) => {
                return Err(format!("Could not transcribe: {message}"));
            }
            Err(error) => return Err(format!("Could not transcribe: {error}")),
            Ok(captions) if captions.is_empty() => {
                return Err(format!("No speech was found in {name}"));
            }
            Ok(captions) => captions,
        };
        let words = transcript_words(&captions).len();
        self.commit_commands(
            ui,
            vec![Command::SetMediaTranscript { media_id, captions }],
            "Transcribe source",
        )?;
        ui.set_feedback(format!("Transcribed {name}: {words} words").into());
        Ok(())
    }

    /// The words of the media in the Source monitor.
    pub(super) fn source_transcript(&self, ui: &PrismStudio) -> Vec<TranscriptWord> {
        let Ok(media_id) = self.selected_media_id(ui) else {
            return Vec::new();
        };
        self.project
            .borrow()
            .as_ref()
            .map(|project| transcript_words(project.media_transcript(media_id)))
            .unwrap_or_default()
    }

    /// Marks words `from` to `to` (either order, inclusive) of the Source
    /// monitor's transcript as its In and Out, and shows the first.
    pub(super) fn mark_source_words(
        &self,
        ui: &PrismStudio,
        from: usize,
        to: usize,
    ) -> Result<(), String> {
        let words = self.source_transcript(ui);
        let (low, high) = (from.min(to), from.max(to));
        let (Some(first), Some(last)) = (words.get(low), words.get(high)) else {
            return Err("Those words are no longer in the transcript".to_owned());
        };
        if !ui.get_source_ready() {
            return Err("Select an available source first".to_owned());
        }
        let length = self.source_duration.get();
        let start = first.start.min(length);
        let end = last.end.min(length);
        if end <= start {
            return Err("Those words are past the end of the source".to_owned());
        }
        self.source_in.set(start);
        self.source_out.set(end);
        self.source_out_marked.set(true);
        self.stop_source_playback(ui);
        self.seek_source_time(ui, start);
        self.update_source_labels(ui);
        let shown: Vec<&str> = words[low..=high]
            .iter()
            .map(|word| word.text.as_str())
            .collect();
        ui.set_feedback(format!("Marked “{}”", shown.join(" ")).into());
        Ok(())
    }
}
