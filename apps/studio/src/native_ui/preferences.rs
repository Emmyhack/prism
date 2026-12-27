//! The settings the Preferences window (#650) shares with the menus and
//! panels that also change them, so both show and save the same state.

use super::{NativeExportRuntime, PrismStudio};
use crate::i18n::tr_with;

/// View › Language and Preferences › General.
pub(crate) fn set_language(language: crate::i18n::Language) {
    crate::i18n::set_language(language);
    // Kept for later sessions; tests never write the user's settings.
    #[cfg(not(test))]
    if let Some(store) = crate::i18n::default_store() {
        let _ = crate::i18n::save(&store, language);
    }
}

/// View › High Contrast and Preferences › General.
pub(crate) fn set_high_contrast(high: bool) {
    crate::contrast::set_high_contrast(high);
    #[cfg(not(test))]
    if let Some(store) = crate::contrast::default_store() {
        let _ = crate::contrast::save(&store, high);
    }
}

/// Export › Render on GPU and Preferences › Export: the choice, saved for
/// later sessions (#554).
pub(crate) fn set_export_on_gpu(ui: &PrismStudio, on: bool) {
    ui.set_export_render_on_gpu(on);
    if let Some(store) = crate::gpu_setting::default_store() {
        let saved = crate::gpu_setting::load(Some(&store));
        let settings = crate::gpu_setting::GpuSettings {
            export: on,
            ..saved
        };
        if let Err(error) = crate::gpu_setting::save(&store, settings) {
            ui.set_feedback(
                tr_with("Could not save the GPU setting: {}", &error.to_string()).into(),
            );
        }
    }
}

/// The revision counts Auto Save can keep.
pub(crate) const RETAINED: [usize; 4] = [1, 5, 10, 20];

impl NativeExportRuntime {
    /// `preferences.autosave.on`, `.off` and `.keep.N` from the
    /// Preferences window.
    pub(super) fn preferences_command(
        &self,
        ui: &PrismStudio,
        command: &str,
    ) -> Result<(), String> {
        let mut preferences = self.autosave_preferences.get();
        match command {
            "preferences.autosave.on" => preferences.enabled = true,
            "preferences.autosave.off" => preferences.enabled = false,
            keep => {
                preferences.retained_revisions = keep
                    .strip_prefix("preferences.autosave.keep.")
                    .and_then(|count| count.parse().ok())
                    .filter(|count| RETAINED.contains(count))
                    .ok_or("Unknown preferences command")?;
            }
        }
        self.set_autosave_preferences(ui, preferences)
    }
}

#[cfg(test)]
mod tests {
    use crate::native_ui::active_sequence::set_active;
    use crate::native_ui::egui_ui::test_window::TestWindow;
    use crate::native_ui::project_edit::insert_media_into_project;
    use crate::native_ui::{
        NativeExportRuntime, PrismStudio, apply_project_summary, bind_editor_callbacks,
    };
    use egui::{Key, Modifiers};
    use prism_project::Project;
    use prism_timeline::RationalTime;
    use std::rc::Rc;

    type TestResult<T = ()> = Result<T, Box<dyn std::error::Error>>;

    #[test]
    #[allow(clippy::too_many_lines)]
    fn preferences_gather_the_settings_and_change_them_at_once() -> TestResult {
        set_active(None);
        let folder = std::env::temp_dir().join(format!("prism-preferences-{}", std::process::id()));
        std::fs::create_dir_all(&folder)?;
        let mut project = Project::new("Preferences");
        insert_media_into_project(
            &mut project,
            &folder.join("clip.mp4"),
            RationalTime::from_integer(2),
            true,
        )?;
        let path = folder.join("preferences.prism");
        prism_persistence::save_atomic(&project, &path)?;
        let ui = PrismStudio::new()?;
        apply_project_summary(&ui, &project, &path);
        let runtime = Rc::new(NativeExportRuntime::new(Some(project), Some(path)));
        bind_editor_callbacks(&ui, &runtime);
        let window = TestWindow::new(&ui, &runtime)?;
        ui.set_active_workspace("EDIT".into());
        window.draw("EDIT")?;

        // Ctrl/⌘ , opens it on General.
        window.key(Key::Comma, Modifiers::COMMAND)?;
        assert!(ui.get_preferences_open());
        window.draw("PREFERENCES")?;
        assert!(!crate::contrast::high_contrast());
        let contrast = window.named("High Contrast").ok_or("no High Contrast")?;
        window.click(contrast)?;
        assert!(
            crate::contrast::high_contrast(),
            "the same setting View › High Contrast shows"
        );
        window.click(contrast)?;
        assert!(!crate::contrast::high_contrast());

        // Playback: Audio Scrubbing goes through the Playback menu's command.
        window.click(window.named("Playback").ok_or("no Playback section")?)?;
        assert!(runtime.audio_scrubbing.get());
        window.click(
            window
                .named("Audio Scrubbing")
                .ok_or("no Audio Scrubbing")?,
        )?;
        assert!(!runtime.audio_scrubbing.get());

        // Export: Render on GPU.
        window.click(window.named("Export").ok_or("no Export section")?)?;
        assert!(ui.export_render_on_gpu());
        window.click(window.named("Render on GPU").ok_or("no Render on GPU")?)?;
        assert!(!ui.export_render_on_gpu());

        // Auto Save, for this saved project.
        window.click(window.named("Auto Save").ok_or("no Auto Save section")?)?;
        window.draw("PREFERENCES_AUTOSAVE")?;
        let enabled = runtime.autosave_preferences.get().enabled;
        window.click(
            window
                .named("Save Automatically")
                .ok_or("no Save Automatically")?,
        )?;
        assert_eq!(
            runtime.autosave_preferences.get().enabled,
            !enabled,
            "{}",
            ui.get_feedback()
        );
        window.click(window.named("10").ok_or("no 10")?)?;
        assert_eq!(
            runtime.autosave_preferences.get().retained_revisions,
            10,
            "{}",
            ui.get_feedback()
        );

        // Keyboard: the layout, shared with the Keyboard Shortcuts panel.
        window.click(window.named("Keyboard").ok_or("no Keyboard section")?)?;
        ui.set_keyboard_preset("Premiere".into());
        window.click(window.named("Prism").ok_or("no Prism layout")?)?;
        assert_eq!(ui.get_keyboard_preset().as_str(), "Prism");

        // Esc closes it.
        window.key(Key::Escape, Modifiers::NONE)?;
        assert!(!ui.get_preferences_open());
        let _ = std::fs::remove_dir_all(&folder);
        Ok(())
    }
}
