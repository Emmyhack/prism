//! Captions in Studio (`docs/QUESTIONS.md`, "Captions"): the Captions panel,
//! the rows the timeline's caption lanes draw, and SRT import and export. Each edit is
//! one undoable step.

use super::{CaptionItem, NativeExportRuntime, PrismStudio, display_timecode_in};
use crate::native_ui::active_sequence::ActiveSequence as _;
use prism_commands::{CaptionCommand, Command};
use prism_core::{CaptionId, SequenceId};
use prism_export::CaptionSidecar;
use prism_project::{Caption, Project, read_srt};
use prism_timeline::RationalTime;
use std::io::Write as _;

/// Which style the Captions panel's Style popup edits.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum StyleScope {
    /// The sequence's style, used by every track without its own.
    Sequence,
    /// The active track's own style.
    Track,
    /// The selected caption's own style.
    Caption,
}

/// How long a caption added at the playhead lasts, when there is room.
const NEW_CAPTION: RationalTime = RationalTime::from_integer(2);

/// The Captions panel's rows (and the caption lane's blocks), in time order.
pub(super) fn caption_items(
    project: &Project,
    sequence_id: SequenceId,
    timecode: prism_timeline::Timecode,
    duration: RationalTime,
) -> Vec<CaptionItem> {
    caption_rows(project.captions(sequence_id), timecode, duration)
}

/// The tracks other than the active one that have captions, as the
/// timeline's extra caption lanes: each track's position and its rows.
pub(super) fn other_caption_lanes(
    project: &Project,
    sequence_id: SequenceId,
    timecode: prism_timeline::Timecode,
    duration: RationalTime,
) -> Vec<(usize, Vec<CaptionItem>)> {
    let tracks = project.caption_tracks(sequence_id);
    tracks
        .tracks
        .iter()
        .enumerate()
        .filter(|(index, track)| *index != tracks.active && !track.captions.is_empty())
        .map(|(index, track)| (index, caption_rows(&track.captions, timecode, duration)))
        .collect()
}

fn caption_rows(
    captions: &[Caption],
    timecode: prism_timeline::Timecode,
    duration: RationalTime,
) -> Vec<CaptionItem> {
    let total = duration.as_seconds_f64();
    #[allow(clippy::cast_possible_truncation)]
    let ratio = |time: RationalTime| {
        if total > 0.0 {
            (time.as_seconds_f64() / total) as f32
        } else {
            0.0
        }
    };
    captions
        .iter()
        .map(|caption| CaptionItem {
            editor_text: caption.text.as_str().into(),
            text: caption.text.replace('\n', " / ").into(),
            timecode: display_timecode_in(caption.start, timecode).into(),
            start: super::timing_text(caption.start),
            duration: super::timing_text(caption.duration),
            ratio: ratio(caption.start),
            width_ratio: ratio(caption.duration),
            own_style: caption.style.is_some(),
        })
        .collect()
}

impl NativeExportRuntime {
    fn sequence_id(&self) -> Result<SequenceId, String> {
        self.project
            .borrow()
            .as_ref()
            .and_then(|project| project.active_sequence_key().copied())
            .ok_or_else(|| "Import media to create a sequence first".to_owned())
    }

    /// The active caption track's name and own style, if it has one.
    pub(super) fn active_track_style(
        &self,
    ) -> Option<(String, Option<prism_project::CaptionStyle>)> {
        let sequence_id = self.sequence_id().ok()?;
        let project = self.project.borrow();
        let project = project.as_ref()?;
        let (names, active) = project.caption_track_names(sequence_id);
        Some((
            names.get(active)?.clone(),
            project.caption_track_style(sequence_id, active),
        ))
    }

    /// Which style the Style popup edits: the selected caption's own, the
    /// active track's own, or the sequence's.
    pub(super) fn style_scope(&self, ui: &PrismStudio) -> StyleScope {
        if matches!(
            self.selected_caption(ui),
            Ok(Caption { style: Some(_), .. })
        ) {
            StyleScope::Caption
        } else if matches!(self.active_track_style(), Some((_, Some(_)))) {
            StyleScope::Track
        } else {
            StyleScope::Sequence
        }
    }

    /// How the edited captions look: the selected caption's own style when
    /// it has one, else how the active track's captions look.
    pub(super) fn caption_style(&self, ui: &PrismStudio) -> prism_project::CaptionStyle {
        if let Ok(Caption {
            style: Some(style), ..
        }) = self.selected_caption(ui)
        {
            return style;
        }
        self.track_look(ui)
    }

