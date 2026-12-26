//! Clip › Detect Scene Cuts… (#568): how readily a change of picture counts
//! as a cut, and whether each cut splits the clip or adds a marker.

use super::{Studio, theme};
use crate::i18n::en;
use egui::{Align2, Rect, Ui, pos2, vec2};
use prism_export::SceneSensitivity;

/// A sensitivity's name in the dialog.
fn sensitivity_label(sensitivity: SceneSensitivity) -> &'static str {
    match sensitivity {
        SceneSensitivity::Low => en("Low (clear changes of shot only)"),
        SceneSensitivity::Medium => en("Medium"),
        SceneSensitivity::High => en("High (also gentle changes)"),
    }
}

impl Studio {
    pub(super) fn scene_dialog(&self, ui: &mut Ui) {
        let Some(inner) = Self::dialog_box(ui, 400.0, 214.0, &crate::i18n::tr("Detect Scene Cuts"))
        else {
            self.ui.set_scene_dialog_open(false);
            return;
        };
        let top = inner.top() + 26.0;
        ui.painter().text(
            pos2(inner.left(), top + 14.0),
            Align2::LEFT_CENTER,
            crate::i18n::tr("Sensitivity"),
            theme::font(12.0),
            theme::TEXT,
        );
        let shown = SceneSensitivity::from_name(self.ui.get_scene_dialog_sensitivity().as_str())
            .unwrap_or_default();
        let slot = Rect::from_min_size(
            pos2(inner.left() + 98.0, top),
            vec2(inner.width() - 98.0, 28.0),
        );
        let mut row = ui.new_child(egui::UiBuilder::new().max_rect(slot));
        egui::ComboBox::from_id_salt("scene-sensitivity")
            .selected_text(crate::i18n::tr(sensitivity_label(shown)))
            .width(slot.width())
            .show_ui(&mut row, |ui| {
                for sensitivity in SceneSensitivity::ALL {
                    if ui
                        .selectable_label(
                            sensitivity == shown,
                            crate::i18n::tr(sensitivity_label(sensitivity)),
                        )
                        .clicked()
                    {
                        self.ui
                            .set_scene_dialog_sensitivity(sensitivity.name().into());
                    }
                }
            });
        let mut choice = ui.new_child(egui::UiBuilder::new().max_rect(Rect::from_min_size(
            pos2(inner.left(), top + 42.0),
            vec2(inner.width(), 56.0),
        )));
        let split = self.ui.get_scene_dialog_split();
        if choice
            .radio(split, crate::i18n::tr("Split the clip at each cut"))
            .clicked()
        {
            self.ui.set_scene_dialog_split(true);
        }
        if choice
            .radio(!split, crate::i18n::tr("Add a marker at each cut"))
            .clicked()
        {
            self.ui.set_scene_dialog_split(false);
        }
        let detail = ui.painter().layout(
            crate::i18n::tr(
                "Only the clip's own part of its source is searched. Linked audio is split with it.",
            )
            .into_owned(),
            theme::font(10.0),
            theme::text_dim(),
            inner.width(),
        );
        ui.painter()
            .galley(pos2(inner.left(), top + 104.0), detail, theme::text_dim());
        let (cancel, ok) = self.dialog_buttons(ui, inner, true);
        if cancel {
            self.ui.set_scene_dialog_open(false);
        } else if ok {
            self.ui
                .invoke_command_invoked("clip.scene_cuts_apply".into());
        }
    }
}
