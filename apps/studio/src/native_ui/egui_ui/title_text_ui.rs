//! The Properties panel's text tools (`docs/QUESTIONS.md`, "Title text
//! styles and layers"): the chosen title's Text Style, the Layers list of
//! the sequence's titles, Find and Replace across titles and captions, and
//! Spelling.

use super::property_list::{Open, note, row, section};
use super::widgets::Action;
use super::{Studio, theme};
use crate::i18n::{en, tr, tr_with};
use egui::{DragValue, Ui};
use prism_project::{RgbaColor, TitleShadow, TitleStyle};

/// A new shadow: down and to the right, soft and mostly opaque black.
const NEW_SHADOW: TitleShadow = TitleShadow {
    color: RgbaColor {
        red: 0.0,
        green: 0.0,
        blue: 0.0,
        alpha: 0.75,
    },
    distance: 6.0,
    angle: 45.0,
    softness: 4.0,
};

/// Spelling shows at most this many words, so a long transcript stays short.
const SPELLING_ROWS: usize = 12;

impl Studio {
    /// Italic, capitals and underline, spacing, offset and shadow, applied
    /// with the rest of the title by Apply Title.
    pub(super) fn title_style_controls(&self, ui: &mut Ui) {
        if !section(
            ui,
            &self.icons,
            "Text Style",
            &Open::Local(true),
            true,
            None,
        )
        .0
        {
            return;
        }
        let mut style = self.ui.title_style_draft();
        row(ui, "Style", |ui| {
            for (label, on) in [
                (en("Italic"), &mut style.italic),
                (en("All Caps"), &mut style.all_caps),
                (en("Underline"), &mut style.underline),
            ] {
                if Action::new(label)
                    .quiet()
                    .active(*on)
                    .height(24.0)
                    .show(ui, &self.icons)
                    .clicked()
                {
                    *on = !*on;
                }
            }
        });
        row(ui, "Tracking", |ui| {
            let mut tracking = style.tracking * 1000.0;
            if ui
                .add(
                    DragValue::new(&mut tracking)
                        .range(-200.0..=1000.0)
                        .speed(2.0),
                )
                .on_hover_text(tr("Letter spacing, in thousandths of the font size"))
                .changed()
            {
                style.tracking = tracking / 1000.0;
            }
        });
        row(ui, "Leading", |ui| {
            ui.add(
                DragValue::new(&mut style.leading)
                    .range(0.5..=3.0)
                    .speed(0.01)
                    .fixed_decimals(2)
                    .suffix("×"),
            )
            .on_hover_text(tr("Line spacing, as a multiple of the font's"));
        });
        row(ui, "Offset", |ui| {
            for (axis, value) in ["X", "Y"].into_iter().zip(&mut style.offset) {
                let mut percent = *value * 100.0;
                if ui
                    .add(
                        DragValue::new(&mut percent)
                            .range(-100.0..=100.0)
                            .speed(0.5)
                            .prefix(format!("{axis} "))
                            .suffix("%"),
                    )
                    .changed()
                {
                    *value = percent / 100.0;
                }
            }
        });
        self.shadow_rows(ui, &mut style);
        if style != self.ui.title_style_draft() {
            self.ui.set_title_style_draft(style);
        }
    }

    fn shadow_rows(&self, ui: &mut Ui, style: &mut TitleStyle) {
        row(ui, "Shadow", |ui| {
            let on = style.shadow.is_some();
            if Action::new(if on { "On" } else { "Off" })
                .quiet()
                .active(on)
                .size(54.0, 24.0)
                .show(ui, &self.icons)
                .clicked()
            {
                style.shadow = (!on).then_some(NEW_SHADOW);
            }
            if on {
                let mut colour = self.ui.title_shadow_color();
                if ui
                    .add(egui::TextEdit::singleline(&mut colour).desired_width(90.0))
                    .on_hover_text(tr("Shadow colour, #RRGGBBAA"))
                    .changed()
                {
                    self.ui.set_title_shadow_color(colour);
                }
            }
        });
        let Some(shadow) = &mut style.shadow else {
            return;
        };
        row(ui, "Distance", |ui| {
            ui.add(
                DragValue::new(&mut shadow.distance)
                    .range(0.0..=200.0)
                    .speed(0.2)
                    .suffix(" px"),
            );
            ui.add(
                DragValue::new(&mut shadow.angle)
                    .range(0.0..=360.0)
                    .speed(1.0)
                    .suffix("°"),
            )
            .on_hover_text(tr("Direction, clockwise from right"));
        });
        row(ui, "Softness", |ui| {
            ui.add(
                DragValue::new(&mut shadow.softness)
                    .range(0.0..=50.0)
                    .speed(0.2)
                    .suffix(" px"),
            );
        });
    }