    /// How the active track's captions look: the track's own style, the
    /// sequence's, or the one older view preferences describe when neither
    /// has one.
    fn track_look(&self, ui: &PrismStudio) -> prism_project::CaptionStyle {
        if let Some((_, Some(style))) = self.active_track_style() {
            return style;
        }
        self.sequence_id()
            .ok()
            .and_then(|sequence_id| {
                self.project
                    .borrow()
                    .as_ref()
                    .and_then(|project| project.caption_style(sequence_id))
            })
            .unwrap_or_else(|| ui.caption_style())
    }

    /// Sets the caption style as one undoable step, then redraws Program so
    /// the change shows at once. A selected caption with its own style gets
    /// the change, then a track with its own style (`None` gives either the
    /// standard look); otherwise the sequence's style is set or cleared.
    pub(super) fn set_caption_style(
        &self,
        ui: &PrismStudio,
        style: Option<prism_project::CaptionStyle>,
    ) -> Result<(), String> {
        let sequence_id = self.sequence_id()?;
        let selected = self.selected_caption(ui).ok();
        let command =
            if let Some(caption) = selected.clone().filter(|caption| caption.style.is_some()) {
                let style = Some(style.unwrap_or(prism_project::CaptionStyle::STANDARD));
                if caption.style == style {
                    return Ok(());
                }
                CaptionCommand::Update {
                    sequence_id,
                    caption: Caption { style, ..caption },
                }
            } else if let Some((_, Some(own))) = self.active_track_style() {
                let style = style.unwrap_or(prism_project::CaptionStyle::STANDARD);
                if own == style {
                    return Ok(());
                }
                self.track_style_command(sequence_id, Some(style))?
            } else {
                if self
                    .project
                    .borrow()
                    .as_ref()
                    .and_then(|project| project.caption_style(sequence_id))
                    == style
                {
                    return Ok(());
                }
                CaptionCommand::SetStyle { sequence_id, style }
            };
        self.commit_commands(ui, vec![Command::Caption(command)], "Change caption style")?;
        if let Some(caption) = selected {
            self.restore_caption_selection(ui, sequence_id, caption.id);
        }
        self.seek_time(ui, self.playhead.get());
        Ok(())
    }

    fn track_style_command(
        &self,
        sequence_id: SequenceId,
        style: Option<prism_project::CaptionStyle>,
    ) -> Result<CaptionCommand, String> {
        let index = self
            .project
            .borrow()
            .as_ref()
            .map(|project| project.caption_track_names(sequence_id).1)
            .ok_or_else(|| "Open a project first".to_owned())?;
        Ok(CaptionCommand::SetTrackStyle {
            sequence_id,
            index,
            style,
        })
    }

    /// Changes which style the Style popup edits, as one undoable step:
    /// the selected caption gets a style of its own starting from how it
    /// looks now (`docs/QUESTIONS.md`, "Caption styles for one caption"),
    /// or the active track does (`docs/QUESTIONS.md`, "Caption track
    /// styles"); leaving either makes it use the next one out again.
    pub(super) fn set_style_scope(
        &self,
        ui: &PrismStudio,
        scope: StyleScope,
    ) -> Result<(), String> {
        let sequence_id = self.sequence_id()?;
        if scope == self.style_scope(ui) {
            return Ok(());
        }
        let selected = self.selected_caption(ui).ok();
        let selected_id = selected.as_ref().map(|caption| caption.id);
        let mut commands = Vec::new();
        let mut track_changed = false;
        if scope == StyleScope::Caption {
            let caption = selected.ok_or("Select a caption first")?;
            let style = Some(self.caption_style(ui));
            commands.push(CaptionCommand::Update {
                sequence_id,
                caption: Caption { style, ..caption },
            });
        } else {
            if let Some(caption) = selected.filter(|caption| caption.style.is_some()) {
                commands.push(CaptionCommand::Update {
                    sequence_id,
                    caption: Caption {
                        style: None,
                        ..caption
                    },
                });
            }
            let track_own = matches!(self.active_track_style(), Some((_, Some(_))));
            track_changed = (scope == StyleScope::Track) != track_own;
            if track_changed {
                let style = (scope == StyleScope::Track).then(|| self.track_look(ui));
                commands.push(self.track_style_command(sequence_id, style)?);
            }
        }
        let (label, feedback) = match (scope, track_changed) {
            (StyleScope::Caption, _) => {
                ("Style caption", "This caption now has a style of its own")
            }
            (StyleScope::Track, true) => (
                "Style caption track",
                "This caption track now has a style of its own",
            ),
            (StyleScope::Track, false) => (
                "Use track caption style",
                "This caption uses its track's style again",
            ),
            (StyleScope::Sequence, true) => (
                "Use sequence caption style",
                "This caption track uses the sequence's style again",
            ),
            (StyleScope::Sequence, false) => (
                "Use sequence caption style",
                "This caption uses the sequence's style again",
            ),
        };
        self.commit_commands(
            ui,
            commands.into_iter().map(Command::Caption).collect(),
            label,
        )?;
        if let Some(id) = selected_id {
            self.restore_caption_selection(ui, sequence_id, id);
        }
        ui.set_feedback(feedback.into());
        self.seek_time(ui, self.playhead.get());
        Ok(())
    }

