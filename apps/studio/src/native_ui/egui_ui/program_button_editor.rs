//! Edit the Program transport without changing any timeline data.

use super::{Studio, widgets::Action};
use crate::i18n::tr;
use crate::native_ui::program_toolbar;
use egui::{Id, Rect, Ui};
use prism_core::ProjectId;

#[derive(Clone)]
struct ButtonDraft {
    project: Option<ProjectId>,
    order: Vec<String>,
}

fn default_order() -> Vec<String> {
    program_toolbar::catalog()
        .map(|button| button.4.to_owned())
        .collect()
}

impl Studio {
    pub(super) fn program_button_editor(&self, ui: &mut Ui, rect: Rect) {
        let id = Id::new("program-button-editor");
        let project = self
            .runtime
            .project
            .borrow()
            .as_ref()
            .map(|project| project.id);
        let open_button = Action::new("Buttons…")
            .hint("Customize the Program transport buttons")
            .quiet()
            .show_at(ui, &self.icons, rect);
        #[cfg(test)]
        {
            self.probe.borrow_mut().program_button_editor = Some(open_button.rect);
        }
        if open_button.clicked() {
            let order = self.ui.get_program_buttons().unwrap_or_else(default_order);
            ui.data_mut(|data| {
                data.insert_temp(id, ButtonDraft { project, order });
            });
        }
        let Some(ButtonDraft {
            project: owner,
            mut order,
        }) = ui.data(|data| data.get_temp::<ButtonDraft>(id))
        else {
            return;
        };
        if owner != project {
            ui.data_mut(|data| data.remove::<ButtonDraft>(id));
            return;
        }
        let mut open = true;
        let mut apply = false;
        let mut cancel = ui.input(|input| input.key_pressed(egui::Key::Escape));
        egui::Window::new(tr("Program Button Editor"))
            .id(id.with("window"))
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .default_width(280.0)
            .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
            .show(ui.ctx(), |ui| {
                egui::ScrollArea::vertical()
                    .max_height(360.0)
                    .show(ui, |ui| {
                        self.program_button_rows(ui, &mut order);
                    });
                ui.separator();
                ui.horizontal(|ui| {
                    if ui.button(tr("Reset")).clicked() {
                        order = default_order();
                    }
                    let save = ui.button(tr("Apply"));
                    #[cfg(test)]
                    {
                        self.probe.borrow_mut().program_button_apply = Some(save.rect);
                    }
                    apply = save.clicked();
                    cancel |= ui.button(tr("Cancel")).clicked();
                });
            });
        if apply {
            let custom = (order != default_order()).then_some(order);
            self.ui.set_program_buttons(custom);
        } else if open && !cancel {
            ui.data_mut(|data| {
                data.insert_temp(id, ButtonDraft { project, order });
            });
            return;
        }
        ui.data_mut(|data| data.remove::<ButtonDraft>(id));
    }

    fn program_button_rows(&self, ui: &mut Ui, order: &mut Vec<String>) {
        let shown = order.clone();
        let catalog: Vec<_> = program_toolbar::catalog().collect();
        for id in &shown {
            let Some((_, label, _, _, _)) = catalog.iter().find(|button| button.4 == id) else {
                continue;
            };
            ui.push_id(id, |ui| {
                let Some(index) = order.iter().position(|button| button == id) else {
                    return;
                };
                ui.horizontal(|ui| {
                    let mut visible = true;
                    let toggle = ui.checkbox(&mut visible, *label);
                    #[cfg(test)]
                    if index == 0 {
                        self.probe.borrow_mut().program_button_hide_first = Some(toggle.rect);
                    }
                    if toggle.changed() {
                        order.remove(index);
                        return;
                    }
                    if Action::new("↑")
                        .hint("Move earlier")
                        .quiet()
                        .size(24.0, 22.0)
                        .enabled(index > 0)
                        .show(ui, &self.icons)
                        .clicked()
                    {
                        order.swap(index, index - 1);
                    }
                    let down = Action::new("↓")
                        .hint("Move later")
                        .quiet()
                        .size(24.0, 22.0)
                        .enabled(index + 1 < order.len())
                        .show(ui, &self.icons);
                    #[cfg(test)]
                    if index == 0 {
                        self.probe.borrow_mut().program_button_move_first = Some(down.rect);
                    }
                    if down.clicked() {
                        order.swap(index, index + 1);
                    }
                });
            });
        }
        for (_, label, _, _, id) in catalog {
            if shown.iter().any(|button| button == id) {
                continue;
            }
            let mut visible = false;
            if ui.checkbox(&mut visible, label).changed() {
                order.push(id.to_owned());
            }
        }
    }
}
