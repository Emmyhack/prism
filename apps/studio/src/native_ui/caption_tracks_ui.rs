//! Caption tracks in Studio (`docs/QUESTIONS.md`, "Caption tracks"): the
//! Captions panel's track menu chooses, adds, renames, sets the language
//! of and deletes a sequence's caption tracks, each one undoable step. Caption edits,
//! transcription, the Program preview and burn-in use the active track.

use super::{NativeExportRuntime, PrismStudio};
use prism_commands::{CaptionCommand, Command};
use prism_core::SequenceId;

/// The languages the track menu lists, as ISO 639-2 codes with English
/// names (`docs/QUESTIONS.md`, "Caption track languages"). Any other listed
/// code can be typed in the menu or set by a script (`docs/QUESTIONS.md`,
/// "Caption language codes").
pub(super) const CAPTION_LANGUAGES: [(&str, &str); 12] = [
    ("eng", "English"),
    ("spa", "Spanish"),
    ("fra", "French"),
    ("deu", "German"),
    ("ita", "Italian"),
    ("por", "Portuguese"),
    ("nld", "Dutch"),
    ("rus", "Russian"),
    ("ara", "Arabic"),
    ("hin", "Hindi"),
    ("jpn", "Japanese"),
    ("zho", "Chinese"),
];

/// A language code's English name: the menu's name, the ISO 639-2 list's,
/// or the code itself for one stored before codes were checked.
pub(super) fn language_name(code: &str) -> &str {
    CAPTION_LANGUAGES
        .iter()
        .find(|(known, _)| *known == code)
        .map(|(_, name)| *name)
        .or_else(|| prism_project::language_name(code))
        .unwrap_or(code)
}

impl NativeExportRuntime {
    /// Runs `caption.track_language CODE` (or `none`) on the active track.
    fn caption_track_language(
        &self,
        ui: &PrismStudio,
        sequence_id: SequenceId,
        code: &str,
    ) -> Result<(), String> {
        let (names, active) = self.track_names(sequence_id)?;
        let name = names.get(active).cloned().unwrap_or_default();
        let language = (code != "none").then(|| code.to_owned());
        let feedback = match &language {
            Some(code) => format!("Caption track {name} is in {}", language_name(code)),
            None => format!("Caption track {name} has no language"),
        };
        self.commit(
            ui,
            Command::Caption(CaptionCommand::SetTrackLanguage {
                sequence_id,
                index: active,
                language,
            }),
            "Set caption track language",
        )
        .map_err(|error| error.replace("invalid caption: ", ""))?;
        ui.set_feedback(feedback.into());
        Ok(())
    }

    /// The active sequence's track names and the active track's position.
    fn track_names(&self, sequence_id: SequenceId) -> Result<(Vec<String>, usize), String> {
        self.project
            .borrow()
            .as_ref()
            .map(|project| project.caption_track_names(sequence_id))
            .ok_or_else(|| "Open a project first".to_owned())
    }

    /// Runs `caption.track_add`, `caption.track_select_N`,
    /// `caption.track_with_N` (or `_none`), `caption.track_rename NAME`,
    /// `caption.track_language CODE` (or `none`) and `caption.track_delete`.
    pub(super) fn caption_track_command(
        &self,
        ui: &PrismStudio,
        sequence_id: SequenceId,
        command: &str,
    ) -> Result<(), String> {
        if let Some(code) = command.strip_prefix("caption.track_language ") {
            return self.caption_track_language(ui, sequence_id, code.trim());
        }
        let (names, active) = self.track_names(sequence_id)?;
        let taken = |name: &str| {
            names
                .iter()
                .any(|n| n.to_lowercase() == name.to_lowercase())
        };
        let (operation, label, feedback) = if command == "caption.track_add" {
            // One of these is free: there are fewer tracks than numbers.
            let first = names.len() + 1;
            let name = (first..=first * 2)
                .map(|number| format!("Track {number}"))
                .find(|name| !taken(name))
                .unwrap_or_default();
            (
                CaptionCommand::AddTrack {
                    sequence_id,
                    name: name.clone(),
                },
                "Add caption track",
                format!("Added caption track {name}; captions now go to it"),
            )
        } else if let Some(index) = command.strip_prefix("caption.track_select_") {
            let index: usize = index
                .parse()
                .map_err(|_| "Unknown caption track".to_owned())?;
            let name = names.get(index).ok_or("Unknown caption track")?;
            if index == active {
                return Ok(());
            }
            (
                CaptionCommand::SelectTrack { sequence_id, index },
                "Choose caption track",
                format!("Showing caption track {name}"),
            )
        } else if let Some(index) = command.strip_prefix("caption.track_with_") {
            let index = if index == "none" {
                None
            } else {
                Some(
                    index
                        .parse::<usize>()
                        .map_err(|_| "Unknown caption track".to_owned())?,
                )
            };
            let feedback = match index.and_then(|index| names.get(index)) {
                Some(name) => format!("Program shows caption track {name} with the active one"),
                None => "Program shows the active caption track only".to_owned(),
            };
            (
                CaptionCommand::ShowTrackWith { sequence_id, index },
                "Show caption track",
                feedback,
            )
        } else if let Some(name) = command.strip_prefix("caption.track_rename ") {
            let name = name.trim();
            if names.get(active).is_some_and(|current| current == name) {
                return Ok(());
            }
            (
                CaptionCommand::RenameTrack {
                    sequence_id,
                    index: active,
                    name: name.to_owned(),
                },
                "Rename caption track",
                format!("Renamed the caption track to {name}"),
            )
        } else if command == "caption.track_delete" {
            let name = names.get(active).cloned().unwrap_or_default();
            (
                CaptionCommand::RemoveTrack {
                    sequence_id,
                    index: active,
                },
                "Delete caption track",
                format!("Deleted caption track {name}"),
            )
        } else {
            return Err("Unknown caption action".to_owned());
        };
        self.commit(ui, Command::Caption(operation), label)
            .map_err(|error| error.replace("invalid caption: ", ""))?;
        ui.set_feedback(feedback.into());
        Ok(())
    }
}
