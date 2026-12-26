//! Effect Controls for the video transition at the selected cut: its kind,
//! the direction a wipe, push or slide moves, and a wipe's edge softness
//! (`docs/QUESTIONS.md`, "Wipe, push and slide transitions").

use super::Studio;
use super::property_list::{Open, row, section};
use crate::i18n::tr;
use crate::native_ui::transition_ui::{restyle_command, transition_title};
use egui::{Slider, Ui};
use prism_project::{MAX_WIPE_SOFTNESS, TransitionDirection, TransitionKind, TransitionSettings};

/// The settings a transition keeps when it becomes `to`: the direction from
/// one moving kind to another, the softness only while it stays a wipe.
fn carried(
    from: TransitionKind,
    settings: TransitionSettings,
    to: TransitionKind,
) -> TransitionSettings {
    TransitionSettings {
        direction: if to.moves() && from.moves() {
            settings.direction
        } else {
            TransitionDirection::default()
        },
        softness: if to == TransitionKind::Wipe && from == TransitionKind::Wipe {
            settings.softness
        } else {
            0
        },
    }
}

impl Studio {
    /// The Transition section, shown when the cut after the selected video
    /// clip has a transition. Each change is one undoable step; the
    /// softness slider commits when released.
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
            if kind == TransitionKind::Wipe {
                let draft = ui.id().with("transition-softness");
                let mut shown = ui
                    .ctx()
                    .data(|data| data.get_temp::<u8>(draft))
                    .unwrap_or(settings.softness);
                row(ui, "Softness", |ui| {
                    let slider = ui
                        .add(Slider::new(&mut shown, 0..=MAX_WIPE_SOFTNESS).suffix("%"))
                        .on_hover_text(tr("Width of the wipe's soft edge; 0% is a hard edge"));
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
        });
        if let Some((kind, settings)) = chosen {
            self.ui
                .invoke_command_invoked(restyle_command(kind, settings).into());
        }
    }
}
