//! A Mixer strip's insert slots (`docs/QUESTIONS.md`, "Track inserts"): a
//! button naming the track's inserts opens a list of them, in the order
//! they apply, each with its bypass, move, remove and settings, and a
//! button for each audio effect while a slot is free.

use super::property_list::value_field;
use super::widgets::Action;
use super::{Studio, theme};
use crate::i18n::{en, tr, tr_with};
use crate::native_ui::MixerTrackItem;
use egui::{Rect, Ui};
use prism_project::{AUDIO_EFFECTS, AudioEffect, MAX_TRACK_AUDIO_EFFECTS};

/// The slot button's text: the first insert's name, and how many more.
fn summary(inserts: &[AudioEffect]) -> String {
    match inserts {
        [] => en("Inserts").to_owned(),
        [only] => tr(only.kind.name()).into_owned(),
        [first, rest @ ..] => format!("{} +{}", tr(first.kind.name()), rest.len()),
    }
}

/// A setting's value as its field shows it.
fn setting_text(value: f32, low: f32, high: f32) -> String {
    if high - low <= 1.0 {
        format!("{value:.2}")
    } else {
        format!("{value:.1}")
    }
}

impl Studio {
    pub(super) fn insert_slots(&self, ui: &mut Ui, slot: Rect, row: i32, track: &MixerTrackItem) {
        let inserts = &track.inserts;
        let response = Action::new(&summary(inserts))
            .hint(
                "Effects on the whole track, before its fader: the sum of its clips \
                 runs through them in order",
            )
            .quiet()
            .active(inserts.iter().any(|insert| insert.enabled))
            .show_at(ui, &self.icons, slot);
        #[cfg(test)]
        if row == 0 {
            self.probe.borrow_mut().mixer_inserts = Some(response.rect);
        }
        egui::Popup::menu(&response)
            .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
            .show(|ui| {
                ui.set_min_width(200.0);
                ui.label(
                    egui::RichText::new(tr("Track inserts"))
                        .font(theme::bold(12.0))
                        .color(theme::TEXT_STRONG),
                );
                if inserts.is_empty() {
                    ui.label(
                        egui::RichText::new(tr("None yet. They apply before the fader."))
                            .font(theme::font(11.0))
                            .color(theme::text_dim()),
                    );
                }
                for (slot, insert) in inserts.iter().enumerate() {
                    self.insert_slot(ui, row, (slot, inserts.len()), insert);
                }
                if inserts.len() < MAX_TRACK_AUDIO_EFFECTS {
                    ui.separator();
                    ui.label(
                        egui::RichText::new(tr("Add an insert"))
                            .font(theme::font(11.0))
                            .color(theme::text_dim()),
                    );
                    ui.horizontal_wrapped(|ui| {
                        ui.set_max_width(220.0);
                        for (index, kind) in AUDIO_EFFECTS.iter().enumerate() {
                            let response = ui.button(tr(kind.name()));
                            #[cfg(test)]
                            if row == 0 && index == 0 {
                                self.probe.borrow_mut().mixer_insert_add = Some(response.rect);
                            }
                            if response.clicked() {
                                self.mixer_action_value(row, "insert-add", &index.to_string());
                            }
                        }
                    });
                } else {
                    ui.label(
                        egui::RichText::new(tr_with(
                            "{} inserts is the most a track holds",
                            &MAX_TRACK_AUDIO_EFFECTS.to_string(),
                        ))
                        .font(theme::font(11.0))
                        .color(theme::text_dim()),
                    );
                }
            });
    }

    fn insert_slot(
        &self,
        ui: &mut Ui,
        row: i32,
        (slot, count): (usize, usize),
        insert: &AudioEffect,
    ) {
        ui.separator();
        let value = slot.to_string();
        ui.horizontal(|ui| {
            let mut on = insert.enabled;
            let response = ui
                .checkbox(&mut on, tr(insert.kind.name()))
                .on_hover_text(tr("Untick to bypass; its settings are kept"));
            #[cfg(test)]
            if (row, slot) == (0, 0) {
                self.probe.borrow_mut().mixer_insert_bypass = Some(response.rect);
            }
            if response.changed() {
                self.mixer_action_value(row, "insert-bypass", &value);
            }
        });
        ui.horizontal(|ui| {
            if ui
                .add_enabled(slot > 0, egui::Button::new(tr("Up")))
                .clicked()
            {
                self.mixer_action_value(row, "insert-up", &value);
            }
            if ui
                .add_enabled(slot + 1 < count, egui::Button::new(tr("Down")))
                .clicked()
            {
                self.mixer_action_value(row, "insert-down", &value);
            }
            if ui.button(tr("Remove")).clicked() {
                self.mixer_action_value(row, "insert-remove", &value);
            }
        });
        for (setting, ((label, low, high), current)) in insert
            .kind
            .ranges()
            .iter()
            .zip(insert.kind.values())
            .enumerate()
        {
            ui.label(
                egui::RichText::new(tr(label))
                    .font(theme::font(11.0))
                    .color(theme::TEXT),
            );
            let edit = value_field(
                ui,
                &format!("insert-{row}-{slot}-{setting}"),
                &setting_text(current, *low, *high),
                true,
            );
            if edit.accepted {
                self.mixer_action_value(
                    row,
                    "insert-set",
                    &format!("{slot}.{setting}.{}", edit.text.unwrap_or_default()),
                );
            }
        }
    }

    fn mixer_action_value(&self, row: i32, action: &str, value: &str) {
        self.ui
            .invoke_mixer_action(row, action.into(), value.into());
    }
}

#[cfg(test)]
mod tests {
    use super::summary;
    use prism_project::{AudioEffect, AudioEffectKind};

    #[test]
    fn the_slot_button_names_the_first_insert() {
        let high_pass = AudioEffect::new(AudioEffectKind::HighPass { cutoff_hz: 80.0 });
        assert_eq!(summary(&[]), "Inserts");
        assert_eq!(summary(&[high_pass]), "High-Pass Filter");
        assert_eq!(
            summary(&[high_pass, high_pass, high_pass]),
            "High-Pass Filter +2"
        );
    }
}