    /// The caption selected in the Captions panel.
    fn selected_caption(&self, ui: &PrismStudio) -> Result<Caption, String> {
        let sequence_id = self.sequence_id()?;
        let index = usize::try_from(ui.get_selected_caption())
            .map_err(|_| "Select a caption first".to_owned())?;
        self.project
            .borrow()
            .as_ref()
            .and_then(|project| project.captions(sequence_id).get(index).cloned())
            .ok_or_else(|| "Select a caption first".to_owned())
    }

    /// Runs one of the `caption.*` commands.
    pub(super) fn caption_command(&self, command: &str, ui: &PrismStudio) -> Result<(), String> {
        let sequence_id = self.sequence_id()?;
        let (operation, label, feedback) = match command {
            "caption.add" => (
                self.new_caption(sequence_id)?,
                "Add caption",
                "Added a caption at the playhead",
            ),
            "caption.apply" => {
                let caption = self
                    .selected_caption(ui)?
                    .retexted(ui.get_caption_text().trim())
                    .retimed(
                        super::parse_timing(ui.get_caption_start().as_str())?,
                        super::parse_timing(ui.get_caption_duration().as_str())?,
                    );
                (
                    CaptionCommand::Update {
                        sequence_id,
                        caption,
                    },
                    "Edit caption",
                    "Caption updated",
                )
            }
            "caption.delete" => (
                CaptionCommand::Delete {
                    sequence_id,
                    caption_id: self.selected_caption(ui)?.id,
                },
                "Delete caption",
                "Caption deleted",
            ),
            "caption.import_captions" => return self.import_captions(ui, sequence_id),
            "caption.export" | "caption.export_srt" => {
                return self.export_captions(ui, sequence_id);
            }
            lane if lane.starts_with("caption.lane_") => {
                return self.caption_lane_command(ui, sequence_id, lane);
            }
            track if track.starts_with("caption.track_") => {
                return self.caption_track_command(ui, sequence_id, track);
            }
            words if words.starts_with("caption.words_") => {
                let per_caption = words
                    .trim_start_matches("caption.words_")
                    .parse::<usize>()
                    .map_err(|_| "Unknown caption action".to_owned())?;
                return self.regroup_captions(ui, sequence_id, per_caption);
            }
            _ => return Err("Unknown caption action".to_owned()),
        };
        let edited = match &operation {
            CaptionCommand::Update { caption, .. } => Some(caption.id),
            _ => None,
        };
        self.commit(ui, Command::Caption(operation), label)
            .map_err(|error| error.replace("invalid caption: ", ""))?;
        if let Some(id) = edited {
            self.restore_caption_selection(ui, sequence_id, id);
        }
        ui.set_feedback(feedback.into());
        Ok(())
    }

    /// Regroups the sequence's captions to `per_caption` words each, as one
    /// undoable step (`docs/QUESTIONS.md`, "Single-word captions").
    fn regroup_captions(
        &self,
        ui: &PrismStudio,
        sequence_id: SequenceId,
        per_caption: usize,
    ) -> Result<(), String> {
        if !(1..=3).contains(&per_caption) {
            return Err("Captions can hold one, two or three words each".to_owned());
        }
        let (before, captions) = {
            let project = self.project.borrow();
            let project = project.as_ref().ok_or("Open a project first")?;
            let current = project.captions(sequence_id);
            (
                current.to_vec(),
                prism_project::regroup_captions(current, per_caption, &mut CaptionId::new),
            )
        };
        if before.is_empty() {
            return Err("Add or transcribe captions first".to_owned());
        }
        if captions == before {
            ui.set_feedback("The captions already hold that many words".into());
            return Ok(());
        }
        let count = captions.len();
        self.commit(
            ui,
            Command::Caption(CaptionCommand::Replace {
                sequence_id,
                captions,
            }),
            "Regroup captions",
        )?;
        ui.set_selected_caption(-1);
        let words = match per_caption {
            1 => "one word",
            2 => "two words",
            _ => "three words",
        };
        ui.set_feedback(format!("{count} captions of up to {words} each").into());
        Ok(())
    }

