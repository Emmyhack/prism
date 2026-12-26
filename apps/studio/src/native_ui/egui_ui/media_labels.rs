//! Project media colour labels: the Label submenu on a media item and the
//! colour each row, card and Freeform card shows. Labels use the marker
//! palette and are saved in the asset's media log as one undoable edit.

use super::Studio;
use crate::i18n::{en, tr};
use crate::native_ui::MediaCard;
use crate::native_ui::marker_colors_ui::{marker_color_label, marker_rgb};
use egui::{Color32, Ui};
use prism_project::MarkerColor;

/// The colour `card`'s label is drawn in, if it has one.
pub(super) fn label_colour(card: &MediaCard) -> Option<Color32> {
    card.log
        .label
        .map(|color| super::theme::color(marker_rgb(color)))
}

impl Studio {
    /// The Label submenu: None, then every colour with its swatch.
    pub(super) fn media_label_menu(&self, ui: &mut Ui, card: &MediaCard) {
        ui.add_enabled_ui(card.asset_id.is_some(), |ui| {
            ui.menu_button(tr("Label"), |ui| {
                if ui
                    .selectable_label(card.log.label.is_none(), tr("None"))
                    .clicked()
                {
                    self.set_media_label(card, None);
                    ui.close();
                }
                for color in MarkerColor::ALL {
                    let swatch =
                        egui::RichText::new("■ ").color(super::theme::color(marker_rgb(color)));
                    let mut text = egui::text::LayoutJob::default();
                    swatch.append_to(
                        &mut text,
                        ui.style(),
                        egui::FontSelection::Default,
                        egui::Align::Center,
                    );
                    egui::RichText::new(marker_color_label(color)).append_to(
                        &mut text,
                        ui.style(),
                        egui::FontSelection::Default,
                        egui::Align::Center,
                    );
                    if ui
                        .selectable_label(card.log.label == Some(color), text)
                        .clicked()
                    {
                        self.set_media_label(card, Some(color));
                        ui.close();
                    }
                }
            });
        });
    }

    fn set_media_label(&self, card: &MediaCard, label: Option<MarkerColor>) {
        let Some(id) = card.asset_id else {
            return;
        };
        let log = prism_project::MediaLog {
            label,
            ..card.log.clone()
        };
        let command = prism_commands::Command::SetMediaLog { id, log };
        let name = if label.is_some() {
            en("Label media")
        } else {
            en("Remove media label")
        };
        if let Err(error) = self.runtime.commit(&self.ui, command, name) {
            self.ui.set_feedback(error.into());
        }
    }
}
