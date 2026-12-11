//! The Project group's Captions, Effects and Progress tabs.

use super::project_panel::{column_header, list_frame, list_row, list_row_sensing};
use super::property_list::plain_field;
use super::widgets::{Action, empty_state, field, text_elided};
use super::{Studio, theme};
use crate::native_ui::effect_presets::{BUILT_IN_PRESETS, BuiltInPreset};
use crate::native_ui::effects_ui::effect_search_matches;
use crate::native_ui::toolkit::Model;
use egui::{Align2, Color32, Rect, Sense, Stroke, Ui, pos2, vec2};

pub(super) enum EffectDrag {
    Effect(i32),
    Preset(&'static BuiltInPreset),
    /// One of your own presets, by its place in the list.
    Own {
        index: usize,
        audio: bool,
    },
}

impl EffectDrag {
    pub(super) fn is_audio(&self) -> bool {
        match self {
            Self::Effect(index) => usize::try_from(*index).is_ok_and(|index| {
                index >= crate::native_ui::audio_effects_ui::AUDIO_CATALOG_OFFSET
            }),
            Self::Preset(preset) => preset.is_audio(),
            Self::Own { audio, .. } => *audio,
        }
    }

    pub(super) fn drop_command(&self, target: i32) -> String {
        match self {
            Self::Effect(index) => format!("effect.drop.{target}.{index}"),
            Self::Preset(preset) => format!("effect.preset.drop.{target}.{}", preset.id),
            Self::Own { index, .. } => format!("effect.preset.owndrop.{target}.{index}"),
        }
    }
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum EffectCategory {
    #[default]
    Video,
    Audio,
    Transitions,
    Presets,
}

impl EffectCategory {
    fn includes(self, index: i32) -> bool {
        let audio = usize::try_from(index)
            .is_ok_and(|index| index >= crate::native_ui::audio_effects_ui::AUDIO_CATALOG_OFFSET);
        match self {
            Self::Video => index >= 0 && !audio,
            Self::Audio => audio,
            Self::Transitions | Self::Presets => false,
        }
    }
}

#[derive(Clone)]
struct MediaLogDraft {
    project_id: prism_core::ProjectId,
    media_id: prism_core::MediaAssetId,
    saved: prism_project::MediaLog,
    edited: prism_project::MediaLog,
}

fn wrapped(ui: &mut Ui, text: &str, size: f32, colour: Color32) {
    ui.add(
        egui::Label::new(
            egui::RichText::new(text)
                .font(theme::font(size))
                .color(colour),
        )
        .wrap(),
    );
}

impl Studio {
    pub(super) fn captions_list(&self, ui: &mut Ui, body: Rect) {
        let captions = self.ui.get_captions();
        let selected = self.ui.get_selected_caption();
        // The footer's buttons need about 260 points; the count goes when
        // they would run into it.
        let summary = if body.width() < 340.0 {
            String::new()
        } else if captions.row_count() == 1 {
            "1 caption".to_owned()
        } else {
            format!("{} captions", captions.row_count())
        };
        let editor = if selected >= 0 { 124.0 } else { 0.0 };
        let (header, list, editor_rect, footer) = list_frame(ui, body, &summary, editor);
        column_header(ui, header, "Caption", "In");
        self.caption_display_controls(ui, header);
        let jump = ui.data_mut(|data| data.remove_temp::<i32>(egui::Id::new("caption-scroll-to")));
        let mut rows = ui.new_child(egui::UiBuilder::new().max_rect(list));
        egui::ScrollArea::vertical()
            .id_salt("project_panel_more-1")
            .auto_shrink(false)
            .show(&mut rows, |ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                if captions.row_count() == 0 {
                    let (rect, _) =
                        ui.allocate_exact_size(vec2(ui.available_width(), 160.0), Sense::hover());
                    let text = Rect::from_min_size(rect.min, vec2(rect.width(), 120.0));
                    empty_state(
                        ui,
                        text,
                        "No captions",
                        "Add one, import an SRT file, or transcribe.",
                    );
                    let button = Rect::from_center_size(
                        pos2(rect.center().x, text.bottom() + 8.0),
                        vec2(104.0, 28.0),
                    );
                    self.transcribe_button(ui, button);
                }
                for (index, caption) in captions.iter().enumerate() {
                    let index = i32::try_from(index).unwrap_or(-1);
                    let (rect, response) = list_row(ui, 28.0, selected == index);
                    #[cfg(test)]
                    self.probe.borrow_mut().caption_rows.push(rect);
                    text_elided(
                        ui.painter(),
                        rect.left() + 10.0,
                        rect.center().y,
                        &caption.text,
                        theme::font(12.0),
                        theme::TEXT,
                        rect.width() - 124.0,
                    );
                    ui.painter().text(
                        pos2(rect.right() - 10.0, rect.center().y),
                        Align2::RIGHT_CENTER,
                        caption.timecode.as_str(),
                        egui::FontId::monospace(11.0),
                        theme::TEXT_DIM,
                    );
                    if response.clicked() {
                        self.select_caption_row(index, &caption);
                    }
                    if jump == Some(index) {
                        response.scroll_to_me(Some(egui::Align::Center));
                    }
                    response.context_menu(|ui| {
                        let action = if ui.button("Split at Playhead").clicked() {
                            Some(self.runtime.split_caption_at_playhead(&self.ui, index))
                        } else if ui
                            .add_enabled(
                                usize::try_from(index + 1)
                                    .is_ok_and(|next| next < captions.row_count()),
                                egui::Button::new("Merge with Next"),
                            )
                            .clicked()
                        {
                            Some(self.runtime.merge_caption_with_next(&self.ui, index))
                        } else {
                            None
                        };
                        if let Some(result) = action {
                            if let Err(error) = result {
                                self.ui.set_feedback(error.into());
                            }
                            ui.close();
                        }
                    });
                }
            });
        if selected >= 0 {
            self.caption_editor(ui, editor_rect.shrink(6.0));
        }
        self.caption_footer(ui, footer, captions.row_count() > 0);
    }

