use super::Studio;
use crate::i18n::{en, tr};
use crate::native_ui::active_sequence::ActiveSequence as _;
use egui::{Rect, Ui};

impl Studio {
    /// Graphics › New Shape: a graphic of one shape alone, no text (#721).
    fn new_shape_menu(&self, ui: &mut Ui) {
        ui.menu_button(tr("New Shape"), |ui| {
            for (label, command) in [
                (en("Rectangle"), "graphics.shape.rectangle"),
                (en("Ellipse"), "graphics.shape.ellipse"),
                (en("Polygon"), "graphics.shape.polygon"),
            ] {
                if ui.button(tr(label)).clicked() {
                    self.ui.invoke_command_invoked(command.into());
                    ui.close();
                }
            }
        })
        .response
        .on_hover_text(tr(
            "Add a graphic of one shape, without text, at the playhead",
        ));
    }

    pub(super) fn graphics_panel(&self, ui: &mut Ui, body: Rect) {
        let titles = self
            .runtime
            .project
            .borrow()
            .as_ref()
            .and_then(|project| project.active_sequence())
            .map(|sequence| sequence.titles.clone())
            .unwrap_or_default();
        let selected = self.ui.get_selected_title_index();
        let has_selection = usize::try_from(selected)
            .ok()
            .is_some_and(|index| index < titles.len());
        let mut ui = ui.new_child(egui::UiBuilder::new().max_rect(body.shrink(8.0)));
        ui.horizontal_wrapped(|ui| {
            ui.add_enabled_ui(self.ui.get_has_project(), |ui| {
                ui.menu_button(tr("Templates"), |ui| {
                    for (label, command) in [
                        (en("Name and Role"), "graphics.template_name"),
                        (en("Location"), "graphics.template_location"),
                    ] {
                        if ui.button(tr(label)).clicked() {
                            self.ui.invoke_command_invoked(command.into());
                            ui.close();
                        }
                    }
                    ui.separator();
                    for (label, command, enabled) in [
                        (
                            en("Save Selected Title…"),
                            "graphics.save_template",
                            has_selection,
                        ),
                        (en("Open Template…"), "graphics.open_template", true),
                    ] {
                        if ui
                            .add_enabled(enabled, egui::Button::new(tr(label)))
                            .clicked()
                        {
                            self.ui.invoke_command_invoked(command.into());
                            ui.close();
                        }
                    }
                });
                self.new_shape_menu(ui);
            });
            for (label, enabled, command) in [
                (
                    en("Add Title"),
                    self.ui.get_has_project(),
                    "timeline.add_title",
                ),
                (
                    en("Duplicate at Playhead"),
                    has_selection,
                    "graphics.duplicate",
                ),
                (en("Delete Title"), has_selection, "timeline.delete_title"),
            ] {
                if ui
                    .add_enabled(enabled, egui::Button::new(tr(label)))
                    .clicked()
                {
                    self.ui.invoke_command_invoked(command.into());
                }
            }
        });
        ui.separator();
        if titles.is_empty() {
            ui.label(tr("No titles in this sequence."));
        }
        egui::ScrollArea::vertical()
            .id_salt("graphics")
            .show(&mut ui, |ui| {
                for (index, title) in titles.iter().enumerate() {
                    let Ok(index) = i32::try_from(index) else {
                        break;
                    };
                    let time = self.runtime.display_timecode(title.start);
                    let text = crate::native_ui::text_tools::graphic_label(title);
                    if ui
                        .add(
                            egui::Button::selectable(selected == index, format!("{time}  {text}"))
                                .truncate(),
                        )
                        .on_hover_text(&title.text)
                        .clicked()
                    {
                        self.runtime.show_graphic(&self.ui, index);
                        self.runtime.stop_playback(&self.ui);
                        self.runtime.seek_time(&self.ui, title.start);
                    }
                }
            });
    }
}
