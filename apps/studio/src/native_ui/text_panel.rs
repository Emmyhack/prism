//! The Text panel: every title and caption on the sequence in time order, in
//! one place. Selecting a line moves the playhead to it; its text can be
//! edited, and Replace All changes a phrase in every title and caption as
//! one undoable step.

use super::{NativeExportRuntime, PrismStudio, TextItem, display_timecode_in};
use crate::native_ui::active_sequence::ActiveSequence as _;
use prism_commands::{CaptionCommand, Command};
use prism_project::{Project, Title};
use prism_timeline::RationalTime;

/// One line of text on the sequence.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum TextLine {
    /// Title `index` in the sequence's titles.
    Title(usize),
    /// Caption `index` in the sequence's captions.
    Caption(usize),
}

/// Every title and caption on the first sequence with its start and text,
/// in time order (titles first at equal times).
pub(super) fn text_lines(project: &Project) -> Vec<(TextLine, RationalTime, String)> {
    let Some(sequence) = project.active_sequence() else {
        return Vec::new();
    };
    let mut lines: Vec<(TextLine, RationalTime, String)> = sequence
        .titles
        .iter()
        .enumerate()
        // Shape graphics have no text to list.
        .filter(|(_, title)| title.has_text())
        .map(|(index, title)| (TextLine::Title(index), title.start, title.text.clone()))
        .chain(
            project
                .captions(sequence.id)
                .iter()
                .enumerate()
                .map(|(index, caption)| {
                    (
                        TextLine::Caption(index),
                        caption.start,
                        caption.text.clone(),
                    )
                }),
        )
        .collect();
    lines.sort_by_key(|(line, start, _)| (*start, matches!(line, TextLine::Caption(_))));
    lines
}

/// The panel's rows.
pub(super) fn text_items(
    project: &Project,
    timecode: prism_timeline::Timecode,
    duration: RationalTime,
) -> Vec<TextItem> {
    let total = duration.as_seconds_f64();
    text_lines(project)
        .into_iter()
        .map(|(line, start, text)| TextItem {
            kind: if matches!(line, TextLine::Title(_)) {
                "Title"
            } else {
                "Caption"
            }
            .into(),
            text: text.into(),
            timecode: display_timecode_in(start, timecode).into(),
            #[allow(clippy::cast_possible_truncation)]
            ratio: if total > 0.0 {
                (start.as_seconds_f64() / total) as f32
            } else {
                0.0
            },
        })
        .collect()
}

/// The command that gives `line` the text `text`.
fn set_text(project: &Project, line: &TextLine, text: &str) -> Option<Command> {
    let sequence = project.active_sequence()?;
    Some(match line {
        TextLine::Title(index) => Command::UpdateTitle {
            sequence_id: sequence.id,
            title: Title {
                text: text.to_owned(),
                ..sequence.titles.get(*index)?.clone()
            },
        },
        TextLine::Caption(index) => Command::Caption(CaptionCommand::Update {
            sequence_id: sequence.id,
            caption: project
                .captions(sequence.id)
                .get(*index)?
                .clone()
                .retexted(text),
        }),
    })
}

/// Replacing `find` with `replace` in every line that contains it, matching
/// letters' case only with `match_case`: the commands and how many lines
/// change.
pub(super) fn replace_all(
    project: &Project,
    find: &str,
    replace: &str,
    match_case: bool,
) -> (Vec<Command>, usize) {
    if find.is_empty() {
        return (Vec::new(), 0);
    }
    let commands: Vec<Command> = text_lines(project)
        .iter()
        .filter_map(|(line, _, text)| {
            let (changed, count) = super::text_tools::replace_in(text, find, replace, match_case);
            (count > 0).then(|| set_text(project, line, &changed))?
        })
        .collect();
    let count = commands.len();
    (commands, count)
}

impl NativeExportRuntime {
    /// Runs one of the `text.*` commands.
    pub(super) fn text_command(&self, command: &str, ui: &PrismStudio) -> Result<(), String> {
        match command {
            "text.select" => self.select_text_line(ui),
            "text.mark_range" => self.mark_text_range(ui),
            "text.apply" => self.apply_text_line(ui),
            "text.replace_all" => self.replace_all_text(ui),
            _ => Err("Unknown text action".to_owned()),
        }
    }

    fn selected_text_line(
        &self,
        ui: &PrismStudio,
    ) -> Result<(TextLine, RationalTime, String), String> {
        let index = usize::try_from(ui.get_selected_text())
            .map_err(|_| "Select a line first".to_owned())?;
        let project = self.project.borrow();
        let project = project.as_ref().ok_or("Open a project first")?;
        text_lines(project)
            .into_iter()
            .nth(index)
            .ok_or_else(|| "That line is no longer there".to_owned())
    }

    /// Moves the playhead to the selected line and selects it in its own
    /// panel (the title in Effect Controls, the caption in Captions).
    fn select_text_line(&self, ui: &PrismStudio) -> Result<(), String> {
        let (line, start, text) = self.selected_text_line(ui)?;
        self.stop_playback(ui);
        self.seek_time(ui, start);
        match line {
            TextLine::Title(index) => {
                ui.set_selected_title_index(i32::try_from(index).unwrap_or(-1));
                self.update_title_inspector(ui);
            }
            TextLine::Caption(index) => ui.set_selected_caption(i32::try_from(index).unwrap_or(-1)),
        }
        ui.set_text_edit(text.into());
        Ok(())
    }