    fn caption_display_controls(&self, ui: &mut Ui, header: Rect) {
        use prism_export::CaptionSize;

        let slot = |x, width| {
            Rect::from_min_size(
                pos2(header.left() + x, header.top()),
                vec2(width, header.height()),
            )
        };
        if Action::new("Show in Program")
            .active(self.ui.show_program_captions())
            .hint("Toggle caption visibility in the Program monitor")
            .quiet()
            .show_at(ui, &self.icons, slot(57.0, 112.0))
            .clicked()
        {
            self.ui
                .invoke_command_invoked("caption.toggle_program".into());
        }
        let button = Action::new("Style")
            .quiet()
            .hint("Caption style in Program and burn-in export")
            .show_at(ui, &self.icons, slot(172.0, 50.0));
        egui::Popup::menu(&button).show(|ui| {
            let mut background = self.ui.caption_style().background;
            if ui.checkbox(&mut background, "Text background").changed() {
                self.ui
                    .invoke_command_invoked("caption.toggle_background".into());
            }
            ui.separator();
            for (size, label, command) in [
                (CaptionSize::Small, "Small", "caption.size_small"),
                (CaptionSize::Standard, "Standard", "caption.size_standard"),
                (CaptionSize::Large, "Large", "caption.size_large"),
            ] {
                if ui
                    .selectable_label(self.ui.caption_size() == size, label)
                    .clicked()
                {
                    self.ui.invoke_command_invoked(command.into());
                    ui.close();
                }
            }
            ui.separator();
            for (alignment, label, command) in [
                (0, "Align Left", "caption.align_left"),
                (1, "Align Center", "caption.align_center"),
                (2, "Align Right", "caption.align_right"),
            ] {
                if ui
                    .selectable_label(self.ui.caption_alignment() == alignment, label)
                    .clicked()
                {
                    self.ui.invoke_command_invoked(command.into());
                    ui.close();
                }
            }
        });
    }

    fn select_caption_row(&self, index: i32, caption: &crate::native_ui::CaptionItem) {
        self.ui.set_selected_caption(index);
        self.ui.set_caption_text(caption.editor_text.clone());
        self.ui.set_caption_start(caption.start.clone());
        self.ui.set_caption_duration(caption.duration.clone());
        if let Ok(start) = crate::native_ui::parse_timing(caption.start.as_str()) {
            self.runtime.stop_playback(&self.ui);
            self.runtime.seek_time(&self.ui, start);
        }
    }

    fn caption_footer(&self, ui: &mut Ui, footer: Rect, has_captions: bool) {
        let enabled = self.ui.get_has_project();
        let mut right = footer.right() - 4.0;
        for (width, label, command, on) in [
            (96.0, "Export SRT…", "caption.export_srt", has_captions),
            (96.0, "Import…", "caption.import_captions", enabled),
            (52.0, "Add", "caption.add", enabled),
        ] {
            right -= width;
            let slot = Rect::from_min_size(pos2(right, footer.top() + 2.0), vec2(width, 28.0));
            right -= 4.0;
            if Action::new(label)
                .enabled(on)
                .show_at(ui, &self.icons, slot)
                .clicked()
            {
                self.ui.invoke_command_invoked(command.into());
            }
        }
    }

