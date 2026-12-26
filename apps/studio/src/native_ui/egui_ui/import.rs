//! Import: sources at the left, footage in the middle, settings at the right,
//! laid out as designed.

use super::widgets::{Action, empty_state, field};
use super::{Studio, theme};
use crate::i18n::{en, tr, tr_args};
use crate::native_ui::toolkit::Model;
use egui::{Align2, Rect, Sense, Stroke, Ui, pos2, vec2};

const GAP: f32 = 3.0;

/// The label of the media sort order and of the media filter.
fn sort_label(sort: i32) -> &'static str {
    match sort {
        0 => en("Project order"),
        1 => en("Name A–Z"),
        _ => en("Name Z–A"),
    }
}

fn filter_label(filter: i32) -> &'static str {
    match filter {
        0 => en("All media"),
        1 => en("In sequence"),
        2 => en("Unused"),
        _ => en("Offline"),
    }
}

fn wrapped(ui: &mut Ui, text: &str, font: egui::FontId, colour: egui::Color32) {
    ui.add(egui::Label::new(egui::RichText::new(text).font(font).color(colour)).wrap());
}

impl Studio {
    pub(super) fn import(&self, ui: &mut Ui) {
        let rect = ui.max_rect().shrink(GAP);
        let left = Rect::from_min_size(rect.min, vec2(210.0, rect.height()));
        let right = Rect::from_min_max(pos2(rect.right() - 260.0, rect.top()), rect.max);
        let middle = Rect::from_min_max(
            pos2(left.right() + GAP, rect.top()),
            pos2(right.left() - GAP, rect.bottom()),
        );
        for panel in [left, middle, right] {
            ui.painter().rect_filled(panel, 0.0, theme::PANEL);
        }
        self.import_sources(&mut ui.new_child(egui::UiBuilder::new().max_rect(left.shrink(12.0))));
        self.import_footage(&mut ui.new_child(egui::UiBuilder::new().max_rect(middle)));
        self.import_settings(
            &mut ui.new_child(egui::UiBuilder::new().max_rect(right.shrink(14.0))),
        );
    }

    fn import_sources(&self, ui: &mut Ui) {
        ui.spacing_mut().item_spacing.y = 6.0;
        let width = ui.available_width();
        ui.label(
            egui::RichText::new(tr("Project"))
                .font(theme::font(11.0))
                .color(theme::text_dim()),
        );
        let (card, _) = ui.allocate_exact_size(vec2(width, 30.0), Sense::hover());
        let painter = ui.painter();
        painter.rect_filled(card, 3.0, theme::RAISED);
        painter.text(
            pos2(card.left() + 10.0, card.center().y),
            Align2::LEFT_CENTER,
            tr("Project media"),
            theme::font(12.0),
            theme::TEXT_STRONG,
        );
        painter.text(
            pos2(card.right() - 10.0, card.center().y),
            Align2::RIGHT_CENTER,
            self.ui.get_media_count().to_string(),
            theme::font(11.0),
            theme::text_dim(),
        );
        ui.add_space(10.0);
        ui.label(
            egui::RichText::new(tr("Locations"))
                .font(theme::font(11.0))
                .color(theme::text_dim()),
        );
        if Action::new("Browse files…")
            .icon("folder-open")
            .hint("Choose video or audio on your computer")
            .quiet()
            .size(width, 30.0)
            .show(ui, &self.icons)
            .clicked()
        {
            self.ui
                .invoke_command_invoked("project.import_media".into());
        }
        ui.with_layout(egui::Layout::bottom_up(egui::Align::Min), |ui| {
            wrapped(
                ui,
                &tr("Your original files stay in place. Prism saves references to your footage."),
                theme::font(11.0),
                theme::text_faint(),
            );
        });
    }

