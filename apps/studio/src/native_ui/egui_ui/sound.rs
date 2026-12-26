//! The Sound panel (a Source-group tab): the selected audio clip's type, and
//! the controls that suit it. Each control is one audio effect on the clip
//! with an Amount from 0 to 10; a drag shows at once and is committed on
//! release, so each adjustment is one undoable step.

use super::colour::{pending, set_pending};
use super::widgets::{Action, empty_state};
use super::{Studio, theme};
use crate::i18n::{en, tr, tr_args, tr_with};
use crate::native_ui::sound_ui::{CONTROLS, Control, DEFAULT_AMOUNT, controls_for};
use crate::native_ui::toolkit::Model;
use egui::{Align2, Rect, Sense, Ui, pos2, vec2};
use prism_project::AudioClipType;

/// What each control does, for its tooltip.
const fn hint(control: Control) -> &'static str {
    match control {
        Control::Rumble => en("Removes low rumble, handling noise and hum (a high-pass filter)"),
        Control::Clarity => en("Less mud, more presence and air for speech (an equalizer)"),
        Control::Dynamics => en("Brings quiet and loud passages closer together (a compressor)"),
        Control::Noise => en("Turns down hiss and room noise between words (noise reduction)"),
        Control::Sibilance => en("Softens harsh s and sh sounds in speech (a de-esser)"),
        Control::Enhance => en(
            "Makes a voice recorded in an ordinary room sound closer and cleaner: less \
             rumble, noise and room echo, and a clearer tone (the Enhance Speech effect)",
        ),
    }
}

impl Studio {
    pub(super) fn sound_panel(&self, ui: &mut Ui, body: Rect) {
        if !self.ui.get_sound_clip() {
            empty_state(
                ui,
                body,
                "No audio clip selected",
                "Select an audio clip to set its type and clean up its sound.",
            );
            return;
        }
        let mut ui = ui.new_child(egui::UiBuilder::new().max_rect(body.shrink(12.0)));
        egui::ScrollArea::vertical()
            .id_salt("sound")
            .auto_shrink(false)
            .show(&mut ui, |ui| {
                ui.spacing_mut().item_spacing.y = 6.0;
                self.sound_type_row(ui);
                self.sound_match_row(ui);
                self.sound_hum_row(ui);
                let kind = AudioClipType::from_name(self.ui.get_sound_type().as_str());
                let Some(kind) = kind else {
                    ui.label(
                        egui::RichText::new(tr(
                            "Choose what the clip holds to see controls for it. The type \
                             changes nothing by itself.",
                        ))
                        .font(theme::font(11.0))
                        .color(theme::text_dim()),
                    );
                    return;
                };
                ui.label(
                    egui::RichText::new(tr(
                        "Each control is an effect on the clip; fine-tune or reorder it in \
                         Effect Controls.",
                    ))
                    .font(theme::font(10.0))
                    .color(theme::text_dim()),
                );
                let amounts: Vec<f32> = self.ui.get_sound_controls().iter().collect();
                for control in controls_for(kind) {
                    let index = CONTROLS.iter().position(|item| item == control);
                    let amount = index
                        .and_then(|index| amounts.get(index).copied())
                        .unwrap_or(-1.0);
                    self.sound_control(ui, *control, amount);
                }
            });
    }

