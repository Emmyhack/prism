//! Effect Controls' Time Remapping section (`docs/QUESTIONS.md`, "Time
//! remapping"): speed ramps and freeze frames inside the selected video clip.

use super::Studio;
use super::property_list::{Open, buttons, note, row, section, value_field};
use super::theme;
use crate::i18n::en;
use crate::native_ui::toolkit::Model as _;
use egui::Ui;

impl Studio {
    pub(super) fn time_remap_section(&self, ui: &mut Ui, enabled: bool) {
        if !self.ui.get_remap_clip() {
            return;
        }
        let rows: Vec<_> = self.ui.get_remap_rows().iter().collect();
        let speeds: Vec<_> = self.ui.get_remap_speeds().iter().collect();
        let remapped = !rows.is_empty();
        let open = Open::Local(remapped);
        if !section(ui, &self.icons, "Time Remapping", &open, remapped, None).0 {
            return;
        }
        if remapped {
            for (index, (label, speed)) in rows.iter().zip(&speeds).enumerate() {
                self.remap_stretch(ui, enabled, index, label, speed, rows.len());
            }
        } else {
            note(
                ui,
                "Plays at the clip's speed. Add a point at the playhead, then set each stretch's speed or freeze it.",
                11.0,
                theme::text_dim(),
            );
        }
        let clicked = buttons(
            ui,
            &self.icons,
            24.0,
            &[
                (
                    en("Add Point at Playhead"),
                    en("Split the stretch under the playhead without changing playback"),
                    enabled,
                    false,
                ),
                (
                    en("Remove Time Remap"),
                    en("Play the clip at its constant speed again"),
                    enabled && remapped,
                    false,
                ),
            ],
        );
        match clicked {
            Some(0) => self.run_remap("remap.add"),
            Some(1) => self.run_remap("remap.clear"),
            _ => {}
        }
        if remapped {
            note(
                ui,
                "A speed change takes the difference from the next stretch, so the clip keeps its length. Linked audio is not remapped.",
                10.0,
                theme::text_faint(),
            );
        }
    }

    fn run_remap(&self, command: &str) {
        self.ui.invoke_command_invoked(command.into());
    }

    /// One stretch: its time span, an editable speed, Freeze, and Remove
    /// for the point that ends it (not the clip's last frame).
    fn remap_stretch(
        &self,
        ui: &mut Ui,
        enabled: bool,
        index: usize,
        label: &str,
        speed: &str,
        count: usize,
    ) {
        row(ui, label, |ui| {
            let salt = format!("remap-speed-{index}");
            let edit = value_field(ui, &salt, speed, enabled);
            let typed = ui.id().with(("remap-typed", index));
            if let Some(text) = edit.text {
                ui.ctx().data_mut(|data| data.insert_temp(typed, text));
            }
            if edit.accepted {
                let text = ui
                    .ctx()
                    .data_mut(|data| data.remove_temp::<String>(typed))
                    .unwrap_or_default();
                let text = text.trim().trim_end_matches('%').trim();
                if !text.is_empty() && !text.eq_ignore_ascii_case("freeze") {
                    self.run_remap(&format!("remap.speed.{index}.{text}"));
                }
            }
            let mut items = vec![(
                en("Freeze"),
                en("Hold this stretch on its first frame"),
                enabled && speed != "Freeze",
                speed == "Freeze",
            )];
            if index + 1 < count {
                items.push((
                    en("Remove"),
                    en("Remove the point that ends this stretch"),
                    enabled,
                    false,
                ));
            }
            match buttons(ui, &self.icons, 22.0, &items) {
                Some(0) => self.run_remap(&format!("remap.freeze.{index}")),
                Some(1) => self.run_remap(&format!("remap.remove.{}", index + 1)),
                _ => {}
            }
        });
    }
}