    /// Marks the visible part of the selected cue for sequence playback and edits.
    fn mark_text_range(&self, ui: &PrismStudio) -> Result<(), String> {
        let (line, start, _) = self.selected_text_line(ui)?;
        let end = {
            let project = self.project.borrow();
            let project = project.as_ref().ok_or("Open a project first")?;
            let sequence = project.active_sequence().ok_or("No sequence available")?;
            let duration = match line {
                TextLine::Title(index) => sequence.titles.get(index).map(|title| title.duration),
                TextLine::Caption(index) => project
                    .captions(sequence.id)
                    .get(index)
                    .map(|cue| cue.duration),
            }
            .ok_or("That line is no longer there")?;
            let length = sequence.duration().map_err(|error| error.to_string())?;
            start
                .checked_add(duration)
                .map_err(|error| error.to_string())?
                .min(length)
        };
        if end <= start {
            return Err("That line falls outside the sequence".to_owned());
        }
        self.sequence_in.set(Some(start));
        self.sequence_out.set(Some(end));
        self.show_sequence_marks(ui);
        ui.set_feedback("Marked the selected text range".into());
        Ok(())
    }

    fn apply_text_line(&self, ui: &PrismStudio) -> Result<(), String> {
        let text = ui.get_text_edit().trim().to_owned();
        if text.is_empty() {
            return Err("Text can't be empty; delete the title or caption instead".to_owned());
        }
        let (line, _, _) = self.selected_text_line(ui)?;
        let command = {
            let project = self.project.borrow();
            set_text(
                project.as_ref().ok_or("Open a project first")?,
                &line,
                &text,
            )
            .ok_or("That line is no longer there")?
        };
        let label = if matches!(line, TextLine::Title(_)) {
            "Edit title text"
        } else {
            "Edit caption"
        };
        self.commit(ui, command, label)?;
        self.update_title_inspector(ui);
        ui.set_feedback("Text updated".into());
        Ok(())
    }

    fn replace_all_text(&self, ui: &PrismStudio) -> Result<(), String> {
        let find = ui.get_text_query().to_string();
        if find.is_empty() {
            return Err("Type what to find first".to_owned());
        }
        let replace = ui.get_text_replace().to_string();
        let (commands, count) = {
            let project = self.project.borrow();
            replace_all(
                project.as_ref().ok_or("Open a project first")?,
                &find,
                &replace,
                ui.text_match_case(),
            )
        };
        if count == 0 {
            ui.set_feedback(format!("No title or caption contains \"{find}\"").into());
            return Ok(());
        }
        self.commit_commands(ui, commands, "Replace text")?;
        self.update_title_inspector(ui);
        ui.set_feedback(
            format!(
                "Replaced in {count} line{}",
                if count == 1 { "" } else { "s" }
            )
            .into(),
        );
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::{TextLine, replace_all, text_lines};
    use prism_commands::CommandEngine;
    use prism_core::{CaptionId, SequenceId, TitleId};
    use prism_project::{
        Caption, Project, RgbaColor, Sequence, Title, TitleAlignment, TitleFontWeight,
    };
    use prism_timeline::RationalTime;

    fn project() -> Result<Project, Box<dyn std::error::Error>> {
        let mut project = Project::new("Text");
        let id = SequenceId::new();
        let title = |seconds: i64, text: &str| -> Result<Title, Box<dyn std::error::Error>> {
            Ok(Title {
                id: TitleId::new(),
                text: text.to_owned(),
                font_family: "Inter".to_owned(),
                font_size: 64.0,
                font_weight: TitleFontWeight::Bold,
                alignment: TitleAlignment::Center,
                fill: RgbaColor {
                    red: 1.0,
                    green: 1.0,
                    blue: 1.0,
                    alpha: 1.0,
                },
                stroke: None,
                background: None,
                start: RationalTime::from_integer(seconds),
                duration: RationalTime::from_integer(2),
            })
        };
        project.sequences.insert(
            id,
            Sequence {
                id,
                name: "Main".to_owned(),
                markers: Vec::new(),
                transitions: Vec::new(),
                titles: vec![title(5, "Chapter two")?, title(0, "Chapter one")?],
                tracks: Vec::new(),
            },
        );
        project.set_captions(
            id,
            vec![Caption {
                id: CaptionId::new(),
                start: RationalTime::from_integer(2),
                duration: RationalTime::from_integer(1),
                text: "In chapter one we cook".to_owned(),
                words: Vec::new(),
                style: None,
                speaker: None,
            }],
        );
        Ok(project)
    }

    #[test]
    fn lines_run_in_time_order_and_replace_all_changes_every_match()
    -> Result<(), Box<dyn std::error::Error>> {
        let mut project = project()?;
        let order: Vec<(TextLine, String)> = text_lines(&project)
            .into_iter()
            .map(|(line, _, text)| (line, text))
            .collect();
        assert_eq!(
            order,
            [
                (TextLine::Title(1), "Chapter one".to_owned()),
                (TextLine::Caption(0), "In chapter one we cook".to_owned()),
                (TextLine::Title(0), "Chapter two".to_owned()),
            ]
        );
        let (commands, count) = replace_all(&project, "hapter", "HAPTER", true);
        assert_eq!(count, 3);
        CommandEngine::execute_transaction(&mut project, "Replace", commands)?;
        let texts: Vec<String> = text_lines(&project)
            .into_iter()
            .map(|(_, _, text)| text)
            .collect();
        assert_eq!(
            texts,
            ["CHAPTER one", "In cHAPTER one we cook", "CHAPTER two"]
        );
        assert_eq!(replace_all(&project, "missing", "x", true).1, 0);
        assert_eq!(replace_all(&project, "cHAPTER", "Part", true).1, 1);
        assert_eq!(replace_all(&project, "cHAPTER", "Part", false).1, 3);
        assert_eq!(
            replace_all(&project, "", "x", true).1,
            0,
            "an empty search changes nothing"
        );
        Ok(())
    }
}
