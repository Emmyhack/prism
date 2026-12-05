use super::{Studio, widgets::Action};
use egui::{Id, Key, Rect, Ui};
use prism_core::ProjectId;

const BIN_DIALOG: &str = "project-edit-bin";

#[derive(Clone)]
struct BinDraft {
    project: ProjectId,
    action: BinAction,
    name: String,
}

#[derive(Clone)]
enum BinAction {
    Create(Option<String>),
    Rename(String),
    Remove(String),
}

impl BinAction {
    fn label(&self) -> &'static str {
        match self {
            Self::Create(_) => "New Bin",
            Self::Rename(_) => "Rename Bin",
            Self::Remove(_) => "Remove Bin",
        }
    }
}

impl Studio {
    pub(super) fn project_new_item(&self, ui: &mut Ui, rect: Rect) {
        let project = self.runtime.project.borrow();
        let project_id = project.as_ref().map(|project| project.id);
        let has_sequence = project
            .as_ref()
            .is_some_and(|project| !project.sequences.is_empty());
        drop(project);
        let button = Action::new("New Item")
            .icon_only("new-project")
            .hint("New Item")
            .quiet()
            .enabled(project_id.is_some())
            .show_at(ui, &self.icons, rect);
        egui::Popup::menu(&button).show(|ui| {
            if let Some(project) = project_id
                && ui.button("New Bin…").clicked()
            {
                let parent = self
                    .runtime
                    .active_media_bin
                    .borrow()
                    .clone()
                    .filter(|path| !path.is_empty());
                ui.data_mut(|data| {
                    data.insert_temp(
                        Id::new(BIN_DIALOG),
                        BinDraft {
                            project,
                            action: BinAction::Create(parent),
                            name: String::new(),
                        },
                    )
                });
                ui.close();
            }
            for (label, command) in [("Title", "timeline.add_title"), ("Caption", "caption.add")] {
                if ui
                    .add_enabled(has_sequence, egui::Button::new(label))
                    .clicked()
                {
                    self.ui.invoke_command_invoked(command.into());
                    ui.close();
                }
            }
        });
    }

    pub(super) fn project_bins_button(&self, ui: &mut Ui, rect: Rect) {
        let project = self
            .runtime
            .project
            .borrow()
            .as_ref()
            .map(|project| project.id);
        let id = Id::new(BIN_DIALOG);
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
                if let Some(project) = project {
                    Self::bin_action_menu(ui, id, project, active.as_deref());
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
        if let Some(draft) = ui.data(|data| data.get_temp::<BinDraft>(id)) {
            if project == Some(draft.project) {
                self.bin_dialog(ui, id, draft);
            } else {
                ui.data_mut(|data| data.remove::<BinDraft>(id));
            }
        }
    }

    fn bin_action_menu(ui: &mut Ui, id: Id, project: ProjectId, active: Option<&str>) {
        let active = active.filter(|path| !path.is_empty());
        let choice = if ui.button("New Bin…").clicked() {
            Some((BinAction::Create(active.map(str::to_owned)), String::new()))
        } else if let Some(path) = active {
            if ui.button("Rename Bin…").clicked() {
                let name = path.rsplit('/').next().unwrap_or(path).to_owned();
                Some((BinAction::Rename(path.to_owned()), name))
            } else if ui.button("Remove Bin…").clicked() {
                Some((BinAction::Remove(path.to_owned()), String::new()))
            } else {
                None
            }
        } else {
            None
        };
        if let Some((action, name)) = choice {
            ui.data_mut(|data| {
                data.insert_temp(
                    id,
                    BinDraft {
                        project,
                        action,
                        name,
                    },
                );
            });
            ui.close();
        }
    }

    fn bin_dialog(&self, ui: &Ui, id: Id, mut draft: BinDraft) {
        let mut open = true;
        let mut apply = false;
        let mut cancel = ui.input(|input| input.key_pressed(Key::Escape));
        egui::Window::new(draft.action.label())
            .id(id.with("window"))
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
            .show(ui.ctx(), |ui| {
                if let BinAction::Remove(path) = &draft.action {
                    let parent = path
                        .rsplit_once('/')
                        .map_or("Project Root", |(parent, _)| parent);
                    ui.label(format!("Remove {path} and its nested bins?"));
                    ui.label(format!("Their media will move to {parent}."));
                } else {
                    if let BinAction::Create(Some(parent)) = &draft.action {
                        ui.label(parent);
                    }
                    let entry = ui
                        .text_edit_singleline(&mut draft.name)
                        .on_hover_text("Bin name");
                    apply = entry.lost_focus() && ui.input(|input| input.key_pressed(Key::Enter));
                }
                ui.horizontal(|ui| {
                    let (enabled, label) = match draft.action {
                        BinAction::Remove(_) => (true, "Remove"),
                        BinAction::Create(_) => (!draft.name.trim().is_empty(), "Create"),
                        BinAction::Rename(_) => (!draft.name.trim().is_empty(), "Rename"),
                    };
                    apply |= ui.add_enabled(enabled, egui::Button::new(label)).clicked();
                    cancel |= ui.button("Cancel").clicked();
                });
            });
        if apply && !cancel {
            let result = match &draft.action {
                BinAction::Create(parent) => {
                    self.runtime
                        .new_bin(&self.ui, parent.as_deref(), &draft.name)
                }
                BinAction::Rename(path) => self.runtime.rename_bin(&self.ui, path, &draft.name),
                BinAction::Remove(path) => self.runtime.remove_bin(&self.ui, path),
            };
            match result {
                Ok(()) => open = false,
                Err(error) => self.ui.set_feedback(error.into()),
            }
        }
        ui.data_mut(|data| {
            if open && !cancel {
                data.insert_temp(id, draft);
            } else {
                data.remove::<BinDraft>(id);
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
