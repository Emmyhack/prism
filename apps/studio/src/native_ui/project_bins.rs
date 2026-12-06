//! Studio operations for the Project panel's bins.

use super::{Command, NativeExportRuntime, PrismStudio};

impl NativeExportRuntime {
    pub(super) fn show_bin(&self, ui: &PrismStudio, path: Option<String>) {
        *self.active_media_bin.borrow_mut() = path;
        self.filter_cards(ui);
    }

    pub(super) fn named_bins(&self) -> Vec<String> {
        self.project
            .borrow()
            .as_ref()
            .map_or_else(Vec::new, |project| {
                project.media_bins().folders.iter().cloned().collect()
            })
    }

    pub(super) fn new_bin(
        &self,
        ui: &PrismStudio,
        parent: Option<&str>,
        name: &str,
    ) -> Result<(), String> {
        let name = checked_name(name)?;
        let path = child_path(parent, name);
        self.commit(
            ui,
            Command::CreateMediaBin { path: path.clone() },
            "Create project bin",
        )?;
        self.show_bin(ui, Some(path));
        Ok(())
    }

    pub(super) fn rename_bin(
        &self,
        ui: &PrismStudio,
        path: &str,
        name: &str,
    ) -> Result<(), String> {
        let name = checked_name(name)?;
        let destination = child_path(path.rsplit_once('/').map(|(parent, _)| parent), name);
        if destination == path {
            return Ok(());
        }
        self.commit(
            ui,
            Command::RenameMediaBin {
                path: path.to_owned(),
                name: name.to_owned(),
            },
            "Rename project bin",
        )?;
        self.rename_freeform_bin(path, &destination);
        if let Some(record) = self.undo.borrow_mut().last_mut() {
            record.bin_rename = Some((destination.clone(), path.to_owned()));
        }
        self.show_bin(ui, Some(destination));
        Ok(())
    }

    /// Moves the saved arrangement for a bin and all of its descendants.
    pub(super) fn rename_freeform_bin(&self, old: &str, new: &str) {
        let mut layout = self.project_panel.borrow_mut();
        let prefix = format!("{old}/");
        let mut moved = Vec::new();
        layout.freeform.retain(|path, positions| {
            let destination = if path == old {
                new.to_owned()
            } else if let Some(child) = path.strip_prefix(&prefix) {
                format!("{new}/{child}")
            } else {
                return true;
            };
            moved.push((destination, std::mem::take(positions)));
            false
        });
        layout.freeform.extend(moved);
    }

    pub(super) fn remove_bin(&self, ui: &PrismStudio, path: &str) -> Result<(), String> {
        let parent = path.rsplit_once('/').map_or("", |(parent, _)| parent);
        self.commit(
            ui,
            Command::RemoveMediaBin {
                path: path.to_owned(),
            },
            "Remove project bin",
        )?;
        self.show_bin(ui, Some(parent.to_owned()));
        Ok(())
    }

    pub(super) fn move_media_to_bin(
        &self,
        ui: &PrismStudio,
        index: i32,
        path: Option<String>,
    ) -> Result<(), String> {
        let (id, unchanged) = {
            let project = self.project.borrow();
            let project = project.as_ref().ok_or("Open a project first")?;
            let index = usize::try_from(index).map_err(|_| "Select a media item first")?;
            let id = *project
                .media
                .keys()
                .nth(index)
                .ok_or("Media is unavailable")?;
            (id, project.media_bin(id) == path.as_deref())
        };
        if unchanged {
            return Ok(());
        }
        self.commit(ui, Command::SetMediaBin { id, path }, "Move media to bin")
    }
}

fn checked_name(name: &str) -> Result<&str, String> {
    let name = name.trim();
    if name.contains('/') || !prism_project::valid_bin_path(name) {
        return Err("Enter a folder name without slashes or control characters".to_owned());
    }
    Ok(name)
}

fn child_path(parent: Option<&str>, name: &str) -> String {
    parent
        .filter(|parent| !parent.is_empty())
        .map_or_else(|| name.to_owned(), |parent| format!("{parent}/{name}"))
}
