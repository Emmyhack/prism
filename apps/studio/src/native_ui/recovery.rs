//! Autosave scheduling and crash recovery for the Studio runtime.

use super::*;

impl NativeExportRuntime {
    pub(super) fn refresh_recovery(&self, ui: &PrismStudio) {
        let candidates = self
            .project_path
            .borrow()
            .as_deref()
            .map(prism_persistence::list_autosaves)
            .transpose();
        match candidates {
            Ok(Some(candidates)) => {
                ui.set_recovery_count(i32::try_from(candidates.len()).unwrap_or(i32::MAX));
                if let Some(candidate) = candidates.first() {
                    ui.set_recovery_revision(candidate.revision.to_string().into());
                    ui.set_recovery_path(candidate.path.display().to_string().into());
                } else {
                    ui.set_recovery_revision("".into());
                    ui.set_recovery_path("".into());
                }
                *self.recovery_candidates.borrow_mut() = candidates;
            }
            Ok(None) => {
                self.recovery_candidates.borrow_mut().clear();
                ui.set_recovery_count(0);
                ui.set_recovery_revision("".into());
                ui.set_recovery_path("".into());
            }
            Err(error) => {
                self.recovery_candidates.borrow_mut().clear();
                ui.set_recovery_count(0);
                ui.set_recovery_revision("".into());
                ui.set_recovery_path("".into());
                ui.set_feedback(format!("Could not inspect recovery files: {error}").into());
            }
        }
    }

    pub(super) fn reset_autosave_scheduler(&self, ui: &PrismStudio) {
        self.autosave_scheduler.borrow_mut().take();
        self.pending_autosave.borrow_mut().take();
        let Some(path) = self.project_path.borrow().clone() else {
            self.autosave_preferences
                .set(AutosavePreferences::default());
            ui.set_autosave_enabled(false);
            ui.set_autosave_retention(5);
            ui.set_autosave_status("UNAVAILABLE".into());
            return;
        };
        let store = AutosavePreferencesStore::new(path.with_extension("autosave.json"));
        let preferences = match store.load() {
            Ok(preferences) => preferences,
            Err(error) => {
                ui.set_feedback(format!("Could not load autosave preferences: {error}").into());
                AutosavePreferences::default()
            }
        };
        self.autosave_preferences.set(preferences);
        ui.set_autosave_enabled(preferences.enabled);
        ui.set_autosave_retention(
            i32::try_from(preferences.retained_revisions).unwrap_or(i32::MAX),
        );
        if !preferences.enabled {
            ui.set_autosave_status("DISABLED".into());
            return;
        }
        match prism_persistence::AutosaveScheduler::spawn(path, 2) {
            Ok(scheduler) => {
                *self.autosave_scheduler.borrow_mut() = Some(scheduler);
                ui.set_autosave_status("READY".into());
            }
            Err(error) => {
                ui.set_autosave_status("FAILED".into());
                ui.set_feedback(format!("Could not start autosave: {error}").into());
            }
        }
    }

    pub(super) fn update_autosave_preferences(
        &self,
        ui: &PrismStudio,
        toggle_enabled: bool,
    ) -> Result<(), String> {
        let mut preferences = self.autosave_preferences.get();
        if toggle_enabled {
            preferences.enabled = !preferences.enabled;
        } else {
            preferences.retained_revisions = match preferences.retained_revisions {
                1 => 5,
                5 => 10,
                10 => 20,
                _ => 1,
            };
        }
        self.set_autosave_preferences(ui, preferences)
    }

    /// Saves `preferences` beside the project and puts them in use.
    pub(super) fn set_autosave_preferences(
        &self,
        ui: &PrismStudio,
        preferences: AutosavePreferences,
    ) -> Result<(), String> {
        let project_path =
            self.project_path.borrow().clone().ok_or_else(|| {
                "Save the project before changing autosave preferences".to_owned()
            })?;
        AutosavePreferencesStore::new(project_path.with_extension("autosave.json"))
            .save(preferences)
            .map_err(|error| error.to_string())?;
        self.autosave_preferences.set(preferences);
        self.reset_autosave_scheduler(ui);
        ui.set_feedback(
            format!(
                "Autosave {} · retaining {} revisions",
                if preferences.enabled {
                    "enabled"
                } else {
                    "disabled"
                },
                preferences.retained_revisions
            )
            .into(),
        );
        Ok(())
    }

    pub(super) fn recover_latest(&self, ui: &PrismStudio) -> Result<(), String> {
        let source = self
            .recovery_candidates
            .borrow()
            .first()
            .map(|candidate| candidate.path.clone())
            .ok_or_else(|| "No recovery candidate is available".to_owned())?;
        let default_name = self
            .project_path
            .borrow()
            .as_deref()
            .and_then(Path::file_stem)
            .and_then(|name| name.to_str())
            .map_or_else(
                || "Recovered.prism".to_owned(),
                |name| format!("{name}.recovered.prism"),
            );
        let Some(destination) = rfd::FileDialog::new()
            .set_title("Recover Prism Autosave As")
            .set_file_name(default_name)
            .add_filter("Prism Project", &["prism"])
            .save_file()
        else {
            return Ok(());
        };
        let revision = prism_persistence::recover_autosave(&source, &destination)
            .map_err(|error| error.to_string())?;
        let project = prism_persistence::load(&destination).map_err(|error| error.to_string())?;
        apply_project_summary(ui, &project, &destination);
        ui.set_export_output(
            destination
                .with_extension("export.mp4")
                .display()
                .to_string()
                .into(),
        );
        *self.project.borrow_mut() = Some(project);
        self.set_project_path(ui, destination);
        self.reset_view(ui);
        ui.set_feedback(
            format!("Recovered autosave revision {revision} into a new project").into(),
        );
        Ok(())
    }
}
