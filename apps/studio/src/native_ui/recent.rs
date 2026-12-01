//! Recent projects on Home and in File › Open Recent
//! (`crate::recent_projects` keeps the list).

use super::{NativeExportRuntime, PrismStudio, RecentProjectItem, apply_project_summary};
use crate::recent_projects;
use std::path::{Path, PathBuf};

impl NativeExportRuntime {
    /// Makes `path` the current project's file and puts it at the top of the
    /// recent list.
    pub(super) fn set_project_path(&self, ui: &PrismStudio, path: PathBuf) {
        self.remember_project(ui, &path);
        *self.project_path.borrow_mut() = Some(path);
    }

    pub(super) fn remember_project(&self, ui: &PrismStudio, path: &Path) {
        let Some(store) = self.recent_store.borrow().clone() else {
            return;
        };
        match recent_projects::record(&store, path) {
            Ok(projects) => show(ui, &projects),
            Err(error) => {
                ui.set_feedback(format!("Could not update recent projects: {error}").into());
            }
        }
    }

    /// Reads the list again, for start-up and after another window changed it.
    pub(super) fn refresh_recent(&self, ui: &PrismStudio) {
        let Some(store) = self.recent_store.borrow().clone() else {
            show(ui, &[]);
            return;
        };
        match recent_projects::load(&store) {
            Ok(projects) => show(ui, &projects),
            Err(error) => {
                show(ui, &[]);
                ui.set_feedback(format!("Could not read recent projects: {error}").into());
            }
        }
    }

    pub(super) fn open_recent(&self, ui: &PrismStudio, index: i32) -> Result<(), String> {
        let store = self
            .recent_store
            .borrow()
            .clone()
            .ok_or_else(|| "Recent projects are unavailable".to_owned())?;
        let projects = recent_projects::load(&store).map_err(|error| error.to_string())?;
        let path = usize::try_from(index)
            .ok()
            .and_then(|index| projects.get(index))
            .ok_or_else(|| "That recent project is no longer listed".to_owned())?;
        if !path.is_file() {
            show(ui, &projects);
            return Err(format!(
                "{} is missing: it may have been moved or renamed",
                path.display()
            ));
        }
        self.open_project_at(ui, path)?;
        ui.set_active_workspace("EDIT".into());
        Ok(())
    }

    pub(super) fn clear_recent(&self, ui: &PrismStudio) -> Result<(), String> {
        if let Some(store) = self.recent_store.borrow().as_deref() {
            recent_projects::clear(store).map_err(|error| error.to_string())?;
        }
        show(ui, &[]);
        ui.set_feedback("Recent projects cleared".into());
        Ok(())
    }

    pub(super) fn open_project_at(&self, ui: &PrismStudio, path: &Path) -> Result<(), String> {
        let project = prism_persistence::load(path).map_err(|error| error.to_string())?;
        apply_project_summary(ui, &project, path);
        ui.set_export_output(
            path.with_extension("export.mp4")
                .display()
                .to_string()
                .into(),
        );
        *self.project.borrow_mut() = Some(project);
        self.set_project_path(ui, path.to_path_buf());
        self.reset_view(ui);
        Ok(())
    }
}

fn show(ui: &PrismStudio, projects: &[PathBuf]) {
    let items = projects
        .iter()
        .map(|path| RecentProjectItem {
            name: path
                .file_stem()
                .and_then(|name| name.to_str())
                .unwrap_or("Untitled")
                .into(),
            path: path.display().to_string().into(),
            missing: !path.is_file(),
        })
        .collect::<Vec<_>>();
    ui.set_recent_projects(slint::ModelRc::new(slint::VecModel::from(items)));
}