    fn caption_editor(&self, ui: &mut Ui, rect: Rect) {
        let mut ui = ui.new_child(egui::UiBuilder::new().max_rect(rect));
        ui.spacing_mut().item_spacing = vec2(4.0, 4.0);
        let width = rect.width();
        let mut apply = false;
        let mut text = self.ui.get_caption_text().to_string();
        let caption = self.ui.get_selected_caption();
        let edit = egui::ScrollArea::vertical()
            .id_salt(("caption-text-scroll", caption))
            .max_height(52.0)
            .show(&mut ui, |ui| {
                ui.add(
                    egui::TextEdit::multiline(&mut text)
                        .id_salt(("caption-text", caption))
                        .desired_width(width)
                        .desired_rows(2)
                        .hint_text("Caption text"),
                )
            })
            .inner;
        #[cfg(test)]
        {
            self.probe.borrow_mut().caption_text_editor = Some(edit.rect);
        }
        if edit.changed() {
            self.ui.set_caption_text(text.into());
        }
        ui.horizontal(|ui| {
            let half = (width - 70.0) / 2.0;
            ui.label(
                egui::RichText::new("In")
                    .font(theme::font(11.0))
                    .color(theme::TEXT_DIM),
            );
            let edit = plain_field(
                ui,
                "caption-start",
                &self.ui.get_caption_start(),
                half,
                "Seconds",
            );
            if let Some(text) = edit.text {
                self.ui.set_caption_start(text.into());
            }
            apply |= edit.accepted;
            ui.label(
                egui::RichText::new("Length")
                    .font(theme::font(11.0))
                    .color(theme::TEXT_DIM),
            );
            let edit = plain_field(
                ui,
                "caption-duration",
                &self.ui.get_caption_duration(),
                half,
                "Seconds",
            );
            if let Some(text) = edit.text {
                self.ui.set_caption_duration(text.into());
            }
            apply |= edit.accepted;
        });
        ui.horizontal(|ui| {
            let button = Action::new("Apply")
                .primary()
                .height(26.0)
                .show(ui, &self.icons);
            #[cfg(test)]
            {
                self.probe.borrow_mut().caption_apply = Some(button.rect);
            }
            if button.clicked() {
                apply = true;
            }
            if Action::new("Delete")
                .height(26.0)
                .show(ui, &self.icons)
                .clicked()
            {
                self.ui.invoke_command_invoked("caption.delete".into());
            }
            self.caption_navigation(ui);
        });
        if apply {
            self.ui.invoke_command_invoked("caption.apply".into());
        }
    }

    fn caption_navigation(&self, ui: &mut Ui) {
        let selected = self.ui.get_selected_caption();
        let captions = self.ui.get_captions();
        for (label, delta) in [("Previous", -1), ("Next", 1)] {
            let index = selected.saturating_add(delta);
            let caption = usize::try_from(index)
                .ok()
                .and_then(|index| captions.row_data(index));
            let button = Action::new(label)
                .quiet()
                .height(26.0)
                .enabled(caption.is_some())
                .hint(format!("{label} caption"))
                .show(ui, &self.icons);
            #[cfg(test)]
            if delta < 0 {
                self.probe.borrow_mut().caption_previous = Some(button.rect);
            }
            if button.clicked()
                && let Some(caption) = caption
            {
                self.select_caption_row(index, &caption);
                ui.data_mut(|data| data.insert_temp(egui::Id::new("caption-scroll-to"), index));
            }
        }
    }

    /// The Effects browser: search, then double-click or Apply to add an
    /// effect to selected clips of the matching track kind.
    pub(super) fn effects_browser(&self, ui: &mut Ui, body: Rect) {
        let bar = Rect::from_min_size(body.min, vec2(body.width(), 40.0));
        let title = Rect::from_min_size(pos2(body.left(), bar.bottom()), vec2(body.width(), 22.0));
        let footer = Rect::from_min_max(pos2(body.left(), body.bottom() - 32.0), body.max);
        let list = Rect::from_min_max(
            pos2(body.left(), title.bottom()),
            pos2(body.right(), footer.top() - 1.0),
        );
        let category = self.effect_category(ui, title);
        let mut query = self.ui.get_effect_query().to_string();
        let mut search = ui.new_child(egui::UiBuilder::new().max_rect(bar.shrink(6.0)));
        field(
            &mut search,
            &self.icons,
            &mut query,
            if category == EffectCategory::Presets {
                "Search presets"
            } else {
                "Search effects and transitions"
            },
            true,
            bar.width() - 12.0,
        );
        if query != self.ui.get_effect_query().as_str() {
            self.ui.set_effect_query(query.clone().into());
            self.ui.set_selected_effect(-1);
            self.ui.invoke_effect_search(query.as_str().into());
        }
        if category == EffectCategory::Presets {
            self.effect_preset_buttons(ui, list, &query);
            return;
        }
        if category == EffectCategory::Transitions {
            self.transition_catalog(ui, list, &query);
            return;
        }
        self.effect_catalog_rows(ui, list, category);
        let painter = ui.painter().clone();
        let selected = self.ui.get_selected_effect();
        painter.hline(
            body.x_range(),
            footer.top() - 0.5,
            Stroke::new(1.0, theme::DIVIDER),
        );
        let apply = Rect::from_min_size(
            pos2(footer.right() - 66.0, footer.top() + 2.0),
            vec2(64.0, 28.0),
        );
        if Action::new("Apply")
            .primary()
            .enabled(self.ui.get_has_project() && category.includes(selected))
            .show_at(ui, &self.icons, apply)
            .clicked()
        {
            self.ui
                .invoke_command_invoked(format!("effect.apply.{selected}").into());
        }
    }

