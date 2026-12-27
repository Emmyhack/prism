//! Effect Controls for the video transition at the selected cut: its kind,
//! the direction a wipe, push or slide moves, the edge softness of a wipe,
//! iris or clock wipe, and a Dip to Colour's colour (`docs/QUESTIONS.md`,
//! "Wipe, push and slide transitions" and "Iris and clock wipes").

use super::Studio;
use super::property_list::{Open, row, section};
use crate::i18n::tr;
use crate::native_ui::transition_ui::{carried, restyle_command, transition_title};
use egui::{Slider, Ui};
use prism_project::{MAX_WIPE_SOFTNESS, TransitionDirection, TransitionKind, TransitionSettings};

impl Studio {
    /// The Transition section, shown when the cut after the selected video
    /// clip has a transition. Each change is one undoable step; the
    /// softness slider and the colour picker commit when released.
    pub(super) fn transition_controls(&self, ui: &mut Ui, enabled: bool) {
        let Some(settings) = self.ui.get_selected_transition_settings() else {
            return;
        };
        let Some(kind) = TransitionKind::from_name(self.ui.get_selected_transition().as_str())
        else {
            return;
        };
        if !section(
            ui,
            &self.icons,
            "Transition",
            &Open::Local(true),
            false,
            None,
        )
        .0
        {
            return;
        }
        let mut chosen = None;
        ui.add_enabled_ui(enabled, |ui| {
            row(ui, "Type", |ui| {
                egui::ComboBox::from_id_salt("transition-kind")
                    .selected_text(transition_title(kind))
                    .width(150.0)
                    .show_ui(ui, |ui| {
                        for option in TransitionKind::VIDEO {
                            if ui
                                .selectable_label(option == kind, transition_title(option))
                                .clicked()
                                && option != kind
                            {
                                chosen = Some((option, carried(kind, settings, option)));
                            }
                        }
                    });
            });
            if kind.moves() {
                row(ui, "Direction", |ui| {
                    egui::ComboBox::from_id_salt("transition-direction")
                        .selected_text(settings.direction.label())
                        .width(150.0)
                        .show_ui(ui, |ui| {
                            for option in TransitionDirection::ALL {
                                if ui
                                    .selectable_label(option == settings.direction, option.label())
                                    .clicked()
                                    && option != settings.direction
                                {
                                    chosen = Some((
                                        kind,
                                        TransitionSettings {
                                            direction: option,
                                            ..settings
                                        },
                                    ));
                                }
                            }
                        });
                });
            }
            if kind.soft_edged() {
                let draft = ui.id().with("transition-softness");
                let mut shown = ui
                    .ctx()
                    .data(|data| data.get_temp::<u8>(draft))
                    .unwrap_or(settings.softness);
                row(ui, "Softness", |ui| {
                    let slider = ui
                        .add(Slider::new(&mut shown, 0..=MAX_WIPE_SOFTNESS).suffix("%"))
                        .on_hover_text(tr("Width of the soft edge; 0% is a hard edge"));
                    if slider.dragged() {
                        ui.ctx().data_mut(|data| data.insert_temp(draft, shown));
                    } else {
                        ui.ctx().data_mut(|data| data.remove::<u8>(draft));
                        if shown != settings.softness {
                            chosen = Some((
                                kind,
                                TransitionSettings {
                                    softness: shown,
                                    ..settings
                                },
                            ));
                        }
                    }
                });
            }
            if kind == TransitionKind::DipToColour
                && let Some(colour) = self.dip_colour_row(ui, settings.colour)
            {
                chosen = Some((kind, TransitionSettings { colour, ..settings }));
            }
        });
        if let Some((kind, settings)) = chosen {
            self.ui
                .invoke_command_invoked(restyle_command(kind, settings).into());
        }
    }

    /// Dip to Colour's colour picker: the colour to commit once the mouse is
    /// released after a change, if it differs from `colour`.
    #[cfg_attr(not(test), allow(clippy::unused_self))]
    fn dip_colour_row(&self, ui: &mut Ui, colour: [u8; 3]) -> Option<[u8; 3]> {
        let draft = ui.id().with("transition-colour");
        let mut shown = ui
            .ctx()
            .data(|data| data.get_temp::<[u8; 3]>(draft))
            .unwrap_or(colour);
        let mut chosen = None;
        row(ui, "Colour", |ui| {
            let picker = ui
                .color_edit_button_srgb(&mut shown)
                .on_hover_text(tr("The colour the dip passes through"));
            #[cfg(test)]
            {
                self.probe.borrow_mut().transition_colour = Some(picker.rect);
            }
            let held = ui.input(|input| input.pointer.any_down());
            if picker.changed() || held {
                ui.ctx().data_mut(|data| data.insert_temp(draft, shown));
            } else {
                ui.ctx().data_mut(|data| data.remove::<[u8; 3]>(draft));
                if shown != colour {
                    chosen = Some(shown);
                }
            }
        });
        chosen
    }
}
