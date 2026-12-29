//! The Text panel's Transcript view: the sequence's captions as flowing
//! words. A click selects a word and moves the playhead to it, Shift+click
//! extends the selection, and the footer cuts the selection from the
//! sequence (Delete closes the gap, Lift leaves it), marks it, or removes
//! every long pause or filler word. The word under the playhead is lit,
//! fillers are amber and words matching the search are underlined.

use super::text_panel::matches;
use super::widgets::{Action, empty_state, field};
use super::{Studio, theme};
use crate::i18n::{en, tr, tr_with};
use crate::native_ui::TranscriptWordItem;
use crate::native_ui::toolkit::Model;
use egui::{Align2, Rect, Sense, Stroke, Ui, pos2, vec2};

/// Footer height: selection actions above, whole-transcript actions below.
const FOOTER: f32 = 64.0;
const SEARCH: f32 = 38.0;

impl Studio {
    pub(super) fn transcript_view(&self, ui: &mut Ui, body: Rect) {
        let search = Rect::from_min_size(body.min, vec2(body.width(), SEARCH));
        let footer = Rect::from_min_max(pos2(body.left(), body.bottom() - FOOTER), body.max);
        let list = Rect::from_min_max(
            pos2(body.left(), search.bottom()),
            pos2(body.right(), footer.top()),
        );
        let mut area = ui.new_child(egui::UiBuilder::new().max_rect(search.shrink(4.0)));
        let mut query = self.ui.get_text_query().to_string();
        let width = area.available_width();
        field(
            &mut area,
            &self.icons,
            &mut query,
            "Find in the transcript",
            true,
            width,
        );
        if query != self.ui.get_text_query().as_str() {
            self.ui.set_text_query(query.into());
        }
        let words: Vec<TranscriptWordItem> = self.ui.get_transcript_words().iter().collect();
        if words.is_empty() {
            empty_state(
                ui,
                list,
                "No transcript yet",
                "Transcribe the sequence, or import a transcript, to edit by text.",
            );
        } else {
            self.transcript_words(ui, list, &words);
        }
        self.transcript_footer(ui, footer, &words);
    }