    fn effect_category(&self, ui: &mut Ui, rect: Rect) -> EffectCategory {
        let id = ui.id().with("effect-category");
        let mut category = ui
            .data(|data| data.get_temp::<EffectCategory>(id))
            .unwrap_or_default();
        ui.painter().rect_filled(rect, 0.0, theme::RAISED);
        ui.scope_builder(
            egui::UiBuilder::new()
                .max_rect(rect.shrink2(vec2(6.0, 0.0)))
                .layout(egui::Layout::left_to_right(egui::Align::Center)),
            |ui| {
                let compact = rect.width() < 310.0;
                for (label, short, kind) in [
                    ("Video Effects", "Video", EffectCategory::Video),
                    ("Audio Effects", "Audio", EffectCategory::Audio),
                    ("Transitions", "Transitions", EffectCategory::Transitions),
                    ("Presets", "Presets", EffectCategory::Presets),
                ] {
                    let tab = ui
                        .selectable_label(kind == category, if compact { short } else { label })
                        .on_hover_text(label);
                    #[cfg(test)]
                    match kind {
                        EffectCategory::Video => {}
                        EffectCategory::Audio => {
                            self.probe.borrow_mut().audio_effects_tab = Some(tab.rect);
                        }
                        EffectCategory::Transitions => {
                            self.probe.borrow_mut().video_transitions_tab = Some(tab.rect);
                        }
                        EffectCategory::Presets => {
                            self.probe.borrow_mut().effect_presets_tab = Some(tab.rect);
                        }
                    }
                    if tab.clicked() && kind != category {
                        self.ui.set_selected_effect(-1);
                        category = kind;
                        ui.data_mut(|data| data.insert_temp(id, kind));
                    }
                }
            },
        );
        category
    }

    fn transition_catalog(&self, ui: &mut Ui, list: Rect, query: &str) {
        let mut rows = ui.new_child(egui::UiBuilder::new().max_rect(list.shrink(8.0)));
        let video = effect_search_matches(query, "Video Transitions", "Cross Dissolve", "");
        let fade_in = effect_search_matches(query, "Audio Transitions", "Fade In", "");
        let fade_out = effect_search_matches(query, "Audio Transitions", "Fade Out", "");
        if !(video || fade_in || fade_out) {
            empty_state(
                &rows,
                list,
                "No matching transitions",
                "Try another search.",
            );
            return;
        }
        egui::ScrollArea::vertical()
            .id_salt("transitions")
            .show(&mut rows, |ui| {
                if video {
                    ui.label("Video Transitions");
                    self.cross_dissolve(ui);
                }
                if fade_in || fade_out {
                    ui.label("Audio Transitions");
                    if fade_in {
                        self.audio_fade_row(ui, false);
                    }
                    if fade_out {
                        self.audio_fade_row(ui, true);
                    }
                }
            });
    }

    fn audio_fade_row(&self, ui: &mut Ui, out: bool) {
        let label = if out { "Fade Out" } else { "Fade In" };
        let suffix = if out { "out" } else { "in" };
        let selected = self.ui.get_selected_is_audio();
        let has_fade = usize::try_from(self.ui.get_selected_clip_index())
            .ok()
            .and_then(|index| self.ui.get_timeline_clips().row_data(index))
            .is_some_and(|clip| clip.audio && clip.fade_ratios[usize::from(out)] > 0.0);
        ui.horizontal(|ui| {
            if Action::new(label)
                .enabled(selected)
                .hint("Apply a half-second fade, shortened to fit the clip")
                .show(ui, &self.icons)
                .clicked()
            {
                self.ui
                    .invoke_command_invoked(format!("timeline.audio_fade_{suffix}").into());
            }
            if Action::new("Remove")
                .enabled(selected && has_fade)
                .hint(format!("Remove {label}"))
                .show(ui, &self.icons)
                .clicked()
            {
                self.ui
                    .invoke_command_invoked(format!("timeline.remove_audio_fade_{suffix}").into());
            }
        });
    }

