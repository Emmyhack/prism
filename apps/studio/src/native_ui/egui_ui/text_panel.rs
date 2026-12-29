//! The Text panel: Lines, with find and replace across every title and
//! caption, the lines in time order (filtered by the search) and an editor
//! for the selected line; or Transcript, for editing by text
//! (`transcript_view`).

use super::project_panel::list_row;
use super::widgets::{Action, empty_state, field, text_elided};
use super::{Studio, theme};
use crate::i18n::{en, tr, tr_args};
use crate::native_ui::toolkit::Model;
use egui::{Align2, Color32, Rect, Sense, Stroke, Ui, pos2, vec2};

/// Whether `text` matches the search `query`, ignoring case.
pub(super) fn matches(text: &str, query: &str) -> bool {
    query.is_empty() || text.to_lowercase().contains(&query.to_lowercase())
}

impl Studio {
    pub(super) fn text_panel(&self, ui: &mut Ui, body: Rect) {
        let switch = Rect::from_min_size(body.min, vec2(body.width(), 30.0));
        let view = self.ui.get_text_view();
        let mut x = switch.left() + 4.0;
        for (index, (label, hint)) in (0..).zip([
            (
                en("Lines"),
                en("Every title and caption, to find, replace and edit"),
            ),
            (
                en("Transcript"),
                en("The captions as words: select words to cut them from the sequence"),
            ),
            (
                en("Source"),
                en("The Source monitor clip's transcript: select words to edit them in"),
            ),
        ]) {
            let width = if index == 1 { 90.0 } else { 64.0 };
            let rect = Rect::from_min_size(pos2(x, switch.top() + 3.0), vec2(width, 24.0));
            x += width + 2.0;
            if Action::new(label)
                .hint(hint)
                .quiet()
                .active(view == index)
                .show_at(ui, &self.icons, rect)
                .clicked()
            {
                self.ui.set_text_view(index);
            }
        }
        let body = Rect::from_min_max(pos2(body.left(), switch.bottom()), body.max);
        if view == 2 {
            self.source_transcript_view(ui, body);
            return;
        }
        if view == 1 {
            self.transcript_view(ui, body);
            return;
        }
        let search = Rect::from_min_size(body.min, vec2(body.width(), 70.0));
        let selected = self.ui.get_selected_text();
        let editor = if selected >= 0 { 64.0 } else { 0.0 };
        let footer = Rect::from_min_max(pos2(body.left(), body.bottom() - 32.0), body.max);
        let edit = Rect::from_min_max(
            pos2(body.left(), footer.top() - 1.0 - editor),
            pos2(body.right(), footer.top() - 1.0),
        );
        let list = Rect::from_min_max(
            pos2(body.left(), search.bottom()),
            pos2(body.right(), edit.top()),
        );
        self.text_search(ui, search);
        self.text_lines(ui, list);
        if selected >= 0 {
            let bounds = edit.shrink(4.0);
            let button = Rect::from_center_size(
                pos2(bounds.right() - 35.0, bounds.center().y),
                vec2(70.0, 26.0),
            );
            let field = Rect::from_min_max(bounds.min, pos2(button.left() - 4.0, bounds.bottom()));
            let mut row = ui.new_child(egui::UiBuilder::new().max_rect(field));
            let mut text = self.ui.get_text_edit().to_string();
            let editor = egui::ScrollArea::vertical()
                .id_salt("text-edit-scroll")
                .max_height(56.0)
                .show(&mut row, |ui| {
                    ui.add(
                        egui::TextEdit::multiline(&mut text)
                            .id_salt(("text-edit", selected))
                            .hint_text(tr("Text"))
                            .desired_width(ui.available_width())
                            .desired_rows(2),
                    )
                })
                .inner;
            if editor.changed() {
                self.ui.set_text_edit(text.into());
            }
            let apply = Action::new("Apply")
                .primary()
                .show_at(ui, &self.icons, button);
            #[cfg(test)]
            {
                self.probe.borrow_mut().text_editor = Some((editor.rect, apply.rect));
            }
            if apply.clicked() {
                self.ui.invoke_command_invoked("text.apply".into());
            }
        }
        self.text_footer(ui, footer);
    }

    fn text_footer(&self, ui: &mut Ui, footer: Rect) {
        let painter = ui.painter();
        painter.hline(
            footer.x_range(),
            footer.top() - 0.5,
            Stroke::new(1.0, theme::divider()),
        );
        // Right to left: Import, Mark Range, Transcribe; Import's label
        // shortens and the count hides when the panel is narrow.
        let wide = footer.width() >= 360.0;
        let (import_label, import_width) = if wide {
            (en("Import Transcript…"), 136.0)
        } else {
            (en("Import…"), 72.0)
        };
        let slot = |right: f32, width: f32| {
            Rect::from_min_max(
                pos2(right - width, footer.center().y - 13.0),
                pos2(right, footer.center().y + 13.0),
            )
        };
        let bounds = slot(footer.right() - 4.0, import_width);
        let mark_bounds = slot(bounds.left() - 4.0, 94.0);
        let transcribe_bounds = slot(mark_bounds.left() - 4.0, 90.0);
        if transcribe_bounds.left() - footer.left() >= 160.0 {
            let items = self.ui.get_text_items();
            let titles = items
                .iter()
                .filter(|item| item.kind.as_str() == "Title")
                .count();
            painter.text(
                pos2(footer.left() + 8.0, footer.center().y),
                Align2::LEFT_CENTER,
                tr_args(
                    "{} titles · {} captions",
                    &[
                        &titles.to_string(),
                        &(items.row_count() - titles).to_string(),
                    ],
                ),
                theme::font(11.0),
                theme::text_dim(),
            );
        }
        let import = Action::new(import_label)
            .enabled(self.ui.get_has_project())
            .hint("Import a timed WebVTT or SRT file and replace the sequence captions")
            .show_at(ui, &self.icons, bounds);
        #[cfg(test)]
        {
            self.probe.borrow_mut().text_import = Some(import.rect);
        }
        let mark = Action::new("Mark Range")
            .enabled(self.ui.get_selected_text() >= 0)
            .hint("Set sequence In and Out to the selected caption or title")
            .show_at(ui, &self.icons, mark_bounds);
        #[cfg(test)]
        {
            self.probe.borrow_mut().text_mark_range = Some(mark.rect);
        }
        if mark.clicked() {
            self.ui.invoke_command_invoked("text.mark_range".into());
        }
        let transcribe = self.transcribe_button(ui, transcribe_bounds);
        #[cfg(test)]
        {
            self.probe.borrow_mut().text_transcribe = Some(transcribe.rect);
        }
        #[cfg(not(test))]
        let _ = transcribe;
        if import.clicked() {
            self.ui
                .invoke_command_invoked("caption.import_captions".into());
        }
    }