    fn import_footage(&self, ui: &mut Ui) {
        let rect = ui.max_rect();
        let bar = Rect::from_min_size(rect.min, vec2(rect.width(), 40.0));
        let footer = Rect::from_min_max(pos2(rect.left(), rect.bottom() - 48.0), rect.max);
        let body = Rect::from_min_max(
            pos2(rect.left(), bar.bottom() + 1.0),
            pos2(rect.right(), footer.top() - 1.0),
        );
        let painter = ui.painter().clone();
        painter.hline(
            rect.x_range(),
            bar.bottom() + 0.5,
            Stroke::new(1.0, theme::divider()),
        );
        painter.hline(
            rect.x_range(),
            footer.top() - 0.5,
            Stroke::new(1.0, theme::divider()),
        );
        painter.text(
            pos2(bar.left() + 12.0, bar.center().y),
            Align2::LEFT_CENTER,
            tr("Project media"),
            theme::font(13.0),
            theme::TEXT_STRONG,
        );
        let row = |x: f32, w: f32| {
            Rect::from_min_size(pos2(bar.right() - x, bar.top() + 6.0), vec2(w, 28.0))
        };
        let mut search = ui.new_child(egui::UiBuilder::new().max_rect(row(208.0, 200.0)));
        let mut text = self.ui.get_search().to_string();
        field(&mut search, &self.icons, &mut text, "Search", true, 200.0);
        if text != self.ui.get_search().as_str() {
            self.ui.set_search(text.into());
            self.ui.invoke_filter_changed();
        }
        let filter = self.ui.get_media_filter();
        if Action::new(filter_label(filter))
            .hint("Show all, used, unused or offline media")
            .quiet()
            .show_at(ui, &self.icons, row(310.0, 96.0))
            .clicked()
        {
            self.ui.set_media_filter((filter + 1) % 4);
            self.ui.invoke_filter_changed();
        }
        let sort = self.ui.get_media_sort();
        if Action::new(sort_label(sort))
            .hint("Change the sort order")
            .quiet()
            .show_at(ui, &self.icons, row(416.0, 100.0))
            .clicked()
        {
            self.ui.set_media_sort((sort + 1) % 3);
            self.ui.invoke_filter_changed();
        }
        if self.ui.get_media_count() == 0 {
            empty_state(
                ui,
                body,
                "No media yet",
                "Browse files to import video or audio. It appears here and is added to the sequence.",
            );
        } else {
            self.media_grid(
                &mut ui.new_child(egui::UiBuilder::new().max_rect(body)),
                None,
            );
        }
        painter.text(
            pos2(footer.left() + 12.0, footer.center().y),
            Align2::LEFT_CENTER,
            tr_args(
                "{} of {} items",
                &[
                    &self.ui.get_media_cards().row_count().to_string(),
                    &self.ui.get_media_count().to_string(),
                ],
            ),
            theme::font(11.0),
            theme::text_dim(),
        );
        let button = |x: f32, w: f32| {
            Rect::from_min_size(pos2(footer.right() - x, footer.top() + 8.0), vec2(w, 32.0))
        };
        if Action::new("Continue to Edit")
            .primary()
            .enabled(self.ui.get_has_project())
            .show_at(ui, &self.icons, button(140.0, 132.0))
            .clicked()
        {
            self.ui.set_active_workspace("EDIT".into());
        }
        if Action::new("Browse files…")
            .show_at(ui, &self.icons, button(278.0, 128.0))
            .clicked()
        {
            self.ui
                .invoke_command_invoked("project.import_media".into());
        }
    }

    fn import_settings(&self, ui: &mut Ui) {
        ui.spacing_mut().item_spacing.y = 10.0;
        ui.label(
            egui::RichText::new(tr("Import settings"))
                .font(theme::bold(13.0))
                .color(theme::TEXT_STRONG),
        );
        ui.label(
            egui::RichText::new(tr("Add to sequence"))
                .font(theme::font(12.0))
                .color(theme::TEXT),
        );
        wrapped(
            ui,
            &tr(
                "Clips are appended in selection order to the first unlocked video and audio tracks.",
            ),
            theme::font(11.0),
            theme::text_dim(),
        );
        ui.label(
            egui::RichText::new(tr("Save"))
                .font(theme::font(12.0))
                .color(theme::TEXT),
        );
        wrapped(
            ui,
            &tr(
                "A new project asks where to save its .prism file; an open project saves after import.",
            ),
            theme::font(11.0),
            theme::text_dim(),
        );
        let selected = self.ui.get_selected_media();
        if !selected.is_empty() {
            let (well, _) =
                ui.allocate_exact_size(vec2(ui.available_width(), 140.0), Sense::hover());
            ui.painter().rect_filled(well, 0.0, theme::WELL);
            if self.ui.get_has_source_frame() {
                self.textures.contain(ui, &self.ui.get_source_frame(), well);
            }
            wrapped(ui, &selected, theme::font(11.0), theme::TEXT);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{filter_label, sort_label};

    #[test]
    fn sort_and_filter_cycle_through_their_labels() {
        assert_eq!(
            (0..3).map(sort_label).collect::<Vec<_>>(),
            ["Project order", "Name A–Z", "Name Z–A"]
        );
        assert_eq!(
            (0..4).map(filter_label).collect::<Vec<_>>(),
            ["All media", "In sequence", "Unused", "Offline"]
        );
    }
}