    fn cross_dissolve(&self, rows: &mut Ui) {
        rows.label("Cross Dissolve");
        let applied = self.ui.get_selected_has_transition();
        let eligible = self.ui.get_has_project() && self.ui.get_selected_has_next();
        let apply = Action::new(if applied {
            "Remove from Cut"
        } else {
            "Apply to Cut"
        })
        .enabled(eligible)
        .hint("Select the outgoing video clip at a cut")
        .show(rows, &self.icons);
        #[cfg(test)]
        {
            self.probe.borrow_mut().dissolve_apply = Some(apply.rect);
        }
        if apply.clicked() {
            self.ui
                .invoke_command_invoked("timeline.toggle_dissolve".into());
        }
    }

    fn effect_preset_buttons(&self, ui: &mut Ui, list: Rect, query: &str) {
        let mut rows = ui.new_child(egui::UiBuilder::new().max_rect(list.shrink(8.0)));
        for preset in BUILT_IN_PRESETS {
            if !effect_search_matches(query, "Presets", preset.name, preset.detail) {
                continue;
            }
            let row = rows
                .add(egui::Button::new(preset.name).sense(Sense::click_and_drag()))
                .on_hover_text(format!(
                    "{}. Click to apply or drag onto a matching clip.",
                    preset.detail
                ));
            row.dnd_set_drag_payload(EffectDrag::Preset(preset));
            #[cfg(test)]
            if !preset.is_audio() {
                self.probe.borrow_mut().video_preset_row = Some(row.rect);
            }
            if row.clicked() {
                self.ui
                    .invoke_command_invoked(format!("effect.preset.builtin.{}", preset.id).into());
            }
        }
        self.own_preset_rows(&mut rows, query);
        rows.separator();
        let apply = Action::new("Apply Preset…")
            .primary()
            .hint("Add effects from a preset file to the selected clips of the matching kind")
            .enabled(self.ui.get_has_project())
            .show(&mut rows, &self.icons);
        if apply.clicked() {
            self.ui.invoke_command_invoked("effect.preset.open".into());
        }
        let save = Action::new("Save Preset…")
            .hint("Save the selected clip’s effect stack to a preset file")
            .enabled(self.ui.get_clip_effects().row_count() > 0)
            .show(&mut rows, &self.icons);
        if save.clicked() {
            self.ui.invoke_command_invoked("effect.preset.save".into());
        }
        #[cfg(test)]
        {
            self.probe.borrow_mut().effect_preset_apply = Some(apply.rect);
        }
    }

    /// Your own presets (files you saved or applied), newest first.
    fn own_preset_rows(&self, rows: &mut Ui, query: &str) {
        let presets = self.ui.own_presets();
        let shown: Vec<_> = presets
            .iter()
            .enumerate()
            .filter(|(_, preset)| {
                effect_search_matches(query, "Presets", &preset.name, &preset.path)
            })
            .collect();
        if shown.is_empty() {
            return;
        }
        rows.label(
            egui::RichText::new("Your presets")
                .font(theme::font(11.0))
                .color(theme::TEXT_DIM),
        );
        for (index, preset) in shown {
            let kind = if preset.audio { "Audio" } else { "Video" };
            let row = rows
                .add(egui::Button::new(preset.name.as_str()).sense(Sense::click_and_drag()))
                .on_hover_text(format!(
                    "{kind} · {}. Click to apply or drag onto a matching clip.",
                    preset.path
                ));
            row.dnd_set_drag_payload(EffectDrag::Own {
                index,
                audio: preset.audio,
            });
            #[cfg(test)]
            {
                self.probe.borrow_mut().own_preset_row = Some(row.rect);
            }
            if row.clicked() {
                self.ui
                    .invoke_command_invoked(format!("effect.preset.own.{index}").into());
            }
            row.context_menu(|menu| {
                if menu.button("Remove from list").clicked() {
                    self.ui
                        .invoke_command_invoked(format!("effect.preset.forget.{index}").into());
                }
            });
        }
    }

