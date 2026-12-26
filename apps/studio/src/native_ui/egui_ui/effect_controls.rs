//! Effect Controls: Clip, Title and Source sections switched by
//! tabs, the selection's name, then the clip's Video (Motion, Opacity, Crop,
//! effects) or Audio (waveform, Volume) settings. Timing and editing
//! sections are in `effect_controls_clip.rs`; Title and Source in
//! `effect_controls_more.rs`.

use super::panels::{Tab, draw_tab};
use super::property_list::{Open, bind, group_label, note, row, section, value_field};
use super::widgets::{Action, text_elided};
use super::{Studio, theme};
use crate::i18n::{en, ident, tr, tr_with};
use crate::native_ui::toolkit::Model;
use egui::{Color32, Rect, Sense, Ui, pos2, vec2};

impl Studio {
    pub(super) fn effect_controls(&self, ui: &mut Ui, body: Rect) {
        let mut ui = ui.new_child(egui::UiBuilder::new().max_rect(body.shrink(8.0)));
        egui::ScrollArea::vertical()
            .id_salt("effect_controls-1")
            .auto_shrink(false)
            .show(&mut ui, |ui| {
                ui.spacing_mut().item_spacing.y = 2.0;
                self.inspector_sections(ui);
                self.inspector_name(ui);
                match self.ui.get_inspector_section().as_str() {
                    "Clip" if self.ui.get_selected_clip_index() >= 0 => self.clip_controls(ui),
                    "Title" => self.title_controls(ui),
                    "Source" => self.source_controls(ui),
                    _ => {}
                }
            });
    }

    pub(super) fn properties_panel(&self, ui: &mut Ui, body: Rect) {
        if self.ui.get_inspector_section().as_str() == "Source" {
            self.metadata_panel(ui, body);
            return;
        }
        let mut panel = ui.new_child(egui::UiBuilder::new().max_rect(body.shrink(8.0)));
        egui::ScrollArea::vertical()
            .id_salt("selection-properties")
            .auto_shrink(false)
            .show(&mut panel, |ui| {
                ui.spacing_mut().item_spacing.y = 2.0;
                self.inspector_name(ui);
                let enabled = !self.ui.get_inspector_locked();
                if self.ui.get_inspector_section().as_str() == "Title" {
                    self.title_controls(ui);
                } else if self.ui.get_selected_clip_index() >= 0 {
                    if self.ui.get_selected_is_audio() {
                        self.audio_controls(ui, enabled);
                    } else {
                        self.video_controls(ui, enabled);
                    }
                } else {
                    ui.label(tr("Select a clip or title to edit its properties."));
                }
            });
    }

    fn inspector_sections(&self, ui: &mut Ui) {
        let (strip, _) = ui.allocate_exact_size(vec2(ui.available_width(), 26.0), Sense::hover());
        let current = self.ui.get_inspector_section();
        let painter = ui.painter().clone();
        let mut x = strip.left();
        for section in [ident("Clip"), ident("Title"), ident("Source")] {
            let label = tr(section).into_owned();
            let width = painter
                .layout_no_wrap(label.clone(), theme::bold(12.0), Color32::WHITE)
                .size()
                .x
                + 20.0;
            let rect = Rect::from_min_size(pos2(x, strip.top()), vec2(width, 24.0));
            x += width;
            let tab = Tab {
                id: section,
                label,
                hint: "",
            };
            if draw_tab(ui, &painter, &tab, rect, current.as_str() == section, false) {
                self.ui.set_inspector_section(section.into());
            }
        }
    }