    fn transcript_words(&self, ui: &mut Ui, list: Rect, words: &[TranscriptWordItem]) {
        let (from, to) = (self.ui.get_transcript_from(), self.ui.get_transcript_to());
        let (low, high) = (from.min(to), from.max(to));
        let playhead = self.ui.get_playhead_ratio();
        let query = self.ui.get_text_query();
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(list.shrink2(vec2(8.0, 4.0))));
        egui::ScrollArea::vertical()
            .id_salt("transcript-words")
            .auto_shrink(false)
            .show(&mut child, |ui| {
                ui.spacing_mut().item_spacing = vec2(0.0, 2.0);
                let mut index = 0;
                let mut speaker = "";
                // One paragraph per caption, named where a speaker's turn
                // begins (#720).
                while index < words.len() {
                    let caption = words[index].caption;
                    let said_by = words[index].speaker.as_str();
                    if !said_by.is_empty() && said_by != speaker {
                        self.speaker_label(ui, said_by);
                    }
                    speaker = said_by;
                    let end = words[index..]
                        .iter()
                        .position(|word| word.caption != caption)
                        .map_or(words.len(), |offset| index + offset);
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing.x = 0.0;
                        for (at, word) in (index..end).zip(&words[index..end]) {
                            let at = i32::try_from(at).unwrap_or(-1);
                            let selected = low >= 0 && (low..=high).contains(&at);
                            let current = playhead >= word.ratio && playhead < word.end_ratio;
                            let found = !query.is_empty() && matches(&word.text, &query);
                            self.transcript_word(ui, word, at, (selected, current, found));
                        }
                    });
                    ui.add_space(8.0);
                    index = end;
                }
            });
    }

    /// One word; a click selects it (Shift extends) and seeks there.
    fn transcript_word(
        &self,
        ui: &mut Ui,
        word: &TranscriptWordItem,
        index: i32,
        (selected, current, found): (bool, bool, bool),
    ) {
        let colour = if current {
            theme::ACCENT_TEXT
        } else if word.filler {
            theme::WARNING
        } else {
            theme::TEXT
        };
        let galley =
            ui.painter()
                .layout_no_wrap(format!("{} ", word.text), theme::font(13.0), colour);
        let (rect, response) =
            ui.allocate_exact_size(galley.size() + vec2(0.0, 4.0), Sense::click());
        super::widgets::describe_as(&response, egui::WidgetType::Button, &word.text);
        #[cfg(test)]
        {
            self.probe.borrow_mut().transcript_words.push(rect);
        }
        let painter = ui.painter();
        if selected {
            painter.rect_filled(rect, 2.0, theme::SELECTED);
        } else if response.hovered() {
            painter.rect_filled(rect, 2.0, theme::HOVER);
        }
        let text_width = galley.size().x;
        painter.galley(rect.min + vec2(0.0, 2.0), galley, colour);
        if found {
            let space = painter
                .layout_no_wrap(" ".into(), theme::font(13.0), colour)
                .size()
                .x;
            painter.hline(
                rect.left()..=rect.left() + text_width - space,
                rect.bottom() - 1.0,
                Stroke::new(1.5, theme::ACCENT),
            );
        }
        let hint = tr(if word.estimated {
            "Click to select and move here; Shift+click to extend. Timing estimated from the caption."
        } else {
            "Click to select and move here; Shift+click to extend"
        });
        let response = response.on_hover_text(hint);
        response.context_menu(|ui| self.word_speaker_menu(ui, index));
        if response.clicked() {
            let from = self.ui.get_transcript_from();
            if ui.input(|input| input.modifiers.shift) && from >= 0 {
                self.ui.set_transcript_to(index);
            } else {
                self.ui.set_transcript_from(index);
                self.ui.set_transcript_to(index);
                self.ui.invoke_seek(word.ratio);
            }
        }
    }

    /// A speaker's name above their turn; right-click renames them
    /// throughout.
    fn speaker_label(&self, ui: &mut Ui, name: &str) {
        let label = ui
            .add(
                egui::Label::new(
                    egui::RichText::new(name)
                        .font(theme::font(11.0))
                        .color(theme::ACCENT_TEXT),
                )
                .sense(Sense::click()),
            )
            .on_hover_text(tr("Right-click to rename this speaker throughout"));
        #[cfg(test)]
        self.probe
            .borrow_mut()
            .speaker_labels
            .push((name.to_owned(), label.rect));
        label.context_menu(|ui| {
            let id = ui.id().with(("rename-speaker", name));
            let mut draft = ui.data_mut(|data| {
                data.get_temp_mut_or_insert_with(id, || name.to_owned())
                    .clone()
            });
            ui.label(tr("Rename speaker"));
            let field = ui.text_edit_singleline(&mut draft);
            ui.data_mut(|data| data.insert_temp(id, draft.clone()));
            let enter = field.lost_focus() && ui.input(|input| input.key_pressed(egui::Key::Enter));
            if ui.button(tr("Rename")).clicked() || enter {
                if let Err(message) = self.runtime.rename_speaker(&self.ui, name, &draft) {
                    self.ui.set_feedback(message.into());
                }
                ui.data_mut(|data| data.remove::<String>(id));
                ui.close();
            }
        });
    }

    /// The menu on a word: give its caption (or every selected word's
    /// caption, when it is selected) a speaker.
    fn word_speaker_menu(&self, ui: &mut Ui, index: i32) {
        let (from, to) = (self.ui.get_transcript_from(), self.ui.get_transcript_to());
        let in_selection = from >= 0 && (from.min(to)..=from.max(to)).contains(&index);
        ui.menu_button(tr("Speaker"), |ui| {
            let names = self.runtime.caption_speakers();
            let fresh = crate::native_ui::caption_speakers::new_speaker_name(&names);
            for (name, label) in names
                .iter()
                .map(|name| (name.clone(), name.clone()))
                .chain([(fresh.clone(), tr_with("New Speaker ({})", &fresh))])
            {
                if ui.button(label).clicked() {
                    if !in_selection {
                        self.ui.set_transcript_from(index);
                        self.ui.set_transcript_to(index);
                    }
                    if let Err(message) = self.runtime.set_selection_speaker(&self.ui, &name) {
                        self.ui.set_feedback(message.into());
                    }
                    ui.close();
                }
            }
        });
    }

    fn transcript_footer(&self, ui: &mut Ui, footer: Rect, words: &[TranscriptWordItem]) {
        let painter = ui.painter();
        painter.hline(
            footer.x_range(),
            footer.top() - 0.5,
            Stroke::new(1.0, theme::divider()),
        );
        let (from, to) = (self.ui.get_transcript_from(), self.ui.get_transcript_to());
        let chosen = usize::try_from(from.min(to))
            .ok()
            .zip(usize::try_from(from.max(to)).ok())
            .and_then(|(first, last)| words.get(first..=last));
        let top = footer.top() + 4.0;
        let status = match chosen {
            Some(chosen) if !chosen.is_empty() => {
                let count = chosen.len();
                if count == 1 {
                    tr("1 word selected").into_owned()
                } else {
                    tr_with("{} words selected", &count.to_string())
                }
            }
            _ => tr_with("{} words", &words.len().to_string()),
        };
        painter.text(
            pos2(footer.left() + 8.0, top + 13.0),
            Align2::LEFT_CENTER,
            status,
            theme::font(11.0),
            theme::text_dim(),
        );
        let has = chosen.is_some_and(|chosen| !chosen.is_empty());
        let selection = [
            (
                en("Mark"),
                en("Set sequence In and Out to the selected words"),
                "transcript.mark",
                52.0,
            ),
            (
                en("Lift"),
                en("Remove the selected words' time from the tracks, leaving a gap"),
                "transcript.lift",
                48.0,
            ),
            (
                en("Delete"),
                en("Remove the selected words' time and close the gap"),
                "transcript.delete",
                62.0,
            ),
        ];
        self.footer_row(ui, (footer.right() - 4.0, top), &selection, has);
        let whole = [
            (
                en("Remove Fillers"),
                en("Cut every um, uh and similar filler word, closing the gaps"),
                "transcript.fillers",
                110.0,
            ),
            (
                en("Remove Pauses"),
                en("Cut silences over 1 s between words down to 0.5 s, closing the gaps"),
                "transcript.pauses",
                110.0,
            ),
        ];
        let left = self.footer_row(
            ui,
            (footer.right() - 4.0, top + 30.0),
            &whole,
            !words.is_empty(),
        );
        let transcribe = Rect::from_min_size(pos2(left - 94.0, top + 30.0), vec2(90.0, 26.0));
        if transcribe.left() > footer.left() {
            self.transcribe_button(ui, transcribe);
        }
    }

    /// Buttons (label, hint, command, width) right to left from `right` at
    /// `top`; returns where the row ends on the left.
    pub(super) fn footer_row(
        &self,
        ui: &mut Ui,
        (mut right, top): (f32, f32),
        buttons: &[(&str, &str, &'static str, f32)],
        enabled: bool,
    ) -> f32 {
        for (label, hint, command, width) in buttons {
            let rect = Rect::from_min_size(pos2(right - width, top), vec2(*width, 26.0));
            right -= width + 4.0;
            let button =
                Action::new(label)
                    .hint(*hint)
                    .enabled(enabled)
                    .show_at(ui, &self.icons, rect);
            #[cfg(test)]
            {
                self.probe
                    .borrow_mut()
                    .transcript_buttons
                    .push((command, button.rect));
            }
            if button.clicked() {
                self.ui.invoke_command_invoked((*command).into());
            }
        }
        right
    }
}
