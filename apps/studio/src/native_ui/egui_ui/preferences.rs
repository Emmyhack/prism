//! Edit › Preferences… (#650): Studio's settings in one window, sections on
//! the left. Each control changes the same state as the menu item or panel
//! that also sets it, at once.

use super::Studio;
use super::theme;
use super::widgets::Action;
use crate::i18n::{en, tr};
use crate::native_ui::preferences;
use egui::{Rect, Ui, pos2, vec2};

/// The sections, as (id, name).
const SECTIONS: [(&str, &str); 5] = [
    ("general", en("General")),
    ("playback", en("Playback")),
    ("export", en("Export")),
    ("autosave", en("Auto Save")),
    ("keyboard", en("Keyboard")),
];

fn note(ui: &mut Ui, text: &str) {
    ui.label(
        egui::RichText::new(tr(text))
            .font(theme::font(11.0))
            .color(theme::text_dim()),
    );
}

fn check(ui: &mut Ui, enabled: bool, value: bool, label: &str) -> bool {
    let mut value = value;
    ui.add_enabled(
        enabled,
        egui::Checkbox::new(&mut value, tr(label).into_owned()),
    )
    .changed()
}

impl Studio {
    pub(super) fn preferences_dialog(&self, ui: &mut Ui) {
        let Some(inner) = Self::dialog_box(ui, 560.0, 380.0, en("Preferences")) else {
            self.ui.set_preferences_open(false);
            return;
        };
        if ui.input(|input| input.key_pressed(egui::Key::Escape)) {
            self.ui.set_preferences_open(false);
            return;
        }
        let current = self.ui.get_preferences_section();
        let list = Rect::from_min_size(
            pos2(inner.left(), inner.top() + 32.0),
            vec2(128.0, inner.height() - 72.0),
        );
        for (index, (id, name)) in (0_u8..).zip(SECTIONS) {
            let slot = Rect::from_min_size(
                pos2(list.left(), list.top() + f32::from(index) * 30.0),
                vec2(list.width(), 28.0),
            );
            if Action::new(name)
                .quiet()
                .active(current.as_str() == id)
                .show_at(ui, &self.icons, slot)
                .clicked()
            {
                self.ui.set_preferences_section(id.into());
            }
        }
        let body = Rect::from_min_max(
            pos2(list.right() + 20.0, list.top()),
            pos2(inner.right(), inner.bottom() - 40.0),
        );
        let mut body_ui = ui.new_child(
            egui::UiBuilder::new()
                .id_salt("prism-preferences")
                .max_rect(body),
        );
        body_ui.spacing_mut().item_spacing.y = 8.0;
        match current.as_str() {
            "playback" => self.preferences_playback(&mut body_ui),
            "export" => self.preferences_export(&mut body_ui),
            "autosave" => self.preferences_autosave(&mut body_ui),
            "keyboard" => self.preferences_keyboard(&mut body_ui),
            _ => self.preferences_general(&mut body_ui),
        }
        let close = Rect::from_min_size(
            pos2(inner.right() - 84.0, inner.bottom() - 30.0),
            vec2(84.0, 30.0),
        );
        if Action::new(en("Close"))
            .primary()
            .show_at(ui, &self.icons, close)
            .clicked()
        {
            self.ui.set_preferences_open(false);
        }
    }

    fn preferences_general(&self, ui: &mut Ui) {
        note(ui, "Interface language");
        ui.horizontal(|ui| {
            for language in crate::i18n::Language::ALL {
                if Action::new(language.native_name())
                    .quiet()
                    .active(crate::i18n::language() == language)
                    .size(96.0, 28.0)
                    .show(ui, &self.icons)
                    .clicked()
                {
                    preferences::set_language(language);
                }
            }
        });
        let high = crate::contrast::high_contrast();
        if check(ui, true, high, "High Contrast") {
            preferences::set_high_contrast(!high);
        }
    }

    fn preferences_playback(&self, ui: &mut Ui) {
        let available = self.runtime.gpu_available();
        if check(
            ui,
            available,
            self.runtime.gpu_rendering.get() && available,
            "GPU Rendering",
        ) {
            self.ui.invoke_command_invoked("view.gpu_rendering".into());
        }
        if !available {
            note(ui, "No GPU was found, so playback uses the CPU.");
        }
        if check(
            ui,
            true,
            prism_media::hardware_decode_method().is_some(),
            "Hardware Decoding",
        ) {
            self.ui
                .invoke_command_invoked("view.hardware_decode".into());
        }
        if check(
            ui,
            true,
            self.runtime.audio_scrubbing.get(),
            "Audio Scrubbing",
        ) {
            self.ui
                .invoke_command_invoked("playback.toggle_audio_scrub".into());
        }
    }

    fn preferences_export(&self, ui: &mut Ui) {
        let on = self.ui.export_render_on_gpu();
        if check(ui, true, on, "Render on GPU") {
            preferences::set_export_on_gpu(&self.ui, !on);
        }
        note(
            ui,
            "The default for new exports; the Export panel can change it for one export.",
        );
    }

    fn preferences_autosave(&self, ui: &mut Ui) {
        let saved = self.runtime.project_path.borrow().is_some();
        let settings = self.runtime.autosave_preferences.get();
        if check(ui, saved, settings.enabled, "Save Automatically") {
            let command = if settings.enabled {
                "preferences.autosave.off"
            } else {
                "preferences.autosave.on"
            };
            self.ui.invoke_command_invoked(command.into());
        }
        note(ui, "Revisions to keep");
        ui.horizontal(|ui| {
            for count in preferences::RETAINED {
                if Action::new(&count.to_string())
                    .quiet()
                    .active(settings.retained_revisions == count)
                    .enabled(saved)
                    .size(48.0, 28.0)
                    .show(ui, &self.icons)
                    .clicked()
                {
                    self.ui.invoke_command_invoked(
                        format!("preferences.autosave.keep.{count}").into(),
                    );
                }
            }
        });
        note(
            ui,
            if saved {
                "Auto Save settings belong to this project and are saved beside it."
            } else {
                "Save the project to choose its Auto Save settings."
            },
        );
    }

    fn preferences_keyboard(&self, ui: &mut Ui) {
        note(ui, "Keyboard layout");
        let preset = self.ui.get_keyboard_preset();
        ui.horizontal(|ui| {
            for (id, label) in [
                (crate::i18n::ident("Premiere"), en("Standard")),
                (crate::i18n::ident("Prism"), en("Prism")),
            ] {
                if Action::new(label)
                    .quiet()
                    .active(preset.as_str() == id)
                    .size(96.0, 28.0)
                    .show(ui, &self.icons)
                    .clicked()
                {
                    self.ui.set_keyboard_preset(id.into());
                    self.ui.invoke_shortcuts_changed();
                }
            }
        });
        if Action::new(en("Open Keyboard Shortcuts"))
            .height(28.0)
            .show(ui, &self.icons)
            .clicked()
        {
            self.ui.set_preferences_open(false);
            self.ui.set_active_workspace("EDIT".into());
            self.ui.invoke_command_invoked("view.shortcuts".into());
        }
        note(
            ui,
            "Change, clear, export and import keys in the Keyboard Shortcuts panel.",
        );
    }
}
