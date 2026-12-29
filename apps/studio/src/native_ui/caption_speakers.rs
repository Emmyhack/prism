//! Speakers in the Transcript view (`docs/QUESTIONS.md`, "Speaker
//! identification (#720)"): transcription labels each caption with who
//! says it; the Transcript view shows a speaker's name where their turn
//! begins, renames a speaker throughout, and gives the selected words'
//! captions another speaker. Each change is one undoable step.

use super::{NativeExportRuntime, PrismStudio};
use crate::native_ui::active_sequence::ActiveSequence as _;
use prism_commands::{CaptionCommand, Command};
use prism_core::SequenceId;
use prism_project::{Caption, speaker_is_valid};

impl NativeExportRuntime {
    /// The active sequence and its captions.
    fn speaker_captions(&self) -> Result<(SequenceId, Vec<Caption>), String> {
        let project = self.project.borrow();
        let project = project.as_ref().ok_or("Open a project first")?;
        let sequence = project
            .active_sequence_key()
            .copied()
            .ok_or("Open a sequence first")?;
        Ok((sequence, project.captions(sequence).to_vec()))
    }

    /// The speakers of the active sequence's captions, in order of first
    /// appearance.
    pub(super) fn caption_speakers(&self) -> Vec<String> {
        let mut names: Vec<String> = Vec::new();
        for caption in self
            .speaker_captions()
            .map(|(_, captions)| captions)
            .unwrap_or_default()
        {
            if let Some(name) = caption.speaker
                && !names.contains(&name)
            {
                names.push(name);
            }
        }
        names
    }

    fn save_speakers(
        &self,
        ui: &PrismStudio,
        sequence_id: SequenceId,
        captions: Vec<Caption>,
        label: &str,
    ) -> Result<(), String> {
        self.commit_commands(
            ui,
            vec![Command::Caption(CaptionCommand::Replace {
                sequence_id,
                captions,
            })],
            label,
        )
    }

    /// Renames speaker `from` to `to` in every caption of the sequence.
    pub(super) fn rename_speaker(
        &self,
        ui: &PrismStudio,
        from: &str,
        to: &str,
    ) -> Result<(), String> {
        let to = to.trim();
        if !speaker_is_valid(to) {
            return Err(format!(
                "A speaker's name needs 1 to {} characters on one line",
                prism_project::MAX_SPEAKER_NAME
            ));
        }
        if from == to {
            return Ok(());
        }
        let (sequence_id, mut captions) = self.speaker_captions()?;
        let mut renamed = 0;
        for caption in &mut captions {
            if caption.speaker.as_deref() == Some(from) {
                caption.speaker = Some(to.to_owned());
                renamed += 1;
            }
        }
        if renamed == 0 {
            return Err(format!("No caption is spoken by {from}"));
        }
        self.save_speakers(ui, sequence_id, captions, "Rename speaker")?;
        ui.set_feedback(format!("Renamed {from} to {to}").into());
        Ok(())
    }

    /// Gives every caption with a selected word in it speaker `name`.
    pub(super) fn set_selection_speaker(&self, ui: &PrismStudio, name: &str) -> Result<(), String> {
        let name = name.trim();
        if !speaker_is_valid(name) {
            return Err(format!(
                "A speaker's name needs 1 to {} characters on one line",
                prism_project::MAX_SPEAKER_NAME
            ));
        }
        let (from, to) = (ui.get_transcript_from(), ui.get_transcript_to());
        let (Ok(first), Ok(last)) = (usize::try_from(from.min(to)), usize::try_from(from.max(to)))
        else {
            return Err("Select words in the transcript first".to_owned());
        };
        let (sequence_id, mut captions) = self.speaker_captions()?;
        let words = prism_project::transcript_words(&captions);
        let chosen = words
            .get(first..=last)
            .filter(|chosen| !chosen.is_empty())
            .ok_or("The transcript changed; select the words again")?;
        let indices: std::collections::BTreeSet<usize> =
            chosen.iter().map(|word| word.caption).collect();
        for &index in &indices {
            if let Some(caption) = captions.get_mut(index) {
                caption.speaker = Some(name.to_owned());
            }
        }
        self.save_speakers(ui, sequence_id, captions, "Set speaker")?;
        ui.set_feedback(
            format!(
                "{} {} spoken by {name}",
                indices.len(),
                if indices.len() == 1 {
                    "caption"
                } else {
                    "captions"
                }
            )
            .into(),
        );
        Ok(())
    }
}

/// A name for a new speaker: "Speaker N" for the first N not taken.
pub(crate) fn new_speaker_name(taken: &[String]) -> String {
    // One more number than names taken is always free.
    (1..=taken.len() + 1)
        .map(|number| format!("Speaker {number}"))
        .find(|name| !taken.contains(name))
        .unwrap_or_else(|| "Speaker".to_owned())
}

#[cfg(test)]
mod tests {
    #[test]
    fn new_speakers_take_the_first_free_number() {
        let taken = [
            "Speaker 1".to_owned(),
            "Ada".to_owned(),
            "Speaker 3".to_owned(),
        ];
        assert_eq!(super::new_speaker_name(&taken), "Speaker 2");
        assert_eq!(super::new_speaker_name(&[]), "Speaker 1");
    }
}
