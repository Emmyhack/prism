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

    pub(super) fn new_bin(&self, ui: &PrismStudio, name: &str) -> Result<(), String> {
        let name = name.trim();
        if name.contains('/') || !prism_project::valid_bin_path(name) {
            return Err("Enter a folder name without slashes or control characters".to_owned());
        }
        let path = self
            .active_media_bin
            .borrow()
            .as_ref()
            .filter(|parent| !parent.is_empty())
            .map_or_else(|| name.to_owned(), |parent| format!("{parent}/{name}"));
        self.commit(
            ui,
            Command::CreateMediaBin { path: path.clone() },
            "Create project bin",
        )?;
        self.show_bin(ui, Some(path));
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
