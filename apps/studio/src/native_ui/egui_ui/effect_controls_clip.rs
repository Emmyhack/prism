//! Effect Controls' timing and editing sections for the selected clip: Time, Keyframes, Clip, Linked Audio and Video, Precision Edits.

use super::property_list::{Open, ROW, bind, buttons, note, nudge, row, section};
use super::widgets::Action;
use super::{Studio, theme};
use crate::i18n::{en, tr};
use crate::native_ui::toolkit::Model as _;
use egui::{Sense, Ui, vec2};

/// Keyframe properties of a video clip, two rows of three.
const VIDEO_KEYFRAMES: [[(&str, &str); 3]; 2] = [
    [
        ("positionX", en("Position X")),
        ("positionY", en("Position Y")),
        ("rotation", en("Rotation")),
    ],
    [
        ("scaleX", en("Scale X")),
        ("scaleY", en("Scale Y")),
        ("opacity", en("Opacity")),
    ],
];
const EASINGS: [(&str, &str); 6] = [
    ("linear", en("Linear")),
    ("hold", en("Hold")),
    ("easeIn", en("Ease In")),
    ("easeOut", en("Ease Out")),
    ("easeInOut", en("Ease In/Out")),
    ("bezier", en("Custom")),
];

/// An indented block, as the old `padding-left: 38px` layouts.
fn indented<R>(ui: &mut Ui, contents: impl FnOnce(&mut Ui) -> R) -> R {
    ui.horizontal_top(|ui| {
        ui.add_space(super::property_list::INDENT);
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 4.0;
            contents(ui)
        })
        .inner
    })
    .inner
}

/// A label 96 points wide then a value field, as the paired A/V rows.
fn labelled<R>(ui: &mut Ui, label: &str, contents: impl FnOnce(&mut Ui) -> R) -> R {
    ui.allocate_ui_with_layout(
        vec2(ui.available_width(), ROW),
        egui::Layout::left_to_right(egui::Align::Center),
        |ui| {
            let (rect, _) = ui.allocate_exact_size(vec2(96.0, ROW), Sense::hover());
            ui.painter().text(
                rect.left_center(),
                egui::Align2::LEFT_CENTER,
                tr(label),
                theme::font(12.0),
                theme::TEXT,
            );
            contents(ui)
        },
    )
    .inner
}

impl Studio {
    fn run(&self, command: &str) {
        self.ui.invoke_command_invoked(command.into());
    }

    fn nudges(&self, ui: &mut Ui, enabled: bool, back: &str, forward: &str) {
        let (left, right) = nudge(ui, &self.icons, enabled);
        if left {
            self.run(back);
        }
        if right {
            self.run(forward);
        }
    }

    pub(super) fn clip_timing(&self, ui: &mut Ui, enabled: bool) {
        const APPLY: &str = "timeline.apply_timing";
        if !section(ui, &self.icons, "Time", &Open::Local(true), false, None).0 {
            return;
        }
        row(ui, "Start", |ui| {
            bind!(self, ui, get_clip_start, set_clip_start, enabled, APPLY);
            self.nudges(ui, enabled, "timeline.move_left", "timeline.move_right");
        });
        row(ui, "Source In", |ui| {
            bind!(
                self,
                ui,
                get_clip_source_in,
                set_clip_source_in,
                enabled,
                APPLY
            );
            self.nudges(
                ui,
                enabled,
                "timeline.trim_in_left",
                "timeline.trim_in_right",
            );
        });
        row(ui, "Duration", |ui| {
            bind!(
                self,
                ui,
                get_clip_duration,
                set_clip_duration,
                enabled,
                APPLY
            );
            self.nudges(
                ui,
                enabled,
                "timeline.trim_out_left",
                "timeline.trim_out_right",
            );
        });
        row(ui, "Speed", |ui| {
            ui.label(
                egui::RichText::new(self.ui.get_clip_speed().as_str())
                    .font(theme::font(12.0))
                    .color(theme::ACCENT_TEXT),
            );
            if Action::new("Speed/Duration…")
                .hint("Change the clip's speed or its length on the timeline")
                .enabled(enabled)
                .size(104.0, 24.0)
                .show(ui, &self.icons)
                .clicked()
            {
                self.run("clip.speed_dialog");
            }
        });
        note(
            ui,
            "Seconds, or an exact fraction such as 3/2.",
            10.0,
            theme::text_faint(),
        );
    }