    pub(super) fn split_caption_at_playhead(
        &self,
        ui: &PrismStudio,
        index: i32,
    ) -> Result<(), String> {
        let sequence_id = self.sequence_id()?;
        let index = usize::try_from(index).map_err(|_| "Select a caption first")?;
        let left = self
            .project
            .borrow()
            .as_ref()
            .and_then(|project| project.captions(sequence_id).get(index).cloned())
            .ok_or("Select a caption first")?;
        let id = CaptionId::new();
        let (left, right) = left
            .split_at(self.playhead.get(), id)
            .ok_or("Place the playhead inside the caption to split it")?;
        self.commit_commands(
            ui,
            vec![
                Command::Caption(CaptionCommand::Update {
                    sequence_id,
                    caption: left,
                }),
                Command::Caption(CaptionCommand::Add {
                    sequence_id,
                    caption: right,
                }),
            ],
            "Split caption at playhead",
        )?;
        self.restore_caption_selection(ui, sequence_id, id);
        ui.set_feedback("Split caption at playhead".into());
        Ok(())
    }

    pub(super) fn merge_caption_with_next(
        &self,
        ui: &PrismStudio,
        index: i32,
    ) -> Result<(), String> {
        let sequence_id = self.sequence_id()?;
        let index = usize::try_from(index).map_err(|_| "Select a caption first")?;
        let (first, next) = {
            let project = self.project.borrow();
            let project = project.as_ref().ok_or("Open a project first")?;
            let captions = project.captions(sequence_id);
            let first = captions.get(index).ok_or("Select a caption first")?;
            let next = captions.get(index + 1).ok_or("There is no next caption")?;
            (first.clone(), next.clone())
        };
        if first.end().map_err(|error| error.to_string())? != next.start {
            return Err("The captions must touch before they can be merged".to_owned());
        }
        let first = first
            .merged(&next)
            .ok_or("The merged caption is too long")?;
        let id = first.id;
        self.commit_commands(
            ui,
            vec![
                Command::Caption(CaptionCommand::Delete {
                    sequence_id,
                    caption_id: next.id,
                }),
                Command::Caption(CaptionCommand::Update {
                    sequence_id,
                    caption: first,
                }),
            ],
            "Merge adjacent captions",
        )?;
        self.restore_caption_selection(ui, sequence_id, id);
        ui.set_feedback("Merged adjacent captions".into());
        Ok(())
    }

    fn restore_caption_selection(&self, ui: &PrismStudio, sequence_id: SequenceId, id: CaptionId) {
        let project = self.project.borrow();
        if let Some((index, caption)) = project.as_ref().and_then(|project| {
            project
                .captions(sequence_id)
                .iter()
                .enumerate()
                .find(|(_, caption)| caption.id == id)
        }) && let Ok(index) = i32::try_from(index)
        {
            ui.set_selected_caption(index);
            ui.set_caption_text(caption.text.as_str().into());
            ui.set_caption_start(super::timing_text(caption.start));
            ui.set_caption_duration(super::timing_text(caption.duration));
        }
    }

    /// A caption at the playhead, 2 s long or up to the next caption.
    fn new_caption(&self, sequence_id: SequenceId) -> Result<CaptionCommand, String> {
        let start = self.playhead.get();
        let project = self.project.borrow();
        let captions = project
            .as_ref()
            .map(|project| project.captions(sequence_id))
            .unwrap_or_default();
        if captions
            .iter()
            .any(|caption| caption.start <= start && caption.end().is_ok_and(|end| start < end))
        {
            return Err("A caption is already showing at the playhead".to_owned());
        }
        let room = captions
            .iter()
            .filter(|caption| caption.start > start)
            .map(|caption| caption.start)
            .min()
            .and_then(|next| next.checked_sub(start).ok());
        let duration = room.map_or(NEW_CAPTION, |room| room.min(NEW_CAPTION));
        Ok(CaptionCommand::Add {
            sequence_id,
            caption: Caption {
                id: CaptionId::new(),
                start,
                duration,
                text: "New caption".to_owned(),
                words: Vec::new(),
                style: None,
                speaker: None,
            },
        })
    }

