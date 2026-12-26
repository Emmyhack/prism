//! The Timecode panel: the Program playhead's timecode in large type with
//! the sequence's duration and marked In, Out and range, then the Source
//! monitor's timecode with its In, Out and range.

use super::{Studio, theme};
use crate::i18n::{en, tr, tr_with};
use egui::{Align2, Rect, Sense, Stroke, Ui, pos2, vec2};

/// Label and value rows under a readout.
fn rows(ui: &mut Ui, values: &[(&str, String)]) {
    for (label, value) in values {
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 20.0), Sense::hover());
        let painter = ui.painter();
        painter.text(
            rect.left_center(),
            Align2::LEFT_CENTER,
            tr(label),
            theme::font(11.0),
            theme::text_dim(),
        );
        painter.text(
            pos2(rect.left() + 90.0, rect.center().y),
            Align2::LEFT_CENTER,
            value,
            egui::FontId::monospace(13.0),
            theme::TEXT,
        );
    }
}

/// A heading then a timecode `size` points tall in `colour`.
fn readout(ui: &mut Ui, heading: &str, timecode: &str, size: f32, colour: egui::Color32) {
    ui.label(
        egui::RichText::new(heading)
            .font(theme::font(11.0))
            .color(theme::text_dim()),
    );
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), size * 1.25), Sense::hover());
    ui.painter().text(
        rect.left_center(),
        Align2::LEFT_CENTER,
        timecode,
        egui::FontId::monospace(size),
        colour,
    );
}

impl Studio {
    pub(super) fn timecode_panel(&self, ui: &mut Ui, body: Rect) {
        let mut ui = ui.new_child(egui::UiBuilder::new().max_rect(body.shrink(12.0)));
        egui::ScrollArea::vertical()
            .id_salt("timecode")
            .auto_shrink(false)
            .show(&mut ui, |ui| {
                ui.spacing_mut().item_spacing.y = 6.0;
                readout(
                    ui,
                    &tr_with("Program · {}", &self.ui.get_sequence_name()),
                    &self.ui.get_timecode(),
                    40.0,
                    theme::ACCENT_TEXT,
                );
                rows(
                    ui,
                    &[
                        (en("Duration"), self.ui.get_duration_label().to_string()),
                        (en("In"), self.ui.get_sequence_in_label().to_string()),
                        (en("Out"), self.ui.get_sequence_out_label().to_string()),
                        (en("Marked"), self.ui.get_sequence_range_label().to_string()),
                    ],
                );
                let (line, _) =
                    ui.allocate_exact_size(vec2(ui.available_width(), 9.0), Sense::hover());
                ui.painter().hline(
                    line.x_range(),
                    line.center().y,
                    Stroke::new(1.0, theme::divider()),
                );
                let media = self.ui.get_selected_media();
                let heading = if media.is_empty() {
                    tr("Source").into_owned()
                } else {
                    tr_with("Source · {}", &media)
                };
                readout(
                    ui,
                    &heading,
                    &self.ui.get_source_timecode(),
                    28.0,
                    theme::TEXT_STRONG,
                );
                rows(
                    ui,
                    &[
                        (
                            en("Duration"),
                            self.ui.get_source_duration_label().to_string(),
                        ),
                        (en("In"), self.ui.get_source_in_label().to_string()),
                        (en("Out"), self.ui.get_source_out_label().to_string()),
                        (en("Marked"), self.ui.get_source_range_label().to_string()),
                    ],
                );
            });
    }
}
