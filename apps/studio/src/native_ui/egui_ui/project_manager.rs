//! File › Project Manager's dialog (`docs/QUESTIONS.md`, "Project Manager").

use super::{Studio, theme};
use crate::i18n::tr;
use egui::{Rect, Ui, pos2};

impl Studio {
    pub(super) fn project_manager_dialog(&self, ui: &mut Ui) {
        let Some(inner) = Self::dialog_box(ui, 460.0, 346.0, "Project Manager") else {
            self.runtime.manager_open.set(false);
            return;
        };
        let mut options = self
            .runtime
            .manager_options
            .borrow()
            .clone()
            .unwrap_or_default();
        let mut body = ui.new_child(egui::UiBuilder::new().max_rect(Rect::from_min_max(
            pos2(inner.left(), inner.top() + 28.0),
            pos2(inner.right(), inner.bottom() - 38.0),
        )));
        body.label(tr(
            "Copies the project and the media it uses into one new folder. The open project is not changed.",
        ));
        body.add_space(6.0);
        body.radio_value(
            &mut options.trim,
            false,
            tr("Collect files and copy (whole files)"),
        );
        body.radio_value(
            &mut options.trim,
            true,
            tr("Trim to used ranges (re-encoded, keeping timecode)"),
        );
        body.add_enabled_ui(options.trim, |ui| {
            ui.horizontal(|ui| {
                ui.label(tr("Handles"));
                ui.add(
                    egui::DragValue::new(&mut options.handles)
                        .range(0.0..=10.0)
                        .speed(0.1)
                        .suffix(" s"),
                );
            });
            ui.horizontal(|ui| {
                ui.label(tr("Codec"));
                egui::ComboBox::from_id_salt("manager-codec")
                    .selected_text(options.codec.label())
                    .show_ui(ui, |ui| {
                        for codec in prism_media::TrimCodec::ALL {
                            ui.selectable_value(&mut options.codec, codec, codec.label());
                        }
                    })
                    .response
                    .on_hover_text(tr("The trimmed pictures' codec; sound is always 24-bit"));
            });
        });
        body.checkbox(&mut options.exclude_unused, tr("Leave out unused media"));
        body.checkbox(&mut options.include_proxies, tr("Include proxies"));
        body.add_space(6.0);
        body.horizontal(|ui| {
            if ui.button(tr("Choose Folder…")).clicked() {
                let mut dialog =
                    rfd::FileDialog::new().set_title(tr("Project Manager destination"));
                if let Some(folder) = &options.destination {
                    dialog = dialog.set_directory(folder);
                }
                if let Some(folder) = dialog.pick_folder() {
                    options.destination = Some(folder);
                }
            }
            let place = options.destination.as_ref().map_or_else(
                || tr("No folder chosen"),
                |folder| folder.display().to_string().into(),
            );
            ui.add(
                egui::Label::new(egui::RichText::new(place).color(theme::text_dim())).truncate(),
            );
        });
        let ready = options.destination.is_some();
        *self.runtime.manager_options.borrow_mut() = Some(options);
        let (cancel, ok) = self.dialog_buttons(ui, inner, ready);
        if cancel {
            self.runtime.manager_open.set(false);
        } else if ok {
            self.ui
                .invoke_command_invoked("project.manager_start".into());
        }
    }
}
