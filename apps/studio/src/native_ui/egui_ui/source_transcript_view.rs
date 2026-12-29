//! The Text panel's Source view (`docs/QUESTIONS.md`, "Source transcripts
//! (#718)"): the transcript of the media in the Source monitor as flowing
//! words. A click marks a word as the source In and Out, Shift+click
//! extends the marks to it, and Insert or Overwrite edits the marked words
//! into the sequence. Without a transcript, Transcribe Source makes one.

use super::widgets::{Action, empty_state};
use super::{Studio, theme};
use crate::i18n::{en, tr, tr_with};
use egui::{Align2, Rect, Stroke, Ui, pos2, vec2};
use prism_project::TranscriptWord;

const FOOTER: f32 = 36.0;

impl Studio {
    pub(super) fn source_transcript_view(&self, ui: &mut Ui, body: Rect) {
        let footer = Rect::from_min_max(pos2(body.left(), body.bottom() - FOOTER), body.max);
        let list = Rect::from_min_max(body.min, pos2(body.right(), footer.top()));
        if !self.ui.get_source_ready() {
            empty_state(
                ui,
                body,
                "No source open",
                "Open a clip in the Source monitor to see its transcript.",
            );
            return;
        }
        let words = self.runtime.source_transcript(&self.ui);
        if words.is_empty() {
            self.runtime.source_words.set(None);
            empty_state(
                ui,
                list,
                "This source has no transcript",
                "Transcribe it on this computer to mark and edit it by its words.",
            );
        } else {
            self.source_words(ui, list, &words);
        }
        self.source_transcript_footer(ui, footer, &words);
    }

    fn source_words(&self, ui: &mut Ui, list: Rect, words: &[TranscriptWord]) {
        let chosen = self.chosen_source_words(words);
        let mut area = ui.new_child(egui::UiBuilder::new().max_rect(list.shrink(6.0)));
        egui::ScrollArea::vertical()
            .id_salt("source-transcript")
            .auto_shrink(false)
            .show(&mut area, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = vec2(4.0, 4.0);
                    for (index, word) in words.iter().enumerate() {
                        let selected =
                            chosen.is_some_and(|(first, last)| (first..=last).contains(&index));
                        let label = ui
                            .selectable_label(selected, &word.text)
                            .on_hover_text(self.runtime.display_timecode(word.start));
                        #[cfg(test)]
                        self.probe.borrow_mut().source_words.push(label.rect);
                        if label.clicked() {
                            self.choose_source_word(ui, index);
                        }
                    }
                });
            });
    }

    /// Selects word `index`, or with Shift extends the selection from its
    /// anchor to it, and marks the selection in the Source monitor.
    fn choose_source_word(&self, ui: &Ui, index: usize) {
        let extend = ui.input(|input| input.modifiers.shift);
        let anchor = match self.runtime.source_words.get() {
            Some((anchor, _)) if extend => anchor,
            _ => index,
        };
        match self.runtime.mark_source_words(&self.ui, anchor, index) {
            Ok(()) => self.runtime.source_words.set(Some((anchor, index))),
            Err(message) => self.ui.set_feedback(message.into()),
        }
    }

    /// The selected words, first and last, while they are in `words`.
    fn chosen_source_words(&self, words: &[TranscriptWord]) -> Option<(usize, usize)> {
        let (anchor, end) = self.runtime.source_words.get()?;
        let (first, last) = (anchor.min(end), anchor.max(end));
        (last < words.len()).then_some((first, last))
    }

    fn source_transcript_footer(&self, ui: &mut Ui, footer: Rect, words: &[TranscriptWord]) {
        let painter = ui.painter();
        painter.hline(
            footer.x_range(),
            footer.top() - 0.5,
            Stroke::new(1.0, theme::divider()),
        );
        let top = footer.top() + 5.0;
        let chosen = self.chosen_source_words(words);
        let status = match chosen {
            Some((first, last)) if first == last => tr("1 word selected").into_owned(),
            Some((first, last)) => tr_with("{} words selected", &(last - first + 1).to_string()),
            None => tr_with("{} words", &words.len().to_string()),
        };
        painter.text(
            pos2(footer.left() + 8.0, top + 13.0),
            Align2::LEFT_CENTER,
            status,
            theme::font(11.0),
            theme::text_dim(),
        );
        let edits = [
            (
                en("Overwrite"),
                en("Overwrite the marked words into the sequence at the playhead"),
                "source.overwrite",
                80.0,
            ),
            (
                en("Insert"),
                en("Insert the marked words into the sequence at the playhead"),
                "source.insert",
                60.0,
            ),
        ];
        // Without a transcript, Transcribe Source takes the edits' place.
        let left = if words.is_empty() {
            footer.right()
        } else {
            self.footer_row(ui, (footer.right() - 4.0, top), &edits, chosen.is_some())
        };
        let running = self.runtime.transcription.borrow().is_some();
        let rect = Rect::from_min_size(pos2(left - 124.0, top), vec2(120.0, 26.0));
        if rect.left() > footer.left() + 110.0 {
            let button = Action::new(if running {
                en("Cancel")
            } else {
                en("Transcribe Source")
            })
            .hint(en("Recognise this source's speech on this computer"))
            .quiet()
            .show_at(ui, &self.icons, rect);
            #[cfg(test)]
            {
                self.probe.borrow_mut().transcribe_source = Some(button.rect);
            }
            if button.clicked() {
                self.ui.invoke_command_invoked("media.transcribe".into());
            }
        }
    }
}
