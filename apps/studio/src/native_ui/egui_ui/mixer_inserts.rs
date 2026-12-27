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
use prism_project::{AUDIO_EFFECTS, MAX_TRACK_AUDIO_EFFECTS};

/// An insert's name: its plugin's, or the built-in effect's.
fn insert_name(track: &MixerTrackItem, slot: usize) -> String {
    match track.plugin_inserts.get(slot) {
        Some(Some((name, _))) => name.clone(),
        _ => track
            .inserts
            .get(slot)
            .map(|insert| tr(insert.kind.name()).into_owned())
            .unwrap_or_default(),
    }
}

/// The slot button's text: the first insert's name, and how many more.
fn summary(track: &MixerTrackItem) -> String {
    match track.inserts.len() {
        0 => en("Inserts").to_owned(),
        1 => insert_name(track, 0),
        count => format!("{} +{}", insert_name(track, 0), count - 1),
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
        let response = Action::new(&summary(track))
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
                for slot in 0..inserts.len() {
                    self.insert_slot(ui, row, (slot, inserts.len()), track);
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
                    let plugins = crate::native_ui::plugins_ui::plugin_names();
                    if !plugins.is_empty() {
                        ui.label(
                            egui::RichText::new(tr("Plugins"))
                                .font(theme::font(11.0))
                                .color(theme::text_dim()),
                        );
                        ui.horizontal_wrapped(|ui| {
                            ui.set_max_width(220.0);
                            for (index, name) in plugins.iter().enumerate() {
                                if ui.button(name).clicked() {
                                    self.mixer_action_value(
                                        row,
                                        "insert-plugin",
                                        &index.to_string(),
                                    );
                                }
                            }
                        });
                    }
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
        track: &MixerTrackItem,
    ) {
        let Some(insert) = track.inserts.get(slot) else {
            return;
        };
        ui.separator();
        let value = slot.to_string();
        ui.horizontal(|ui| {
            let mut on = insert.enabled;
            let response = ui
                .checkbox(&mut on, insert_name(track, slot))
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
        let rows: Vec<(String, String)> = match track.plugin_inserts.get(slot) {
            Some(Some((_, params))) => params
                .iter()
                .map(|param| (param.label.to_string(), param.value.to_string()))
                .collect(),
            _ => insert
                .kind
                .ranges()
                .iter()
                .zip(insert.kind.values())
                .map(|((label, low, high), current)| {
                    (tr(label).into_owned(), setting_text(current, *low, *high))
                })
                .collect(),
        };
        for (setting, (label, current)) in rows.iter().enumerate() {
            ui.label(
                egui::RichText::new(label)
                    .font(theme::font(11.0))
                    .color(theme::TEXT),
            );
            let edit = value_field(ui, &format!("insert-{row}-{slot}-{setting}"), current, true);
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
    use crate::native_ui::MixerTrackItem;
    use prism_project::{AudioEffect, AudioEffectKind};

    #[test]
    fn the_slot_button_names_the_first_insert() {
        let high_pass = AudioEffect::new(AudioEffectKind::HighPass { cutoff_hz: 80.0 });
        let track = |inserts: Vec<AudioEffect>, plugin: Option<&str>| MixerTrackItem {
            plugin_inserts: inserts
                .iter()
                .enumerate()
                .map(|(slot, _)| {
                    plugin
                        .filter(|_| slot == 0)
                        .map(|name| (name.to_owned(), Vec::new()))
                })
                .collect(),
            inserts,
            ..Default::default()
        };
        assert_eq!(summary(&track(Vec::new(), None)), "Inserts");
        assert_eq!(summary(&track(vec![high_pass], None)), "High-Pass Filter");
        assert_eq!(
            summary(&track(vec![high_pass; 3], None)),
            "High-Pass Filter +2"
        );
        assert_eq!(
            summary(&track(vec![high_pass; 2], Some("Prism Test Gain"))),
            "Prism Test Gain +1",
            "a plugin insert shows its plugin's name"
        );
    }
}