    /// The sequence's titles, those at the playhead marked; a click chooses
    /// one to edit.
    pub(super) fn title_layers(&self, ui: &mut Ui) {
        let layers = self.runtime.title_layers();
        if layers.is_empty()
            || !section(ui, &self.icons, "Layers", &Open::Local(true), false, None).0
        {
            return;
        }
        let selected = usize::try_from(self.ui.get_selected_title_index()).ok();
        for layer in layers.iter().rev() {
            let text = format!(
                "{} {}   {:.1}–{:.1}s",
                if layer.live { "●" } else { "○" },
                layer.label,
                layer.start,
                layer.end
            );
            let clicked = ui
                .selectable_label(
                    selected == Some(layer.index),
                    egui::RichText::new(text).font(theme::font(11.0)),
                )
                .on_hover_text(if layer.live {
                    tr("Shows at the playhead")
                } else {
                    tr("Not at the playhead")
                })
                .clicked();
            if clicked {
                self.ui
                    .set_selected_title_index(i32::try_from(layer.index).unwrap_or(-1));
                self.ui
                    .invoke_command_invoked("timeline.select_title".into());
            }
        }
        note(
            ui,
            "Top of the list draws on top. ● shows at the playhead.",
            10.0,
            theme::text_faint(),
        );
    }

    /// Find and Replace, then Spelling, over every title and caption.
    pub(super) fn text_tools(&self, ui: &mut Ui) {
        if section(
            ui,
            &self.icons,
            "Find and Replace",
            &Open::Local(true),
            false,
            None,
        )
        .0
        {
            self.find_and_replace(ui);
        }
        if section(ui, &self.icons, "Spelling", &Open::Local(true), false, None).0 {
            self.spelling(ui);
        }
    }

    /// The Text panel's Find and Replace, here too.
    fn find_and_replace(&self, ui: &mut Ui) {
        row(ui, "Find", |ui| {
            let mut find = self.ui.get_text_query().to_string();
            let field = ui.add(
                egui::TextEdit::singleline(&mut find)
                    .hint_text(tr("Words to find"))
                    .desired_width(ui.available_width()),
            );
            #[cfg(test)]
            {
                self.probe.borrow_mut().find_text = Some(field.rect);
            }
            if field.changed() {
                self.ui.set_text_query(find.into());
            }
        });
        row(ui, "Replace", |ui| {
            let mut with = self.ui.get_text_replace().to_string();
            if ui
                .add(
                    egui::TextEdit::singleline(&mut with)
                        .hint_text(tr("Replace with"))
                        .desired_width(ui.available_width()),
                )
                .changed()
            {
                self.ui.set_text_replace(with.into());
            }
        });
        ui.horizontal(|ui| {
            let mut match_case = self.ui.text_match_case();
            if ui.checkbox(&mut match_case, tr("Match case")).changed() {
                self.ui.set_text_match_case(match_case);
            }
            let replace = Action::new("Replace All")
                .primary()
                .enabled(!self.ui.get_text_query().is_empty())
                .show(ui, &self.icons)
                .on_hover_text(tr(
                    "Replace in every title and caption, as one undoable step",
                ));
            #[cfg(test)]
            {
                self.probe.borrow_mut().replace_all = Some(replace.rect);
            }
            if replace.clicked() {
                self.ui.invoke_command_invoked("text.replace_all".into());
            }
        });
    }

    fn spelling(&self, ui: &mut Ui) {
        let Some(words) = self.runtime.misspellings() else {
            note(
                ui,
                "Spell check needs the system word list, which this computer does not have.",
                11.0,
                theme::text_dim(),
            );
            return;
        };
        if words.is_empty() {
            note(
                ui,
                "No unknown words in titles or captions.",
                11.0,
                theme::text_dim(),
            );
            return;
        }
        for misspelling in words.iter().take(SPELLING_ROWS) {
            ui.horizontal(|ui| {
                ui.label(
                    egui::RichText::new(&misspelling.word)
                        .font(theme::font(12.0))
                        .color(theme::ERROR)
                        .underline(),
                );
                ui.label(
                    egui::RichText::new(&misspelling.place)
                        .font(theme::font(10.0))
                        .color(theme::text_faint()),
                );
                let add = Action::new("Add to Dictionary")
                    .quiet()
                    .height(22.0)
                    .show(ui, &self.icons);
                #[cfg(test)]
                if self.probe.borrow().add_word.is_none() {
                    self.probe.borrow_mut().add_word = Some(add.rect);
                }
                if add.clicked() {
                    self.runtime.add_to_dictionary(&self.ui, &misspelling.word);
                }
            });
        }
        if words.len() > SPELLING_ROWS {
            note(
                ui,
                &tr_with("And {} more.", &(words.len() - SPELLING_ROWS).to_string()),
                10.0,
                theme::text_faint(),
            );
        }
        note(
            ui,
            "Checked on this computer against the system word list and your dictionary.",
            10.0,
            theme::text_faint(),
        );
    }
}
