use super::{Studio, widgets::Action};
use crate::i18n::{en, tr, tr_with};
use egui::containers::menu::{MenuButton, MenuConfig, SubMenuButton};
use egui::{Id, Key, PopupCloseBehavior, Rect, Ui};
use prism_core::ProjectId;
use std::borrow::Cow;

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
            Self::Create(_) => en("New Bin"),
            Self::Rename(_) => en("Rename Bin"),
            Self::Remove(_) => en("Remove Bin"),
        }
    }
}

fn searchable_menu() -> MenuConfig {
    MenuConfig::new().close_behavior(PopupCloseBehavior::CloseOnClickOutside)
}

/// Keeps each popup's search independent and scoped to the open project.
fn bin_search(ui: &mut Ui, project: Option<ProjectId>) -> String {
    let id = ui.id().with(("bin-search", project));
    let mut search = ui
        .data(|data| data.get_temp::<String>(id))
        .unwrap_or_default();
    let input = ui.add(
        egui::TextEdit::singleline(&mut search)
            .id_salt(id)
            .hint_text(tr("Search bins"))
            .desired_width(180.0),
    );
    if input.changed() {
        ui.data_mut(|data| data.insert_temp(id, search.clone()));
    }
    search
}

fn matching_bins(bins: &[String], search: &str) -> Vec<String> {
    let search = search.trim().to_lowercase();
    let terms: Vec<_> = search.split_whitespace().collect();
    bins.iter()
        .filter(|path| {
            let path = path.to_lowercase();
            terms.iter().all(|term| path.contains(term))
        })
        .cloned()
        .collect()
}

fn bin_results(ui: &mut Ui, bins: &[String], mut row: impl FnMut(&mut Ui, &str)) {
    egui::ScrollArea::vertical()
        .max_height(240.0)
        .auto_shrink([false, true])
        .show(ui, |ui| {
            for path in bins {
                row(ui, path);
            }
            if bins.is_empty() {
                ui.weak(tr("No matching bins"));
            }
        });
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
                && ui.button(tr("New Bin…")).clicked()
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
            for (label, command) in [
                (en("Title"), "timeline.add_title"),
                (en("Caption"), "caption.add"),
                (en("Adjustment Layer"), "project.new_adjustment_layer"),
            ] {
                if ui
                    .add_enabled(has_sequence, egui::Button::new(tr(label)))
                    .clicked()
                {
                    self.ui.invoke_command_invoked(command.into());
                    ui.close();
                }
            }
            if ui
                .add_enabled(
                    project_id.is_some(),
                    egui::Button::new(tr("Multicam Source…")),
                )
                .clicked()
            {
                self.ui.invoke_command_invoked("multicam.new".into());
                ui.close();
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
            Some("") => tr("Root"),
            Some(path) => Cow::Borrowed(path.rsplit('/').next().unwrap_or(path)),
            None => tr("Bins"),
        };
        ui.scope_builder(egui::UiBuilder::new().max_rect(rect), |ui| {
            let label = if label.chars().count() > 8 {
                format!("{}…", label.chars().take(7).collect::<String>())
            } else {
                label.into_owned()
            };
            MenuButton::new(label)
                .config(searchable_menu())
                .ui(ui, |ui| {
                    if ui
                        .selectable_label(active.is_none(), tr("All Media"))
                        .clicked()
                    {
                        self.runtime.show_bin(&self.ui, None);
                        ui.close();
                    }
                    if ui
                        .selectable_label(active.as_deref() == Some(""), tr("Project Root"))
                        .clicked()
                    {
                        self.runtime.show_bin(&self.ui, Some(String::new()));
                        ui.close();
                    }
                    let bins = self.runtime.named_bins();
                    if !bins.is_empty() {
                        let search = bin_search(ui, project);
                        bin_results(ui, &matching_bins(&bins, &search), |ui, folder| {
                            if ui
                                .selectable_label(active.as_deref() == Some(folder), folder)
                                .clicked()
                            {
                                self.runtime.show_bin(&self.ui, Some(folder.to_owned()));
                                ui.close();
                            }
                        });
                    }
                    ui.separator();
                    if let Some(project) = project {
                        Self::bin_action_menu(ui, id, project, active.as_deref());
                    }
                })
                .0
                .on_hover_text(
                    active
                        .as_deref()
                        .filter(|name| !name.is_empty())
                        .map_or_else(|| tr("Project bins"), Cow::Borrowed),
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
        let choice = if ui.button(tr("New Bin…")).clicked() {
            Some((BinAction::Create(active.map(str::to_owned)), String::new()))
        } else if let Some(path) = active {
            if ui.button(tr("Rename Bin…")).clicked() {
                let name = path.rsplit('/').next().unwrap_or(path).to_owned();
                Some((BinAction::Rename(path.to_owned()), name))
            } else if ui.button(tr("Remove Bin…")).clicked() {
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
        egui::Window::new(tr(draft.action.label()))
            .id(id.with("window"))
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
            .show(ui.ctx(), |ui| {
                if let BinAction::Remove(path) = &draft.action {
                    let parent = path
                        .rsplit_once('/')
                        .map_or_else(|| tr("Project Root"), |(parent, _)| Cow::Borrowed(parent));
                    ui.label(tr_with("Remove {} and its nested bins?", path));
                    ui.label(tr_with("Their media will move to {}.", &parent));
                } else {
                    if let BinAction::Create(Some(parent)) = &draft.action {
                        ui.label(parent);
                    }
                    let entry = ui
                        .text_edit_singleline(&mut draft.name)
                        .on_hover_text(tr("Bin name"));
                    apply = entry.lost_focus() && ui.input(|input| input.key_pressed(Key::Enter));
                }
                ui.horizontal(|ui| {
                    let (enabled, label) = match draft.action {
                        BinAction::Remove(_) => (true, en("Remove")),
                        BinAction::Create(_) => (!draft.name.trim().is_empty(), en("Create")),
                        BinAction::Rename(_) => (!draft.name.trim().is_empty(), en("Rename")),
                    };
                    apply |= ui
                        .add_enabled(enabled, egui::Button::new(tr(label)))
                        .clicked();
                    cancel |= ui.button(tr("Cancel")).clicked();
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
        let project = self
            .runtime
            .project
            .borrow()
            .as_ref()
            .map(|project| project.id);
        SubMenuButton::new(tr("Move to Bin"))
            .config(searchable_menu())
            .ui(ui, |ui| {
                let move_here = |ui: &mut Ui, label: &str, path| {
                    if ui.button(label).clicked() {
                        if let Err(error) = self.runtime.move_media_to_bin(&self.ui, index, path) {
                            self.ui.set_feedback(error.into());
                        }
                        ui.close();
                    }
                };
                move_here(ui, &tr("Project Root"), None);
                let search = bin_search(ui, project);
                bin_results(ui, &matching_bins(&bins, &search), |ui, path| {
                    move_here(ui, path, Some(path.to_owned()));
                });
            });
    }
}

#[cfg(test)]
mod tests {
    use super::matching_bins;

    #[test]
    fn bin_search_matches_terms_across_the_path_and_keeps_order() {
        let bins = ["Day 1", "Day 1/Audio", "Day 2/Audio", "Day 2/Video"].map(str::to_owned);
        assert_eq!(
            matching_bins(&bins, "audio DAY"),
            ["Day 1/Audio", "Day 2/Audio"]
        );
        assert_eq!(matching_bins(&bins, "  "), bins);
        assert!(matching_bins(&bins, "Audio Video").is_empty());
    }
}