    /// Dialogue, Music, SFX and Ambience; the current type is highlighted,
    /// Clear removes it, and Auto Tag types the selected clips by ear.
    fn sound_type_row(&self, ui: &mut Ui) {
        ui.add_space(4.0);
        let (heading, _) = ui.allocate_exact_size(vec2(ui.available_width(), 22.0), Sense::hover());
        ui.painter().text(
            heading.left_center(),
            Align2::LEFT_CENTER,
            tr("Audio Type"),
            theme::bold(12.0),
            theme::TEXT_STRONG,
        );
        let tag_text = self.ui.sound_tag_text();
        let tagging = tag_text.as_str() == crate::native_ui::sound_ui::auto_tag::TAGGING;
        let auto = Rect::from_min_size(
            pos2(heading.right() - 76.0, heading.top()),
            vec2(76.0, 22.0),
        );
        let response = Action::new(if tagging { "Cancel" } else { "Auto Tag" })
            .quiet()
            .hint(
                "Listen to the selected clips and set each one's type: dialogue, music, \
                 sound effects or ambience. Change any it gets wrong.",
            )
            .show_at(ui, &self.icons, auto);
        #[cfg(test)]
        {
            self.probe.borrow_mut().sound_auto_tag = Some(response.rect);
        }
        if response.clicked() {
            self.ui.invoke_command_invoked("sound.auto_tag".into());
        }
        let current = self.ui.get_sound_type();
        if !current.is_empty() {
            let clear =
                Rect::from_min_size(pos2(auto.left() - 62.0, heading.top()), vec2(56.0, 22.0));
            if Action::new("Clear")
                .quiet()
                .hint("Remove the clip's audio type (its effects stay)")
                .show_at(ui, &self.icons, clear)
                .clicked()
            {
                self.ui.invoke_command_invoked("sound.type.none".into());
            }
        }
        let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), 28.0), Sense::hover());
        let gap = 6.0;
        let count = AudioClipType::ALL.len();
        #[allow(clippy::cast_precision_loss)]
        let width = (row.width() - gap * (count - 1) as f32) / count as f32;
        for (index, kind) in AudioClipType::ALL.into_iter().enumerate() {
            #[allow(clippy::cast_precision_loss)]
            let left = row.left() + index as f32 * (width + gap);
            let slot = Rect::from_min_size(pos2(left, row.top()), vec2(width, 28.0));
            #[cfg(test)]
            {
                self.probe.borrow_mut().sound_types[index] = Some(slot);
            }
            if Action::new(kind.label())
                .active(current.as_str() == kind.name())
                .hint(tr_with(
                    "This clip holds {}",
                    &tr(kind.label()).to_lowercase(),
                ))
                .show_at(ui, &self.icons, slot)
                .clicked()
            {
                self.ui
                    .invoke_command_invoked(format!("sound.type.{}", kind.name()).into());
            }
        }
        if !tag_text.is_empty() {
            ui.label(
                egui::RichText::new(tag_text.as_str())
                    .font(theme::font(11.0))
                    .color(theme::text_dim()),
            );
        }
    }

    /// Match Loudness: a target and the action that sets the selected
    /// clips' gain to reach it.
    fn sound_match_row(&self, ui: &mut Ui) {
        use crate::native_ui::sound_ui::match_loudness::MATCHING;
        ui.add_space(6.0);
        ui.label(
            egui::RichText::new(tr("Match Loudness"))
                .font(theme::bold(12.0))
                .color(theme::TEXT_STRONG),
        )
        .on_hover_text(tr(
            "Measures each selected audio clip on its own (after its effects, before \
             track and master controls) and sets its clip gain so it plays at the target.",
        ));
        let text = self.ui.sound_match_text();
        let running = text.as_str() == MATCHING;
        ui.horizontal(|ui| {
            let mut target = self.ui.sound_match_lufs();
            let field = ui.add_enabled(
                !running,
                egui::DragValue::new(&mut target)
                    .range(-40.0..=-5.0)
                    .speed(0.1)
                    .fixed_decimals(1)
                    .suffix(" LUFS"),
            );
            if field.changed() {
                self.ui
                    .invoke_command_invoked(format!("sound.match_lufs.{target:.1}").into());
            }
            let kind = AudioClipType::from_name(self.ui.get_sound_type().as_str());
            ui.label(
                egui::RichText::new(kind.map_or_else(
                    || tr("untyped").into_owned(),
                    |kind| tr(kind.label()).to_lowercase(),
                ))
                .font(theme::font(11.0))
                .color(theme::text_dim()),
            )
            .on_hover_text(tr(
                "Each audio type keeps its own target; every clip is matched to its own \
                 type's target.",
            ));
            let label = if running { en("Cancel") } else { en("Match") };
            let response = Action::new(label)
                .hint("Set the selected clips' gain to the target")
                .size(88.0, 26.0)
                .show(ui, &self.icons);
            #[cfg(test)]
            {
                self.probe.borrow_mut().sound_match = Some(response.rect);
            }
            if response.clicked() {
                self.ui.invoke_command_invoked("sound.match".into());
            }
        });
        ui.horizontal(|ui| {
            use crate::native_ui::sound_ui::match_loudness::PRESETS;
            ui.label(
                egui::RichText::new(tr("Targets"))
                    .font(theme::font(11.0))
                    .color(theme::text_dim()),
            );
            let current = self.ui.sound_match_targets();
            for (name, label, targets) in PRESETS {
                let chosen = targets
                    .iter()
                    .zip(current)
                    .all(|(a, b)| (a - b).abs() < 0.05);
                let response = ui
                    .add_enabled(!running, egui::Button::selectable(chosen, label))
                    .on_hover_text(tr("Set every audio type's target from this preset"));
                if response.clicked() {
                    self.ui
                        .invoke_command_invoked(format!("sound.match_preset.{name}").into());
                }
            }
        });
        if !text.is_empty() {
            ui.label(
                egui::RichText::new(text.as_str())
                    .font(theme::font(11.0))
                    .color(theme::text_dim()),
            );
        }
    }

    /// Find Hum: checks the selected clips for mains hum and removes it.
    fn sound_hum_row(&self, ui: &mut Ui) {
        use crate::native_ui::sound_ui::find_hum::FINDING;
        let text = self.ui.sound_hum_text();
        let running = text.as_str() == FINDING;
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            let label = if running {
                en("Cancel")
            } else {
                en("Find Hum")
            };
            let response = Action::new(label)
                .hint(
                    "Listen for 50 or 60 Hz mains hum in the selected clips and add a \
                     Hum Removal tuned to it",
                )
                .size(88.0, 26.0)
                .show(ui, &self.icons);
            #[cfg(test)]
            {
                self.probe.borrow_mut().sound_hum = Some(response.rect);
            }
            if response.clicked() {
                self.ui.invoke_command_invoked("sound.find_hum".into());
            }
            if !text.is_empty() {
                ui.label(
                    egui::RichText::new(text.as_str())
                        .font(theme::font(11.0))
                        .color(theme::text_dim()),
                );
            }
        });
    }

    /// One control: a checkbox that adds or bypasses its effect, and its
    /// Amount while it is on.
    fn sound_control(&self, ui: &mut Ui, control: Control, amount: f32) {
        ui.add_space(6.0);
        let mut on = amount >= 0.0;
        let response = ui
            .checkbox(
                &mut on,
                egui::RichText::new(tr(control.label()))
                    .font(theme::bold(12.0))
                    .color(theme::TEXT_STRONG),
            )
            .on_hover_text(tr(hint(control)));
        if response.changed() {
            let action = if on { "on" } else { "off" };
            self.ui
                .invoke_command_invoked(format!("sound.{action}.{}", control.name()).into());
            return;
        }
        if !on {
            return;
        }
        let key = format!("sound-{}", control.name());
        let mut value = pending(ui, &key)
            .and_then(|values| values.first().copied())
            .unwrap_or(amount);
        let slider = ui
            .horizontal(|ui| {
                ui.label(
                    egui::RichText::new(tr("Amount"))
                        .font(theme::font(11.0))
                        .color(theme::TEXT),
                );
                ui.add(egui::Slider::new(&mut value, 0.0..=10.0).fixed_decimals(1))
            })
            .inner
            .on_hover_text(tr_args(
                "{}: 0 is gentle, 10 is strong. Double-click for {}.",
                &[&tr(hint(control)), &DEFAULT_AMOUNT.to_string()],
            ));
        if slider.double_clicked() {
            value = DEFAULT_AMOUNT;
        }
        if slider.changed() {
            set_pending(ui, &key, Some(vec![value]));
        }
        if slider.drag_stopped()
            || slider.double_clicked()
            || (slider.changed() && !slider.dragged())
        {
            set_pending(ui, &key, None);
            if (value - amount).abs() > 1e-4 {
                self.ui.invoke_command_invoked(
                    format!("sound.set.{}.{value:.2}", control.name()).into(),
                );
            }
        }
    }
}