    fn effect_catalog_rows(&self, ui: &mut Ui, list: Rect, category: EffectCategory) {
        let catalog = self.ui.get_effect_catalog();
        let mut visible = catalog
            .iter()
            .filter(|item| category.includes(item.index))
            .peekable();
        let selected = self.ui.get_selected_effect();
        let mut rows = ui.new_child(egui::UiBuilder::new().max_rect(list));
        egui::ScrollArea::vertical()
            .id_salt("project_panel_more-2")
            .auto_shrink(false)
            .show(&mut rows, |ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                if visible.peek().is_none() {
                    let (rect, _) =
                        ui.allocate_exact_size(vec2(ui.available_width(), 120.0), Sense::hover());
                    empty_state(
                        ui,
                        rect,
                        "No matching effects",
                        "Try another word, or clear the search.",
                    );
                }
                for item in visible {
                    let (rect, response) =
                        list_row_sensing(ui, 40.0, selected == item.index, Sense::click_and_drag());
                    response.dnd_set_drag_payload(EffectDrag::Effect(item.index));
                    let painter = ui.painter();
                    painter.text(
                        rect.min + vec2(10.0, 4.0),
                        Align2::LEFT_TOP,
                        "fx",
                        egui::FontId::proportional(11.0),
                        theme::TEXT_DIM,
                    );
                    text_elided(
                        painter,
                        rect.left() + 30.0,
                        rect.top() + 12.0,
                        &item.name,
                        theme::font(12.0),
                        theme::TEXT,
                        rect.width() - 40.0,
                    );
                    text_elided(
                        painter,
                        rect.left() + 30.0,
                        rect.top() + 28.0,
                        &item.detail,
                        theme::font(10.0),
                        theme::TEXT_FAINT,
                        rect.width() - 40.0,
                    );
                    if response.clicked() {
                        self.ui.set_selected_effect(item.index);
                    }
                    if response.double_clicked() {
                        self.ui.set_selected_effect(item.index);
                        self.ui
                            .invoke_command_invoked(format!("effect.apply.{}", item.index).into());
                    }
                }
            });
    }

