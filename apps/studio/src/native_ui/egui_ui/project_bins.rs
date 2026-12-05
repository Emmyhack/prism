use super::Studio;
use egui::{Id, Key, Rect, Ui};
use prism_core::ProjectId;

#[derive(Clone)]
struct NewBin {
    project: ProjectId,
    name: String,
}

impl Studio {
    pub(super) fn project_bins_button(&self, ui: &mut Ui, rect: Rect) {
        let project = self
            .runtime
            .project
            .borrow()
            .as_ref()
            .map(|project| project.id);
        let id = Id::new("project-new-bin");
        let active = self.runtime.active_media_bin.borrow().clone();
        let label = match active.as_deref() {
            Some("") => "Root",
            Some(path) => path.rsplit('/').next().unwrap_or(path),
            None => "Bins",
        };
        ui.scope_builder(egui::UiBuilder::new().max_rect(rect), |ui| {
            let label = if label.chars().count() > 8 {
                format!("{}…", label.chars().take(7).collect::<String>())
            } else {
                label.to_owned()
            };
            ui.menu_button(label, |ui| {
                if ui.selectable_label(active.is_none(), "All Media").clicked() {
                    self.runtime.show_bin(&self.ui, None);
                    ui.close();
                }
                if ui
                    .selectable_label(active.as_deref() == Some(""), "Project Root")
                    .clicked()
                {
                    self.runtime.show_bin(&self.ui, Some(String::new()));
                    ui.close();
                }
                for folder in self.runtime.named_bins() {
                    if ui
                        .selectable_label(active.as_ref() == Some(&folder), &folder)
                        .clicked()
                    {
                        self.runtime.show_bin(&self.ui, Some(folder));
                        ui.close();
                    }
                }
                ui.separator();
                if ui
                    .add_enabled(project.is_some(), egui::Button::new("New Bin…"))
                    .clicked()
                    && let Some(project) = project
                {
                    ui.data_mut(|data| {
                        data.insert_temp(
                            id,
                            NewBin {
                                project,
                                name: String::new(),
                            },
                        );
                    });
                    ui.close();
                }
            })
            .response
            .on_hover_text(
                active
                    .as_deref()
                    .filter(|name| !name.is_empty())
                    .unwrap_or("Project bins"),
            );
        });
        if let Some(draft) = ui.data(|data| data.get_temp::<NewBin>(id)) {
            if project == Some(draft.project) {
                self.new_bin_dialog(ui, id, active.as_deref(), draft);
            } else {
                ui.data_mut(|data| data.remove::<NewBin>(id));
            }
        }
    }

    fn new_bin_dialog(&self, ui: &Ui, id: Id, parent: Option<&str>, mut draft: NewBin) {
        let mut open = true;
        let mut create = false;
        let mut cancel = ui.input(|input| input.key_pressed(Key::Escape));
        egui::Window::new("New Bin")
            .id(id.with("window"))
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
            .show(ui.ctx(), |ui| {
                if let Some(path) = parent.filter(|path| !path.is_empty()) {
                    ui.label(path);
                }
                let entry = ui
                    .text_edit_singleline(&mut draft.name)
                    .on_hover_text("Bin name");
                create = entry.lost_focus() && ui.input(|input| input.key_pressed(Key::Enter));
                ui.horizontal(|ui| {
                    create |= ui
                        .add_enabled(!draft.name.trim().is_empty(), egui::Button::new("Create"))
                        .clicked();
                    cancel |= ui.button("Cancel").clicked();
                });
            });
        if create && !cancel {
            match self.runtime.new_bin(&self.ui, &draft.name) {
                Ok(()) => open = false,
                Err(error) => self.ui.set_feedback(error.into()),
            }
        }
        ui.data_mut(|data| {
            if open && !cancel {
                data.insert_temp(id, draft);
            } else {
                data.remove::<NewBin>(id);
            }
        });
    }

    pub(super) fn move_to_bin_menu(&self, ui: &mut Ui, index: i32) {
        let bins = self.runtime.named_bins();
        if bins.is_empty() {
            return;
        }
        ui.menu_button("Move to Bin", |ui| {
            for (label, path) in std::iter::once(("Project Root".to_owned(), None))
                .chain(bins.into_iter().map(|path| (path.clone(), Some(path))))
            {
                if ui.button(label).clicked() {
                    if let Err(error) = self.runtime.move_media_to_bin(&self.ui, index, path) {
                        self.ui.set_feedback(error.into());
                    }
                    ui.close();
                }
            }
        });
    }
}
