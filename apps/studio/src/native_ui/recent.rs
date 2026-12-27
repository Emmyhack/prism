//! Recent projects on Home and in File › Open Recent
//! (`crate::recent_projects` keeps the list).

use super::{NativeExportRuntime, PrismStudio, RecentProjectItem, apply_project_summary};
use crate::recent_projects;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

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
        self.cancel_stabilise_analysis();
        self.cancel_scene_cuts();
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
        if let Some(project) = self.project.borrow().as_ref() {
            NativeExportRuntime::report_missing_plugins(ui, project);
        }
        Ok(())
    }
}

/// How long ago `modified` was, as Home's recent list shows it.
fn age_text(modified: SystemTime, now: SystemTime) -> String {
    let seconds = now
        .duration_since(modified)
        .unwrap_or(Duration::ZERO)
        .as_secs();
    let ago = |count: u64, unit: &str| {
        if count == 1 {
            format!("1 {unit} ago")
        } else {
            format!("{count} {unit}s ago")
        }
    };
    match seconds {
        0..60 => "Just now".to_owned(),
        60..3_600 => ago(seconds / 60, "minute"),
        3_600..86_400 => ago(seconds / 3_600, "hour"),
        86_400..172_800 => "Yesterday".to_owned(),
        172_800..1_209_600 => ago(seconds / 86_400, "day"),
        1_209_600..5_184_000 => ago(seconds / 604_800, "week"),
        5_184_000..31_536_000 => ago(seconds / 2_592_000, "month"),
        _ => "Over a year ago".to_owned(),
    }
}

fn show(ui: &PrismStudio, projects: &[PathBuf]) {
    let now = SystemTime::now();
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
            modified: path
                .metadata()
                .and_then(|metadata| metadata.modified())
                .map(|modified| age_text(modified, now))
                .unwrap_or_default()
                .into(),
        })
        .collect::<Vec<_>>();
    ui.set_recent_projects(super::toolkit::list(items));
}

#[cfg(test)]
mod tests {
    use super::age_text;
    use std::time::{Duration, SystemTime};

    #[test]
    fn ages_read_naturally() {
        let now = SystemTime::UNIX_EPOCH + Duration::from_secs(100_000_000);
        let ago = |seconds| age_text(now - Duration::from_secs(seconds), now);
        assert_eq!(ago(5), "Just now");
        assert_eq!(ago(60), "1 minute ago");
        assert_eq!(ago(7_200), "2 hours ago");
        assert_eq!(ago(90_000), "Yesterday");
        assert_eq!(ago(3 * 86_400), "3 days ago");
        assert_eq!(ago(21 * 86_400), "3 weeks ago");
        assert_eq!(ago(90 * 86_400), "3 months ago");
        assert_eq!(ago(400 * 86_400), "Over a year ago");
        assert_eq!(age_text(now + Duration::from_secs(9), now), "Just now");
    }
}