    /// The selected media's file, video and audio details.
    pub(super) fn metadata_panel(&self, ui: &mut Ui, body: Rect) {
        let rows = self.ui.get_metadata_rows();
        if rows.row_count() == 0 {
            empty_state(
                ui,
                Rect::from_min_size(body.min, vec2(body.width(), 120.0)),
                "No media selected",
                "Select media in the Project panel to see its details.",
            );
            return;
        }
        let set_id = ui.id().with("metadata-set");
        let mut selected_set = ui
            .data(|data| data.get_temp::<String>(set_id))
            .unwrap_or_else(|| "All".to_owned());
        let mut controls = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(Rect::from_min_size(body.min, vec2(body.width(), 30.0))),
        );
        controls.horizontal(|ui| {
            for label in ["All", "Camera", "XMP", "Logging"] {
                if ui.selectable_label(selected_set == label, label).clicked() {
                    selected_set = label.to_owned();
                }
            }
        });
        ui.data_mut(|data| data.insert_temp(set_id, selected_set.clone()));
        let content = Rect::from_min_max(pos2(body.left(), body.top() + 30.0), body.max);
        let mut ui = ui.new_child(egui::UiBuilder::new().max_rect(content.shrink(10.0)));
        egui::ScrollArea::vertical()
            .id_salt("metadata")
            .auto_shrink(false)
            .show(&mut ui, |ui| {
                ui.spacing_mut().item_spacing.y = 2.0;
                if selected_set == "All" || selected_set == "Logging" {
                    self.media_log_editor(ui);
                }
                let mut section = String::new();
                for row in rows.iter() {
                    if row.heading {
                        section = row.label.to_string();
                        if selected_set != "All"
                            && selected_set != "Logging"
                            && section != selected_set
                        {
                            continue;
                        }
                        ui.add_space(6.0);
                        ui.label(
                            egui::RichText::new(row.label.as_str())
                                .font(theme::bold(12.0))
                                .color(theme::TEXT_STRONG),
                        );
                        continue;
                    }
                    if selected_set != "All" && selected_set != "Logging" && section != selected_set
                    {
                        continue;
                    }
                    ui.horizontal_top(|ui| {
                        let (label, _) = ui.allocate_exact_size(vec2(110.0, 18.0), Sense::hover());
                        ui.painter().text(
                            label.left_center(),
                            Align2::LEFT_CENTER,
                            row.label.as_str(),
                            theme::font(11.0),
                            theme::TEXT_DIM,
                        );
                        // Values wrap and can be selected and copied.
                        ui.add(
                            egui::Label::new(
                                egui::RichText::new(row.value.as_str())
                                    .font(theme::font(11.0))
                                    .color(theme::TEXT),
                            )
                            .wrap()
                            .selectable(true),
                        );
                    });
                }
            });
    }

    fn media_log_editor(&self, ui: &mut Ui) {
        let Ok(media_id) = self.runtime.selected_media_id(&self.ui) else {
            return;
        };
        let (project_id, saved, schema_fields) = {
            let project = self.runtime.project.borrow();
            let Some(project) = project.as_ref() else {
                return;
            };
            let fields = project
                .media_logs()
                .values()
                .flat_map(|log| log.custom_fields.keys().cloned())
                .collect::<std::collections::BTreeSet<_>>();
            (
                project.id,
                project.media_log(media_id).cloned().unwrap_or_default(),
                fields,
            )
        };
        let draft_id = ui.id().with("media-log");
        let mut draft = ui
            .data(|data| data.get_temp::<MediaLogDraft>(draft_id))
            .filter(|draft| {
                draft.project_id == project_id && draft.media_id == media_id && draft.saved == saved
            })
            .unwrap_or_else(|| MediaLogDraft {
                project_id,
                media_id,
                saved: saved.clone(),
                edited: saved,
            });
        for field in &schema_fields {
            draft.edited.custom_fields.entry(field.clone()).or_default();
        }
        ui.push_id((project_id, media_id), |ui| {
            ui.label(egui::RichText::new("Logging").font(theme::bold(12.0)));
            for (label, text) in [
                ("Description", &mut draft.edited.description),
                ("Scene", &mut draft.edited.scene),
                ("Take", &mut draft.edited.take),
                ("Notes", &mut draft.edited.notes),
            ] {
                let label_id = ui.label(label).id;
                let edit = if label == "Notes" {
                    egui::TextEdit::multiline(text).desired_rows(2)
                } else {
                    egui::TextEdit::singleline(text)
                };
                ui.add(edit.desired_width(ui.available_width()))
                    .labelled_by(label_id);
            }
            ui.add_space(4.0);
            ui.label(egui::RichText::new("Project custom schema").font(theme::bold(11.0)));
            ui.small("Fields created on one asset are available on every asset in this project.");
            let keys = draft
                .edited
                .custom_fields
                .keys()
                .cloned()
                .collect::<Vec<_>>();
            for key in keys {
                ui.horizontal(|ui| {
                    ui.label(&key);
                    if let Some(value) = draft.edited.custom_fields.get_mut(&key) {
                        ui.text_edit_singleline(value);
                    }
                    if ui
                        .small_button("×")
                        .on_hover_text("Remove metadata field")
                        .clicked()
                    {
                        draft.edited.custom_fields.remove(&key);
                    }
                });
            }
            let key_id = ui.id().with("custom-metadata-key");
            let mut new_key = ui
                .data(|data| data.get_temp::<String>(key_id))
                .unwrap_or_default();
            ui.horizontal(|ui| {
                ui.add(
                    egui::TextEdit::singleline(&mut new_key)
                        .hint_text("Schema field, for example client:shot"),
                );
                if ui.small_button("Add field").clicked() && !new_key.trim().is_empty() {
                    draft
                        .edited
                        .custom_fields
                        .entry(new_key.trim().to_owned())
                        .or_default();
                    new_key.clear();
                }
            });
            ui.data_mut(|data| data.insert_temp(key_id, new_key));
            let dirty = draft.edited != draft.saved;
            ui.horizontal(|ui| {
                if Action::new("Apply")
                    .primary()
                    .enabled(dirty)
                    .show(ui, &self.icons)
                    .clicked()
                {
                    let command = prism_commands::Command::SetMediaLog {
                        id: media_id,
                        log: draft.edited.clone(),
                    };
                    match self
                        .runtime
                        .commit(&self.ui, command, "Edit media metadata")
                    {
                        Ok(()) => draft.saved = draft.edited.clone(),
                        Err(error) => self.ui.set_feedback(error.into()),
                    }
                }
                if Action::new("Reset")
                    .quiet()
                    .enabled(dirty)
                    .show(ui, &self.icons)
                    .clicked()
                {
                    draft.edited = draft.saved.clone();
                }
            });
        });
        ui.data_mut(|data| data.insert_temp(draft_id, draft));
        ui.separator();
    }

    /// Progress: autosave, codecs, thumbnails, proxies, cache and exports.
    pub(super) fn jobs(&self, ui: &mut Ui, body: Rect) {
        let mut ui = ui.new_child(egui::UiBuilder::new().max_rect(body.shrink(10.0)));
        egui::ScrollArea::vertical()
            .id_salt("project_panel_more-3")
            .auto_shrink(false)
            .show(&mut ui, |ui| {
                ui.spacing_mut().item_spacing.y = 6.0;
                let autosave = self.ui.get_autosave_status();
                let available = autosave.as_str() != "UNAVAILABLE";
                wrapped(
                    ui,
                    &format!("Autosave: {autosave}"),
                    12.0,
                    if autosave.as_str() == "FAILED" {
                        theme::ERROR
                    } else {
                        theme::TEXT
                    },
                );
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    let on = self.ui.get_autosave_enabled();
                    if Action::new(if on { "Autosave On" } else { "Autosave Off" })
                        .active(on)
                        .enabled(available)
                        .show(ui, &self.icons)
                        .clicked()
                    {
                        self.ui.invoke_command_invoked("autosave.toggle".into());
                    }
                    if Action::new(&format!("Keep {}", self.ui.get_autosave_retention()))
                        .enabled(available)
                        .show(ui, &self.icons)
                        .clicked()
                    {
                        self.ui.invoke_command_invoked("autosave.retention".into());
                    }
                });
                ui.separator();
                let codecs = self.ui.get_codec_status();
                wrapped(
                    ui,
                    &format!("Codecs: {codecs}"),
                    12.0,
                    if codecs.as_str() == "READY" {
                        theme::TEXT
                    } else {
                        theme::ERROR
                    },
                );
                wrapped(ui, &self.ui.get_codec_detail(), 11.0, theme::TEXT_DIM);
                let thumbnails = self.ui.get_media_task_status();
                wrapped(
                    ui,
                    &format!("Thumbnails: {thumbnails}"),
                    12.0,
                    if thumbnails.as_str() == "COMPLETE WITH ERRORS" {
                        theme::WARNING
                    } else {
                        theme::TEXT
                    },
                );
                let pending = self.ui.get_media_task_pending();
                let pending = if pending > 0 {
                    format!(" · {pending} pending")
                } else {
                    String::new()
                };
                wrapped(
                    ui,
                    &format!("{}{pending}", self.ui.get_media_task_detail()),
                    11.0,
                    theme::TEXT_DIM,
                );
                let generating = self.ui.get_proxy_generating();
                let proxy = if generating {
                    "GENERATING".to_owned()
                } else {
                    self.ui.get_proxy_status().to_string()
                };
                wrapped(
                    ui,
                    &format!("Proxy: {proxy}"),
                    12.0,
                    if generating {
                        theme::WARNING
                    } else {
                        theme::TEXT
                    },
                );
                self.cache_and_export(ui);
            });
    }

    fn cache_and_export(&self, ui: &mut Ui) {
        let cache = self.ui.get_cache_status();
        let cleaning = self.ui.get_cache_cleaning();
        let colour = if cache.as_str() == "FAILED" {
            theme::ERROR
        } else if cleaning {
            theme::WARNING
        } else {
            theme::TEXT
        };
        wrapped(ui, &format!("Cache: {cache}"), 12.0, colour);
        wrapped(ui, &self.ui.get_cache_detail(), 11.0, theme::TEXT_DIM);
        let label = if cleaning {
            "Cleaning Derived Cache…"
        } else {
            "Clean Derived Cache"
        };
        if Action::new(label)
            .enabled(!cleaning && cache.as_str() != "UNAVAILABLE")
            .show(ui, &self.icons)
            .clicked()
        {
            self.ui.invoke_command_invoked("cache.clean".into());
        }
        ui.separator();
        wrapped(
            ui,
            &format!("Export: {}", self.ui.get_export_status()),
            12.0,
            theme::TEXT,
        );
        wrapped(ui, &self.ui.get_export_output(), 11.0, theme::TEXT_DIM);
        let (bar, _) = ui.allocate_exact_size(vec2(ui.available_width(), 4.0), Sense::hover());
        ui.painter().rect_filled(bar, 0.0, theme::SUNKEN);
        #[allow(clippy::cast_precision_loss)]
        let done = self.ui.get_export_progress().clamp(0, 100) as f32 / 100.0;
        ui.painter().rect_filled(
            Rect::from_min_size(bar.min, vec2(bar.width() * done, 4.0)),
            0.0,
            theme::ACCENT,
        );
        let error = self.ui.get_export_error();
        if !error.is_empty() {
            wrapped(ui, &error, 11.0, theme::ERROR);
        }
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            if self.ui.get_export_can_cancel()
                && Action::new("Cancel Export").show(ui, &self.icons).clicked()
            {
                self.ui.invoke_command_invoked("export.cancel".into());
            }
            if self.ui.get_export_can_retry()
                && Action::new("Retry Export").show(ui, &self.icons).clicked()
            {
                self.ui.invoke_command_invoked("export.retry".into());
            }
            if Action::new("Export Settings")
                .show(ui, &self.icons)
                .clicked()
            {
                self.ui.set_active_workspace("EXPORT".into());
            }
        });
    }
}