    /// Find, Replace with and Replace All.
    fn text_search(&self, ui: &mut Ui, rect: Rect) {
        let mut area = ui.new_child(egui::UiBuilder::new().max_rect(rect.shrink(4.0)));
        area.spacing_mut().item_spacing.y = 4.0;
        let width = area.available_width();
        let mut query = self.ui.get_text_query().to_string();
        field(
            &mut area,
            &self.icons,
            &mut query,
            "Find in titles and captions",
            true,
            width,
        );
        if query != self.ui.get_text_query().as_str() {
            self.ui.set_text_query(query.into());
        }
        area.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            let mut replace = self.ui.get_text_replace().to_string();
            field(
                ui,
                &self.icons,
                &mut replace,
                "Replace with",
                false,
                width - 108.0,
            );
            if replace != self.ui.get_text_replace().as_str() {
                self.ui.set_text_replace(replace.into());
            }
            let enabled = !self.ui.get_text_query().is_empty();
            if Action::new("Replace All")
                .hint("Replace in every title and caption, as one step")
                .enabled(enabled)
                .size(100.0, 28.0)
                .show(ui, &self.icons)
                .clicked()
            {
                self.ui.invoke_command_invoked("text.replace_all".into());
            }
        });
    }

    /// The lines that match the search, each with its kind and timecode.
    fn text_lines(&self, ui: &mut Ui, list: Rect) {
        let items = self.ui.get_text_items();
        let query = self.ui.get_text_query();
        let selected = self.ui.get_selected_text();
        let mut rows = ui.new_child(egui::UiBuilder::new().max_rect(list));
        egui::ScrollArea::vertical()
            .id_salt("text-lines")
            .auto_shrink(false)
            .show(&mut rows, |ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                if items.row_count() == 0 {
                    let (rect, _) =
                        ui.allocate_exact_size(vec2(ui.available_width(), 120.0), Sense::hover());
                    empty_state(
                        ui,
                        rect,
                        "No text yet",
                        "Titles and captions on the sequence appear here.",
                    );
                }
                let mut shown = 0;
                for (index, item) in items.iter().enumerate() {
                    if !matches(&item.text, &query) {
                        continue;
                    }
                    shown += 1;
                    let index = i32::try_from(index).unwrap_or(-1);
                    let (rect, response) = list_row(ui, 30.0, selected == index);
                    super::widgets::describe_row(&response, selected == index, &item.text);
                    let painter = ui.painter();
                    let title = item.kind.as_str() == "Title";
                    let badge = Rect::from_min_size(rect.min + vec2(8.0, 7.0), vec2(22.0, 16.0));
                    painter.rect_filled(
                        badge,
                        3.0,
                        if title {
                            Color32::from_rgb(0x4f, 0x43, 0x6a)
                        } else {
                            theme::RAISED
                        },
                    );
                    painter.text(
                        badge.center(),
                        Align2::CENTER_CENTER,
                        if title { "T" } else { "CC" },
                        theme::bold(9.0),
                        theme::TEXT_STRONG,
                    );
                    let summary = item.text.replace('\n', " / ");
                    text_elided(
                        painter,
                        rect.left() + 38.0,
                        rect.center().y,
                        &summary,
                        theme::font(12.0),
                        theme::TEXT,
                        rect.width() - 150.0,
                    );
                    painter.text(
                        pos2(rect.right() - 10.0, rect.center().y),
                        Align2::RIGHT_CENTER,
                        item.timecode.as_str(),
                        egui::FontId::monospace(11.0),
                        theme::text_dim(),
                    );
                    response.widget_info(|| {
                        egui::WidgetInfo::selected(
                            egui::WidgetType::SelectableLabel,
                            true,
                            selected == index,
                            item.text.as_str(),
                        )
                    });
                    if response.clicked() {
                        self.ui.set_selected_text(index);
                        self.ui.invoke_command_invoked("text.select".into());
                    }
                }
                if items.row_count() > 0 && shown == 0 {
                    let (rect, _) =
                        ui.allocate_exact_size(vec2(ui.available_width(), 40.0), Sense::hover());
                    ui.painter().text(
                        rect.center(),
                        Align2::CENTER_CENTER,
                        tr("No matches"),
                        theme::font(12.0),
                        theme::text_dim(),
                    );
                }
            });
    }
}

#[cfg(test)]
mod tests {
    use super::matches;

    #[test]
    fn the_search_ignores_case_and_an_empty_search_shows_everything() {
        assert!(matches("Chapter One", "chapter"));
        assert!(matches("anything", ""));
        assert!(!matches("Intro", "outro"));
    }
}