    /// Replaces the sequence's captions with the cues from a timed caption file, in one step.
    fn import_captions(&self, ui: &PrismStudio, sequence_id: SequenceId) -> Result<(), String> {
        let Some(path) = rfd::FileDialog::new()
            .set_title("Import Captions")
            .add_filter("Timed captions or transcript", &["srt", "vtt"])
            .pick_file()
        else {
            return Ok(());
        };
        self.import_captions_from(ui, sequence_id, &path)
    }

    /// Imports `path`; the file dialog is separate so tests can call this.
    pub(super) fn import_captions_from(
        &self,
        ui: &PrismStudio,
        sequence_id: SequenceId,
        path: &std::path::Path,
    ) -> Result<(), String> {
        let text = read_caption_file(path)?;
        let webvtt = path
            .extension()
            .is_some_and(|extension| extension.eq_ignore_ascii_case("vtt"));
        let captions = if webvtt {
            prism_project::read_webvtt(&text)
        } else {
            read_srt(&text)
        }
        .map_err(|error| format!("Could not import {}: {error}", path.display()))?;
        if captions.is_empty() {
            return Err(format!("{} has no captions to import", path.display()));
        }
        self.replace_captions(ui, sequence_id, captions, "Import captions", "Imported")
    }

    /// Replaces the sequence's captions with `captions` in one undoable step
    /// labelled `label`, reporting "<verb> N captions[, replacing M]".
    pub(super) fn replace_captions(
        &self,
        ui: &PrismStudio,
        sequence_id: SequenceId,
        captions: Vec<prism_project::Caption>,
        label: &str,
        verb: &str,
    ) -> Result<(), String> {
        let (count, replaced) = (
            captions.len(),
            self.project
                .borrow()
                .as_ref()
                .map_or(0, |project| project.captions(sequence_id).len()),
        );
        self.commit(
            ui,
            Command::Caption(CaptionCommand::Replace {
                sequence_id,
                captions,
            }),
            label,
        )?;
        ui.set_selected_text(-1);
        ui.set_text_edit("".into());
        ui.set_feedback(
            if replaced == 0 {
                format!("{verb} {count} captions")
            } else {
                format!("{verb} {count} captions, replacing {replaced}")
            }
            .into(),
        );
        Ok(())
    }

    /// Writes the sequence's captions as an SRT or `WebVTT` file, chosen by
    /// the name's extension; never replaces a file.
    fn export_captions(&self, ui: &PrismStudio, sequence_id: SequenceId) -> Result<(), String> {
        let Some(path) = rfd::FileDialog::new()
            .set_title("Export Captions")
            .set_file_name(format!("{}.srt", ui.get_sequence_name()))
            .add_filter("SubRip captions", &["srt"])
            .add_filter("WebVTT captions", &["vtt"])
            .save_file()
        else {
            return Ok(());
        };
        self.export_captions_to(ui, sequence_id, &path)
    }

    /// Writes `path` (`.vtt` as `WebVTT`, otherwise SRT); the file dialog is
    /// separate so tests can call this.
    pub(super) fn export_captions_to(
        &self,
        ui: &PrismStudio,
        sequence_id: SequenceId,
        path: &std::path::Path,
    ) -> Result<(), String> {
        let text = self
            .project
            .borrow()
            .as_ref()
            .map(|project| CaptionSidecar::for_path(path).write(project.captions(sequence_id)))
            .ok_or("Open a project first")?;
        let mut file = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(path)
            .map_err(|error| {
                if error.kind() == std::io::ErrorKind::AlreadyExists {
                    "Choose a new file name; Prism does not replace files".to_owned()
                } else {
                    error.to_string()
                }
            })?;
        file.write_all(text.as_bytes())
            .map_err(|error| error.to_string())?;
        ui.set_feedback(format!("Exported captions to {}", path.display()).into());
        Ok(())
    }
}
/// Largest caption or transcript file read (a feature-length SRT is well
/// under 1 MB).
const MAX_CAPTION_BYTES: u64 = 16 * 1024 * 1024;

/// Reads a caption or transcript file as text, refusing one that is too
/// large rather than reading it whole.
fn read_caption_file(path: &std::path::Path) -> Result<String, String> {
    use std::io::Read as _;
    let mut text = String::new();
    std::fs::File::open(path)
        .and_then(|file| file.take(MAX_CAPTION_BYTES + 1).read_to_string(&mut text))
        .map_err(|error| format!("Could not read {}: {error}", path.display()))?;
    if text.len() as u64 > MAX_CAPTION_BYTES {
        return Err(format!(
            "{} is too large to be a caption file",
            path.display()
        ));
    }
    Ok(text)
}