    fn inspector_name(&self, ui: &mut Ui) {
        let text = match self.ui.get_inspector_section().as_str() {
            "Clip" if self.ui.get_selected_clip_index() < 0 => {
                tr("(no clip selected)").into_owned()
            }
            "Clip" => format!(
                "{} * {}",
                self.ui.get_sequence_name(),
                self.ui.get_inspector_name()
            ),
            "Title" if self.ui.get_selected_title_index() < 0 => {
                tr("(no title selected)").into_owned()
            }
            "Title" => format!(
                "{} * {}",
                self.ui.get_sequence_name(),
                self.ui.get_title_text()
            ),
            _ if self.ui.get_selected_media().is_empty() => tr("(no source selected)").into_owned(),
            _ => tr_with("Source * {}", &self.ui.get_selected_media()),
        };
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 26.0), Sense::hover());
        text_elided(
            ui.painter(),
            rect.left() + 4.0,
            rect.center().y,
            &text,
            theme::font(12.0),
            theme::text_dim(),
            rect.width() - 8.0,
        );
    }

    fn clip_controls(&self, ui: &mut Ui) {
        let locked = self.ui.get_inspector_locked();
        let audio = self.ui.get_selected_is_audio();
        let kind = if locked {
            en(" · locked track")
        } else if audio {
            en(" · audio clip")
        } else {
            en(" · video clip")
        };
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 18.0), Sense::hover());
        ui.painter().text(
            rect.left_center(),
            egui::Align2::LEFT_CENTER,
            format!("{}{}", self.ui.get_inspector_track(), tr(kind)),
            theme::font(11.0),
            theme::text_faint(),
        );
        if audio {
            self.waveform_strip(ui);
            self.audio_controls(ui, !locked);
        } else {
            self.video_controls(ui, !locked);
        }
        self.effect_stack(ui, !locked);
        self.clip_timing(ui, !locked);
        self.time_remap_section(ui, !locked);
        self.clip_keyframes(ui, !locked);
        self.keyframe_graph(ui, !locked);
        self.transition_controls(ui, !locked);
        self.clip_edits(ui, !locked);
        self.linked_av(ui);
        self.precision_edits(ui, !locked);
    }

    fn video_controls(&self, ui: &mut Ui, enabled: bool) {
        const APPLY: &str = "timeline.apply_transform";
        group_label(ui, "Video");
        let (open, reset) = section(
            ui,
            &self.icons,
            "Motion",
            &Open::Local(true),
            true,
            Some(enabled),
        );
        if reset {
            self.ui
                .invoke_command_invoked("timeline.reset_motion".into());
        }
        if open {
            row(ui, "Position", |ui| {
                bind!(
                    self,
                    ui,
                    get_clip_transform_position_x,
                    set_clip_transform_position_x,
                    enabled,
                    APPLY
                );
                bind!(
                    self,
                    ui,
                    get_clip_transform_position_y,
                    set_clip_transform_position_y,
                    enabled,
                    APPLY
                );
            });
            self.scale_controls(ui, enabled);
            row(ui, "Rotation", |ui| {
                bind!(
                    self,
                    ui,
                    get_clip_transform_rotation,
                    set_clip_transform_rotation,
                    enabled,
                    APPLY
                );
            });
            row(ui, "Anchor Point", |ui| {
                bind!(
                    self,
                    ui,
                    get_clip_transform_anchor_x,
                    set_clip_transform_anchor_x,
                    enabled,
                    APPLY
                );
                bind!(
                    self,
                    ui,
                    get_clip_transform_anchor_y,
                    set_clip_transform_anchor_y,
                    enabled,
                    APPLY
                );
            });
            row(ui, "Follow", |ui| {
                let follow = Action::new("Follow Mask Below")
                    .quiet()
                    .enabled(enabled)
                    .height(24.0)
                    .show(ui, &self.icons)
                    .on_hover_text(tr(
                        "Move this clip with the tracked mask on the clip beneath it, keeping \
                         where it sits now",
                    ));
                #[cfg(test)]
                {
                    self.probe.borrow_mut().follow_mask = Some(follow.rect);
                }
                if follow.clicked()
                    && let Err(error) = self.runtime.follow_mask(&self.ui)
                {
                    self.ui.set_feedback(error.into());
                }
            });
        }
        self.opacity_and_crop(ui, enabled);
        note(
            ui,
            "Position in pixels · scale 1 = 100% · rotation in degrees · anchor and crop 0–1 of the frame · opacity 0–1.",
            10.0,
            theme::text_faint(),
        );
    }

    fn scale_controls(&self, ui: &mut Ui, enabled: bool) {
        let key = egui::Id::new("motion-proportional-scale");
        let mut linked = ui.data(|data| data.get_temp::<bool>(key)).unwrap_or(false);
        row(ui, "Scale", |ui| {
            bind!(
                self,
                ui,
                get_clip_transform_scale_x,
                set_clip_transform_scale_x,
                enabled,
                if linked {
                    "timeline.scale_proportionally"
                } else {
                    "timeline.apply_transform"
                }
            );
            if !linked {
                bind!(
                    self,
                    ui,
                    get_clip_transform_scale_y,
                    set_clip_transform_scale_y,
                    enabled,
                    "timeline.apply_transform"
                );
            }
            if ui
                .checkbox(&mut linked, tr("Link X/Y"))
                .on_hover_text(tr(
                    "Scale both axes while preserving their current proportions",
                ))
                .changed()
            {
                ui.data_mut(|data| data.insert_temp(key, linked));
            }
        });
    }

    /// How the clip combines with the tracks beneath it.
    fn blend_mode(&self, ui: &mut Ui, enabled: bool) {
        let current = self.ui.get_clip_blend_mode();
        let shown = prism_project::ClipBlendMode::from_name(current.as_str()).unwrap_or_default();
        ui.add_enabled_ui(enabled, |ui| {
            egui::ComboBox::from_id_salt("clip-blend-mode")
                .selected_text(tr(shown.label()))
                .width(ui.available_width().min(160.0))
                .show_ui(ui, |ui| {
                    for mode in prism_project::ClipBlendMode::ALL {
                        if ui
                            .selectable_label(mode == shown, tr(mode.label()))
                            .clicked()
                        {
                            self.ui.invoke_command_invoked(
                                format!("clip.blend.{}", mode.name()).into(),
                            );
                        }
                    }
                })
                .response
                .on_hover_text(tr("How the clip combines with the tracks beneath it"));
        });
    }

    fn opacity_and_crop(&self, ui: &mut Ui, enabled: bool) {
        const APPLY: &str = "timeline.apply_transform";
        let (open, reset) = section(
            ui,
            &self.icons,
            "Opacity",
            &Open::Local(true),
            true,
            Some(enabled),
        );
        if reset {
            self.ui
                .invoke_command_invoked("timeline.reset_opacity".into());
        }
        if open {
            row(ui, "Opacity", |ui| {
                bind!(
                    self,
                    ui,
                    get_clip_transform_opacity,
                    set_clip_transform_opacity,
                    enabled,
                    APPLY
                );
            });
            row(ui, "Blend Mode", |ui| self.blend_mode(ui, enabled));
        }
        let (open, reset) = section(
            ui,
            &self.icons,
            "Crop",
            &Open::Local(false),
            true,
            Some(enabled),
        );
        if reset {
            self.ui.invoke_command_invoked("timeline.reset_crop".into());
        }
        if open {
            row(ui, "Left / Top", |ui| {
                bind!(
                    self,
                    ui,
                    get_clip_transform_crop_left,
                    set_clip_transform_crop_left,
                    enabled,
                    APPLY
                );
                bind!(
                    self,
                    ui,
                    get_clip_transform_crop_top,
                    set_clip_transform_crop_top,
                    enabled,
                    APPLY
                );
            });
            row(ui, "Right / Bottom", |ui| {
                bind!(
                    self,
                    ui,
                    get_clip_transform_crop_right,
                    set_clip_transform_crop_right,
                    enabled,
                    APPLY
                );
                bind!(
                    self,
                    ui,
                    get_clip_transform_crop_bottom,
                    set_clip_transform_crop_bottom,
                    enabled,
                    APPLY
                );
            });
        }
    }

    fn audio_controls(&self, ui: &mut Ui, enabled: bool) {
        const APPLY: &str = "timeline.apply_fades";
        group_label(ui, "Audio");
        if section(ui, &self.icons, "Volume", &Open::Local(true), true, None).0 {
            self.selected_clip_gain(ui);
            row(ui, "Fade In", |ui| {
                bind!(self, ui, get_clip_fade_in, set_clip_fade_in, enabled, APPLY);
            });
            row(ui, "Fade Out", |ui| {
                bind!(
                    self,
                    ui,
                    get_clip_fade_out,
                    set_clip_fade_out,
                    enabled,
                    APPLY
                );
            });
            note(
                ui,
                "Linear fades in seconds. Track gain and pan are in the Audio Track Mixer.",
                10.0,
                theme::text_faint(),
            );
        }
    }

    /// The selected audio clip's waveform, 48 points high.
    fn waveform_strip(&self, ui: &mut Ui) {
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 48.0), Sense::hover());
        let painter = ui.painter();
        painter.rect_filled(rect, 2.0, Color32::from_rgb(0x17, 0x1c, 0x1b));
        painter.hline(
            rect.x_range(),
            rect.center().y,
            egui::Stroke::new(1.0, Color32::from_rgb(0x41, 0x67, 0x5d)),
        );
        let peaks: Vec<f32> = self.ui.get_selected_waveform().iter().collect();
        #[allow(clippy::cast_precision_loss)]
        let pitch = rect.width() / peaks.len().max(1) as f32;
        for (index, peak) in peaks.iter().enumerate() {
            #[allow(clippy::cast_precision_loss)]
            let x = rect.left() + index as f32 * pitch;
            let height = (peak * (rect.height() - 8.0)).max(1.0);
            painter.rect_filled(
                Rect::from_center_size(
                    pos2(x + (pitch - 1.0).max(1.0) / 2.0, rect.center().y),
                    vec2((pitch - 1.0).max(1.0), height),
                ),
                0.0,
                Color32::from_rgb(0x69, 0xaa, 0x98),
            );
        }
    }

    /// The clip's effects in the order they apply: bypass, name, order,
    /// reset and remove, then each setting, as the old `EffectStack`.
    fn effect_stack(&self, ui: &mut Ui, enabled: bool) {
        let effects = self.ui.get_clip_effects();
        let count = effects.row_count();
        if count == 0 {
            note(
                ui,
                "No effects. Add one from the Effects panel.",
                10.0,
                theme::text_faint(),
            );
        }
        if count > 0 {
            self.property_filter_row(ui);
        }
        let keyed = self.keyed_settings();
        let filter = self.ui.property_filter();
        let animated_only = self.ui.animated_only();
        for (index, effect) in effects.iter().enumerate() {
            let shown: Vec<usize> = (0..effect.params.row_count())
                .filter(|&setting| {
                    let label = effect
                        .params
                        .row_data(setting)
                        .map(|param| param.label.to_string())
                        .unwrap_or_default();
                    setting_shown(
                        &filter,
                        &effect.name,
                        &label,
                        keyed.contains(&(index, setting)),
                        animated_only,
                    )
                })
                .collect();
            let filtering = animated_only || !filter.trim().is_empty();
            if filtering && shown.is_empty() {
                continue;
            }
            self.effect_row(ui, index, count, &effect, enabled, &shown);
        }
    }

    /// Effect Controls' filter: words a setting must match, and whether to
    /// show only settings with keyframes.
    fn property_filter_row(&self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            let mut filter = self.ui.property_filter();
            let field = ui.add(
                egui::TextEdit::singleline(&mut filter)
                    .hint_text(tr("Filter settings"))
                    .desired_width(ui.available_width() - 120.0),
            );
            #[cfg(test)]
            {
                self.probe.borrow_mut().property_filter = Some(field.rect);
            }
            if field.changed() {
                self.ui.set_property_filter(filter);
            }
            let mut animated = self.ui.animated_only();
            if ui
                .checkbox(&mut animated, tr("Animated only"))
                .on_hover_text(tr("Show only settings that have keyframes"))
                .changed()
            {
                self.ui.set_animated_only(animated);
            }
        });
    }

    /// The (effect, setting) pairs of the selected clip that have keyframes.
    fn keyed_settings(&self) -> Vec<(usize, usize)> {
        let index = self.ui.get_selected_clip_index();
        usize::try_from(index)
            .ok()
            .and_then(|row| self.ui.get_timeline_clips().row_data(row))
            .map(|item| {
                item.keyframes
                    .iter()
                    .filter_map(|key| match key.keyframe.property {
                        prism_project::AnimatedProperty::Effect { effect, setting } => {
                            Some((usize::from(effect), usize::from(setting)))
                        }
                        _ => None,
                    })
                    .collect()
            })
            .unwrap_or_default()
    }

    /// One effect: its header row, then its settings when open.
    fn effect_row(
        &self,
        ui: &mut Ui,
        index: usize,
        count: usize,
        effect: &crate::native_ui::EffectItem,
        enabled: bool,
        shown: &[usize],
    ) {
        let (header, response) =
            ui.allocate_exact_size(vec2(ui.available_width(), 24.0), Sense::click());
        response.widget_info(|| {
            egui::WidgetInfo::labeled(egui::WidgetType::CollapsingHeader, true, tr(&effect.name))
        });
        let open_id = ui.id().with(("effect-open", index));
        let open = ui
            .ctx()
            .data(|data| data.get_temp::<bool>(open_id))
            .unwrap_or(true);
        let painter = ui.painter().clone();
        if response.hovered() {
            painter.rect_filled(header, 0.0, theme::RAISED);
        }
        let chevron = if open {
            "chevron-down"
        } else {
            "chevron-right"
        };
        if let Some(texture) = self.icons.get(ui.ctx(), chevron, 12.0) {
            painter.image(
                texture.id(),
                Rect::from_min_size(
                    pos2(header.left() + 4.0, header.center().y - 6.0),
                    vec2(12.0, 12.0),
                ),
                Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
                theme::text_dim(),
            );
        }
        let name_colour = if effect.enabled {
            theme::TEXT
        } else {
            theme::text_faint()
        };
        text_elided(
            &painter,
            header.left() + 44.0,
            header.center().y,
            &tr(&effect.name),
            theme::font(12.0),
            name_colour,
            header.width() - 150.0,
        );
        let command = self.effect_buttons(ui, header, index, count, effect, enabled);
        if let Some(action) = command {
            self.ui
                .invoke_command_invoked(format!("effect.{action}.{index}").into());
        } else if response.clicked() {
            ui.ctx().data_mut(|data| data.insert_temp(open_id, !open));
        }
        if open {
            for (setting, param) in effect
                .params
                .iter()
                .enumerate()
                .filter(|(setting, _)| shown.contains(setting))
            {
                row(ui, &param.label, |ui| {
                    let edit = value_field(
                        ui,
                        &format!("effect-{index}-{setting}"),
                        &param.value,
                        enabled,
                    );
                    if edit.accepted {
                        let text = edit.text.unwrap_or_else(|| param.value.to_string());
                        let (index, setting) = (
                            i32::try_from(index).unwrap_or(-1),
                            i32::try_from(setting).unwrap_or(-1),
                        );
                        self.ui.invoke_effect_edit(index, setting, text.into());
                    }
                });
            }
            if matches!(effect.name.as_str(), "Colour Mask" | "Chroma Key") {
                self.colour_mask_pick(ui, index, enabled);
            }
            if effect.can_limit {
                self.mask_mode(ui, index, effect, enabled);
            }
        }
    }

    /// A shape mask's mode (`docs/QUESTIONS.md`, "Masks that limit an
    /// effect"): cut the clip, or limit the next effect to the mask.
    fn mask_mode(
        &self,
        ui: &mut Ui,
        index: usize,
        effect: &crate::native_ui::EffectItem,
        enabled: bool,
    ) {
        let limiting = !effect.limits.is_empty();
        row(ui, "Mode", |ui| {
            for (label, hint, on) in [
                (
                    en("Cut Clip"),
                    en("Show the clip only inside the mask"),
                    !limiting,
                ),
                (
                    en("Limit Next Effect"),
                    en("Apply the next effect below only inside the mask; the clip stays whole"),
                    limiting,
                ),
            ] {
                let button = Action::new(label)
                    .quiet()
                    .active(on)
                    .enabled(enabled)
                    .height(24.0)
                    .hint(hint)
                    .show(ui, &self.icons);
                #[cfg(test)]
                if !on && label == "Limit Next Effect" {
                    self.probe.borrow_mut().limit_next_effect = Some(button.rect);
                }
                if button.clicked() && !on {
                    self.ui
                        .invoke_command_invoked(format!("effect.limit.{index}").into());
                }
            }
        });
        if limiting {
            let text = if effect.limits.as_str() == "nothing" {
                en("No effect below to limit yet: add one under this mask.").to_owned()
            } else {
                tr_with("Limits {} to the inside of this mask.", &effect.limits)
            };
            super::property_list::note(ui, &text, 11.0, theme::text_faint());
        }
    }

    /// Arms the eyedropper for a Colour Mask or Chroma Key: the next click
    /// on the Program picture sets its key colour.
    fn colour_mask_pick(&self, ui: &mut Ui, index: usize, enabled: bool) {
        let picking = self.ui.colour_picking() && self.ui.colour_pick_effect() == Some(index);
        row(ui, "Key colour", |ui| {
            let response = Action::new(if picking {
                "Click Program…"
            } else {
                "Pick from Program"
            })
            .quiet()
            .active(picking)
            .enabled(enabled && self.ui.get_has_program_frame())
            .height(24.0)
            .show(ui, &self.icons)
            .on_hover_text(tr("Set the key colour from a point on the Program picture"));
            if response.clicked() {
                self.ui.set_colour_pick_effect((!picking).then_some(index));
                self.ui.set_colour_picking(!picking);
            }
        });
        row(ui, "View", |ui| {
            let matte = self.ui.get_show_matte();
            let button = Action::new("Show Matte")
                .quiet()
                .active(matte)
                .height(24.0)
                .show(ui, &self.icons)
                .on_hover_text(
                    tr("Show the top clip's transparency on the Program monitor: white is kept, black keyed out"),
                );
            #[cfg(test)]
            {
                self.probe.borrow_mut().show_matte = Some(button.rect);
            }
            if button.clicked() {
                self.ui.invoke_command_invoked("view.matte".into());
            }
        });
    }

    /// The bypass, order, reset and remove buttons in an effect's header.
    fn effect_buttons(
        &self,
        ui: &mut Ui,
        header: Rect,
        index: usize,
        count: usize,
        effect: &crate::native_ui::EffectItem,
        enabled: bool,
    ) -> Option<&'static str> {
        let slot = |x: f32| Rect::from_min_size(pos2(x, header.top() + 1.0), vec2(22.0, 22.0));
        let mut command = None;
        let bypass_hint = if effect.enabled {
            en("Turn this effect off (bypass)")
        } else {
            en("Turn this effect on")
        };
        if Action::new("fx")
            .hint(bypass_hint)
            .quiet()
            .active(effect.enabled)
            .enabled(enabled)
            .show_at(ui, &self.icons, slot(header.left() + 18.0))
            .clicked()
        {
            command = Some("toggle");
        }
        if Action::new("↑")
            .hint("Move up (applies earlier)")
            .quiet()
            .enabled(enabled && index > 0)
            .show_at(ui, &self.icons, slot(header.right() - 104.0))
            .clicked()
        {
            command = Some("up");
        }
        if Action::new("↓")
            .hint("Move down (applies later)")
            .quiet()
            .enabled(enabled && index + 1 < count)
            .show_at(ui, &self.icons, slot(header.right() - 78.0))
            .clicked()
        {
            command = Some("down");
        }
        if Action::new("Reset")
            .icon_only("retry")
            .hint(tr_with("Reset {}", &tr(&effect.name)))
            .quiet()
            .enabled(enabled)
            .show_at(ui, &self.icons, slot(header.right() - 52.0))
            .clicked()
        {
            command = Some("reset");
        }
        if Action::new("Remove")
            .icon_only("close")
            .hint(tr_with("Remove {}", &tr(&effect.name)))
            .quiet()
            .enabled(enabled)
            .show_at(ui, &self.icons, slot(header.right() - 26.0))
            .clicked()
        {
            command = Some("remove");
        }
        command
    }
}

/// Whether a setting shows under Effect Controls' filter: every word of
/// `filter` is in its effect's name or its label, and, with `animated_only`,
/// it has keyframes.
pub(super) fn setting_shown(
    filter: &str,
    effect: &str,
    label: &str,
    animated: bool,
    animated_only: bool,
) -> bool {
    if animated_only && !animated {
        return false;
    }
    let searchable = format!("{effect} {label} {} {}", tr(effect), tr(label)).to_lowercase();
    filter
        .split_whitespace()
        .all(|word| searchable.contains(&word.to_lowercase()))
}

#[cfg(test)]
mod filter_tests {
    use super::setting_shown;

    #[test]
    fn the_filter_matches_words_and_keyframes() {
        assert!(setting_shown("", "Crop", "Left", false, false));
        assert!(setting_shown("crop LEFT", "Crop", "Left", false, false));
        assert!(!setting_shown("crop top", "Crop", "Left", false, false));
        assert!(setting_shown(
            "blur",
            "Gaussian Blur",
            "Radius",
            false,
            false
        ));
        assert!(!setting_shown("", "Crop", "Left", false, true));
        assert!(setting_shown("", "Crop", "Left", true, true));
    }
}