    pub(super) fn clip_keyframes(&self, ui: &mut Ui, enabled: bool) {
        if !section(
            ui,
            &self.icons,
            "Keyframes",
            &Open::Local(false),
            false,
            None,
        )
        .0
        {
            return;
        }
        indented(ui, |ui| {
            let current = self.ui.get_keyframe_property();
            let choose = |ui: &mut Ui, choices: &[(&str, &str)]| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 2.0;
                    for (id, label) in choices {
                        if Action::new(label)
                            .quiet()
                            .active(current.as_str() == *id)
                            .height(24.0)
                            .show(ui, &self.icons)
                            .clicked()
                        {
                            self.ui.set_keyframe_property((*id).into());
                        }
                    }
                });
            };
            if self.ui.get_selected_is_audio() {
                choose(ui, &[("audioGain", en("Volume"))]);
            } else {
                for line in VIDEO_KEYFRAMES {
                    choose(ui, &line);
                }
            }
            self.effect_keyframe_choice(ui, current.as_str());
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                let (rect, _) = ui.allocate_exact_size(vec2(62.0, ROW), Sense::hover());
                ui.painter().text(
                    rect.left_center(),
                    egui::Align2::LEFT_CENTER,
                    tr("Time / Value"),
                    theme::font(12.0),
                    theme::TEXT,
                );
                bind!(
                    self,
                    ui,
                    get_keyframe_time,
                    set_keyframe_time,
                    enabled,
                    "timeline.set_keyframe"
                );
                bind!(
                    self,
                    ui,
                    get_keyframe_value,
                    set_keyframe_value,
                    enabled,
                    "timeline.set_keyframe"
                );
            });
            let easing = self.ui.get_keyframe_interpolation();
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 2.0;
                for (id, label) in EASINGS {
                    if Action::new(label)
                        .quiet()
                        .active(easing.as_str() == id)
                        .height(24.0)
                        .show(ui, &self.icons)
                        .clicked()
                    {
                        self.ui.set_keyframe_interpolation(id.into());
                    }
                }
            });
            note(
                ui,
                "Time is from the clip's start, in seconds.",
                10.0,
                theme::text_faint(),
            );
            match buttons(
                ui,
                &self.icons,
                28.0,
                &[
                    (en("Add Keyframe"), "", enabled, false),
                    (en("Delete Keyframe"), "", enabled, false),
                ],
            ) {
                Some(0) => self.run("timeline.set_keyframe"),
                Some(_) => self.run("timeline.delete_keyframe"),
                None => {}
            }
        });
    }

    /// A dropdown of the clip's effect settings to keyframe, when it has any.
    fn effect_keyframe_choice(&self, ui: &mut Ui, current: &str) {
        let effects = self.ui.get_clip_effects();
        let choices: Vec<(String, String)> = effects
            .iter()
            .enumerate()
            .flat_map(|(effect, item)| {
                item.params
                    .iter()
                    .enumerate()
                    .map(move |(setting, param)| {
                        (
                            format!("effect.{effect}.{setting}"),
                            format!("{} · {}", tr(&item.name), tr(&param.label)),
                        )
                    })
                    .collect::<Vec<_>>()
            })
            .collect();
        if choices.is_empty() {
            return;
        }
        let shown = choices.iter().find(|(id, _)| id == current).map_or_else(
            || tr("Effect setting…").into_owned(),
            |(_, label)| label.clone(),
        );
        egui::ComboBox::from_id_salt("effect-keyframe-setting")
            .selected_text(shown)
            .width(ui.available_width().min(260.0))
            .show_ui(ui, |ui| {
                for (id, label) in &choices {
                    if ui.selectable_label(id == current, label).clicked() {
                        self.ui.set_keyframe_property(id.as_str().into());
                    }
                }
            });
    }

    pub(super) fn clip_edits(&self, ui: &mut Ui, enabled: bool) {
        if !section(ui, &self.icons, "Clip", &Open::Local(false), false, None).0 {
            return;
        }
        indented(ui, |ui| {
            let dissolve = match (
                self.ui.get_selected_has_transition(),
                self.ui.get_selected_is_audio(),
            ) {
                (true, false) => en("Remove Dissolve"),
                (false, false) => en("Cross Dissolve"),
                (true, true) => en("Remove Crossfade"),
                (false, true) => en("Crossfade"),
            };
            match buttons(
                ui,
                &self.icons,
                28.0,
                &[
                    (
                        en("Match Frame"),
                        en("Show the selected clip's source frame in the Source monitor · F"),
                        true,
                        false,
                    ),
                    (
                        dissolve,
                        en("Apply or remove a cross dissolve or crossfade at the clip's end"),
                        enabled && self.ui.get_selected_has_next(),
                        false,
                    ),
                ],
            ) {
                Some(0) => self.run("source.match_frame"),
                Some(_) => self.run("timeline.toggle_dissolve"),
                None => {}
            }
            match buttons(
                ui,
                &self.icons,
                28.0,
                &[
                    (
                        en("Duplicate"),
                        en("Duplicate to the end of the track"),
                        enabled,
                        false,
                    ),
                    (
                        en("Clear"),
                        en("Delete the clip and leave its gap"),
                        enabled,
                        false,
                    ),
                    (
                        en("Ripple Delete"),
                        en("Delete the clip and close the gap"),
                        enabled,
                        false,
                    ),
                ],
            ) {
                Some(0) => self.run("timeline.duplicate"),
                Some(1) => self.run("timeline.delete"),
                Some(_) => self.run("timeline.ripple_delete"),
                None => {}
            }
            if self.ui.get_selected_track_index() >= 0 {
                match buttons(
                    ui,
                    &self.icons,
                    28.0,
                    &[
                        (en("Move Track Up"), "", true, false),
                        (en("Move Track Down"), "", true, false),
                    ],
                ) {
                    Some(0) => self.run("timeline.track_up"),
                    Some(_) => self.run("timeline.track_down"),
                    None => {}
                }
            }
        });
    }

    pub(super) fn linked_av(&self, ui: &mut Ui) {
        let set = |open: bool| self.ui.set_paired_tools_open(open);
        let open = Open::Bound(self.ui.get_paired_tools_open(), &set);
        if !section(
            ui,
            &self.icons,
            "Linked Audio and Video",
            &open,
            false,
            None,
        )
        .0
        {
            return;
        }
        let can = self.ui.get_can_edit_av();
        indented(ui, |ui| {
            note(
                ui,
                &self.ui.get_aligned_av_detail(),
                11.0,
                if can { theme::SUCCESS } else { theme::WARNING },
            );
            match buttons(
                ui,
                &self.icons,
                28.0,
                &[
                    (
                        en("Split A/V"),
                        en("Split the matching picture and sound together"),
                        can,
                        false,
                    ),
                    (
                        en("Delete A/V"),
                        en("Remove both aligned clips, leaving their gaps"),
                        can,
                        false,
                    ),
                    (
                        en("Ripple Delete A/V"),
                        en("Remove matching picture and sound and close time on both tracks"),
                        can,
                        false,
                    ),
                ],
            ) {
                Some(0) => self.run("timeline.split_av"),
                Some(1) => self.run("timeline.delete_av"),
                Some(_) => self.run("timeline.ripple_delete_av"),
                None => {}
            }
            labelled(ui, "Move both to", |ui| {
                bind!(
                    self,
                    ui,
                    get_paired_start,
                    set_paired_start,
                    can,
                    "timeline.move_av"
                );
            });
            labelled(ui, "Source In", |ui| {
                bind!(
                    self,
                    ui,
                    get_paired_source_in,
                    set_paired_source_in,
                    can,
                    "timeline.trim_av"
                );
            });
            labelled(ui, "Duration", |ui| {
                bind!(
                    self,
                    ui,
                    get_paired_duration,
                    set_paired_duration,
                    can,
                    "timeline.trim_av"
                );
            });
        });
    }

    pub(super) fn precision_edits(&self, ui: &mut Ui, enabled: bool) {
        let set = |open: bool| self.ui.set_precision_open(open);
        let open = Open::Bound(self.ui.get_precision_open(), &set);
        if !section(ui, &self.icons, "Precision Edits", &open, false, None).0 {
            return;
        }
        let detail = if self.ui.get_selected_companion_index() >= 0 {
            en("Slip edits aligned A/V · Roll and Slide edit this track")
        } else {
            en("Precision edits affect the selected track")
        };
        note(ui, detail, 10.0, theme::text_faint());
        for (label, back, forward) in [
            (en("Slip"), "timeline.slip_left", "timeline.slip_right"),
            (
                en("Roll In"),
                "timeline.roll_in_left",
                "timeline.roll_in_right",
            ),
            (
                en("Roll Out"),
                "timeline.roll_out_left",
                "timeline.roll_out_right",
            ),
            (en("Slide"), "timeline.slide_left", "timeline.slide_right"),
        ] {
            row(ui, label, |ui| self.nudges(ui, enabled, back, forward));
        }
    }
}
