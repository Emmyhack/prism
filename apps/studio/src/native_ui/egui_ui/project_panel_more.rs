//! The Project group's Captions, Effects and Progress tabs.

use super::project_panel::{column_header, list_frame, list_row, list_row_sensing};
use super::property_list::plain_field;
use super::widgets::{Action, empty_state, field, text_elided};
use super::{Studio, theme};
use crate::i18n::{en, tr, tr_args, tr_with};
use crate::native_ui::effect_presets::{BUILT_IN_PRESETS, BuiltInPreset};
use crate::native_ui::effects_ui::effect_search_matches;
use crate::native_ui::toolkit::Model;
use crate::native_ui::transition_ui::transition_title;
use egui::{Align2, Color32, Rect, Sense, Stroke, Ui, pos2, vec2};
use prism_project::TransitionKind;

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

/// A status word ("READY", "SAVED R3") in the interface language.
pub(super) fn status(word: &str) -> String {
    match word.strip_prefix("SAVED R") {
        Some(revision) => tr_with("SAVED R{}", revision),
        None => tr(word).into_owned(),
    }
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
        // The footer's left holds the caption track menu, with the count.
        let editor = if selected >= 0 { 124.0 } else { 0.0 };
        let (header, list, editor_rect, footer) = list_frame(ui, body, "", editor);
        column_header(ui, header, &tr("Caption"), &tr("In"));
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
                    super::widgets::describe_row(&response, selected == index, &caption.text);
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
                        theme::text_dim(),
                    );
                    if response.clicked() {
                        self.select_caption_row(index, &caption);
                    }
                    if jump == Some(index) {
                        response.scroll_to_me(Some(egui::Align::Center));
                    }
                    response.context_menu(|ui| {
                        let action = if ui.button(tr("Split at Playhead")).clicked() {
                            Some(self.runtime.split_caption_at_playhead(&self.ui, index))
                        } else if ui
                            .add_enabled(
                                usize::try_from(index + 1)
                                    .is_ok_and(|next| next < captions.row_count()),
                                egui::Button::new(tr("Merge with Next")),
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
        self.caption_track_menu(ui, footer, captions.row_count());
    }

    /// The track menu's Also show items: a second track shown with the
    /// active one in Program and burn-in, or none.
    fn caption_track_shown_with_items(&self, ui: &mut Ui, names: &[String], active: usize) {
        let shown_with = self.ui.caption_track_shown_with();
        let mut items = Vec::new();
        if names.len() > 1 {
            ui.separator();
            ui.label(
                egui::RichText::new(tr("Also show"))
                    .font(theme::font(11.0))
                    .color(theme::text_dim()),
            );
            let none = ui.selectable_label(shown_with.is_none(), tr("No Second Track"));
            items.push((none, "caption.track_with_none".to_owned()));
            for (index, track) in names
                .iter()
                .enumerate()
                .filter(|(index, _)| *index != active)
            {
                let item = ui.selectable_label(shown_with == Some(index), track);
                items.push((item, format!("caption.track_with_{index}")));
            }
        }
        #[cfg(test)]
        {
            self.probe.borrow_mut().caption_track_with =
                items.iter().map(|(item, _)| item.rect).collect();
        }
        if let Some((_, command)) = items.into_iter().find(|(item, _)| item.clicked()) {
            self.ui.invoke_command_invoked(command.into());
            ui.close();
        }
    }

    /// The active track's language, chosen from a short list; embedded
    /// subtitle streams carry it.
    fn caption_track_language_menu(&self, ui: &mut Ui) {
        let current = self.ui.caption_track_language();
        let label = current.as_deref().map_or(en("None"), |code| {
            crate::native_ui::caption_tracks_ui::language_name(code)
        });
        let mut items = Vec::new();
        // Inter has no "⏵", egui's usual submenu arrow.
        let button = egui::Button::new(tr_with("Language: {}", &tr(label))).right_text("›");
        #[cfg_attr(not(test), allow(unused_variables))]
        let (menu, _) = egui::containers::menu::SubMenuButton::from_button(button).ui(ui, |ui| {
            items.push((
                ui.selectable_label(current.is_none(), tr("None")),
                "none".to_owned(),
            ));
            for (code, name) in crate::native_ui::caption_tracks_ui::CAPTION_LANGUAGES {
                let item = ui.selectable_label(current.as_deref() == Some(code), name);
                items.push((item, code.to_owned()));
            }
            ui.separator();
            if self.caption_language_code_field(ui) {
                ui.close();
            }
        });
        #[cfg(test)]
        {
            let mut probe = self.probe.borrow_mut();
            probe.caption_track_language = Some(menu.rect);
            probe.caption_track_languages = items.iter().map(|(item, _)| item.rect).collect();
        }
        if let Some((_, code)) = items.into_iter().find(|(item, _)| item.clicked()) {
            self.ui
                .invoke_command_invoked(format!("caption.track_language {code}").into());
            ui.close();
        }
    }

    /// A field for any ISO 639-2 code (`docs/QUESTIONS.md`, "Caption
    /// language codes"): it names the language as the code is typed, and
    /// Set or Enter sets a listed code on the active track. True once set.
    fn caption_language_code_field(&self, ui: &mut Ui) -> bool {
        let id = egui::Id::new("caption-language-code");
        let mut draft = ui
            .data_mut(|data| data.get_temp::<String>(id))
            .unwrap_or_default();
        let (field, set) = ui
            .horizontal(|ui| {
                let field = ui.add(
                    egui::TextEdit::singleline(&mut draft)
                        .desired_width(64.0)
                        .char_limit(3)
                        .hint_text(tr("Code")),
                );
                let code = draft.trim().to_lowercase();
                let known = prism_project::language_name(&code);
                let set = ui
                    .add_enabled(known.is_some(), egui::Button::new(tr("Set")))
                    .on_hover_text(tr("Set an ISO 639-2 code, such as yor for Yoruba"));
                (field, set)
            })
            .inner;
        let code = draft.trim().to_lowercase();
        let known = prism_project::language_name(&code);
        let hint = match known {
            Some(name) => name,
            None if code.is_empty() => en("Any ISO 639-2 code, such as yor"),
            None => en("Not an ISO 639-2 code"),
        };
        ui.label(
            egui::RichText::new(tr(hint))
                .font(theme::font(11.0))
                .color(theme::text_dim()),
        );
        ui.data_mut(|data| data.insert_temp(id, draft.clone()));
        #[cfg(test)]
        {
            let mut probe = self.probe.borrow_mut();
            probe.caption_language_code = Some(field.rect);
            probe.caption_language_set = Some(set.rect);
        }
        let entered = field.lost_focus() && ui.input(|input| input.key_pressed(egui::Key::Enter));
        if known.is_some() && (set.clicked() || entered) {
            ui.data_mut(|data| data.remove_temp::<String>(id));
            self.ui
                .invoke_command_invoked(format!("caption.track_language {code}").into());
            return true;
        }
        false
    }

    /// The track menu at the footer's left: the active track's name and
    /// caption count; choose, add, rename or delete tracks. The footer's
    /// buttons need about 260 points; the menu shrinks to fit beside them.
    fn caption_track_menu(&self, ui: &mut Ui, footer: Rect, count: usize) {
        let width = (footer.width() - 272.0).min(180.0);
        if width < 64.0 || !self.ui.get_has_project() {
            return;
        }
        let (names, active) = self.ui.caption_tracks();
        let name = names.get(active).cloned().unwrap_or_default();
        let label = format!("{name} · {count}");
        let slot = Rect::from_min_size(
            pos2(footer.left() + 4.0, footer.top() + 2.0),
            vec2(width, 28.0),
        );
        let button = Action::new(&label)
            .quiet()
            .hint(
                "Caption track: choose, add, rename or delete tracks, for example one per language",
            )
            .show_at(ui, &self.icons, slot);
        #[cfg(test)]
        {
            let mut probe = self.probe.borrow_mut();
            probe.caption_track = Some(button.rect);
            probe.caption_track_items.clear();
            probe.caption_track_actions.clear();
        }
        egui::Popup::menu(&button)
            .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
            .show(|ui| {
                for (index, track) in names.iter().enumerate() {
                    let item = ui.selectable_label(index == active, track);
                    #[cfg(test)]
                    self.probe.borrow_mut().caption_track_items.push(item.rect);
                    if item.clicked() {
                        self.ui
                            .invoke_command_invoked(format!("caption.track_select_{index}").into());
                        ui.close();
                    }
                }
                self.caption_track_shown_with_items(ui, &names, active);
                self.caption_track_language_menu(ui);
                ui.separator();
                let add = ui.button(tr("New Track"));
                let id = egui::Id::new(("caption-track-name", active, name.as_str()));
                let mut draft = ui
                    .data_mut(|data| data.get_temp::<String>(id))
                    .unwrap_or_else(|| name.clone());
                let (field, rename) = ui
                    .horizontal(|ui| {
                        let field = ui.add(
                            egui::TextEdit::singleline(&mut draft)
                                .desired_width(140.0)
                                .char_limit(prism_project::MAX_CAPTION_TRACK_NAME),
                        );
                        (field, ui.button(tr("Rename")))
                    })
                    .inner;
                ui.data_mut(|data| data.insert_temp(id, draft.clone()));
                let delete = ui.add_enabled(names.len() > 1, egui::Button::new(tr("Delete Track")));
                #[cfg(test)]
                self.probe.borrow_mut().caption_track_actions.extend([
                    ("new", add.rect),
                    ("name", field.rect),
                    ("rename", rename.rect),
                    ("delete", delete.rect),
                ]);
                let entered =
                    field.lost_focus() && ui.input(|input| input.key_pressed(egui::Key::Enter));
                let command = if add.clicked() {
                    Some("caption.track_add".to_owned())
                } else if rename.clicked() || entered {
                    Some(format!("caption.track_rename {}", draft.trim()))
                } else if delete.clicked() {
                    Some("caption.track_delete".to_owned())
                } else {
                    None
                };
                if let Some(command) = command {
                    ui.data_mut(|data| data.remove_temp::<String>(id));
                    self.ui.invoke_command_invoked(command.into());
                    ui.close();
                }
            });
    }

    fn caption_display_controls(&self, ui: &mut Ui, header: Rect) {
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
        #[cfg(test)]
        {
            self.probe.borrow_mut().caption_style = Some(button.rect);
        }
        egui::Popup::menu(&button)
            .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
            .show(|ui| self.caption_style_editor(ui));
        // Regrouping into short captions; hidden when the header is too
        // narrow to keep clear of the In column.
        if header.width() < 330.0 {
            return;
        }
        let words = Action::new("Words")
            .quiet()
            .hint("Regroup captions into one, two or three words each")
            .show_at(ui, &self.icons, slot(226.0, 56.0));
        #[cfg(test)]
        {
            self.probe.borrow_mut().caption_words = Some(words.rect);
        }
        egui::Popup::menu(&words).show(|ui| {
            for (label, command) in [
                (en("One Word Each"), "caption.words_1"),
                (en("Two Words Each"), "caption.words_2"),
                (en("Three Words Each"), "caption.words_3"),
            ] {
                let item = ui.button(tr(label));
                #[cfg(test)]
                {
                    self.probe.borrow_mut().caption_word_items.push(item.rect);
                }
                if item.clicked() {
                    self.ui.invoke_command_invoked(command.into());
                    ui.close();
                }
            }
        });
    }

    pub(super) fn select_caption_row(&self, index: i32, caption: &crate::native_ui::CaptionItem) {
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
            (96.0, en("Export…"), "caption.export", has_captions),
            (96.0, en("Import…"), "caption.import_captions", enabled),
            (52.0, en("Add"), "caption.add", enabled),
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
                        .hint_text(tr("Caption text")),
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
                egui::RichText::new(tr("In"))
                    .font(theme::font(11.0))
                    .color(theme::text_dim()),
            );
            let edit = plain_field(
                ui,
                "caption-start",
                &self.ui.get_caption_start(),
                half,
                &tr("Seconds"),
            );
            if let Some(text) = edit.text {
                self.ui.set_caption_start(text.into());
            }
            apply |= edit.accepted;
            ui.label(
                egui::RichText::new(tr("Duration"))
                    .font(theme::font(11.0))
                    .color(theme::text_dim()),
            );
            let edit = plain_field(
                ui,
                "caption-duration",
                &self.ui.get_caption_duration(),
                half,
                &tr("Seconds"),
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
        for (label, hint, delta) in [
            (en("Previous"), en("Previous caption"), -1),
            (en("Next"), en("Next caption"), 1),
        ] {
            let index = selected.saturating_add(delta);
            let caption = usize::try_from(index)
                .ok()
                .and_then(|index| captions.row_data(index));
            let button = Action::new(label)
                .quiet()
                .height(26.0)
                .enabled(caption.is_some())
                .hint(hint)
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
            Stroke::new(1.0, theme::divider()),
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
                    (en("Video Effects"), en("Video"), EffectCategory::Video),
                    (en("Audio Effects"), en("Audio"), EffectCategory::Audio),
                    (
                        en("Transitions"),
                        en("Transitions"),
                        EffectCategory::Transitions,
                    ),
                    (en("Presets"), en("Presets"), EffectCategory::Presets),
                ] {
                    let tab = ui
                        .selectable_label(kind == category, tr(if compact { short } else { label }))
                        .on_hover_text(tr(label));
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
        let video = TransitionKind::VIDEO
            .into_iter()
            .filter(|kind| {
                effect_search_matches(query, "Video Transitions", transition_title(*kind), "dip")
            })
            .collect::<Vec<_>>();
        let fade_in = effect_search_matches(query, "Audio Transitions", "Fade In", "");
        let fade_out = effect_search_matches(query, "Audio Transitions", "Fade Out", "");
        let crossfades = TransitionKind::AUDIO
            .into_iter()
            .filter(|kind| {
                effect_search_matches(
                    query,
                    "Audio Transitions",
                    transition_title(*kind),
                    "crossfade",
                )
            })
            .collect::<Vec<_>>();
        if video.is_empty() && !fade_in && !fade_out && crossfades.is_empty() {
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
                if !video.is_empty() {
                    ui.label(tr("Video Transitions"));
                    for kind in &video {
                        self.video_transition_row(ui, *kind);
                    }
                }
                if fade_in || fade_out || !crossfades.is_empty() {
                    ui.label(tr("Audio Transitions"));
                    if fade_in {
                        self.audio_fade_row(ui, false);
                    }
                    if fade_out {
                        self.audio_fade_row(ui, true);
                    }
                    for kind in &crossfades {
                        self.crossfade_row(ui, *kind);
                    }
                }
            });
    }

    fn audio_fade_row(&self, ui: &mut Ui, out: bool) {
        let (label, remove) = if out {
            (en("Fade Out"), en("Remove Fade Out"))
        } else {
            (en("Fade In"), en("Remove Fade In"))
        };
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
                .hint(remove)
                .show(ui, &self.icons)
                .clicked()
            {
                self.ui
                    .invoke_command_invoked(format!("timeline.remove_audio_fade_{suffix}").into());
            }
        });
    }

    /// A crossfade at the cut after the selected audio clip: applies it,
    /// replaces another crossfade there, or removes it when already applied.
    fn crossfade_row(&self, ui: &mut Ui, kind: TransitionKind) {
        let title = transition_title(kind);
        let eligible = self.ui.get_has_project()
            && self.ui.get_selected_is_audio()
            && self.ui.get_selected_has_next();
        let applied = eligible && self.ui.get_selected_transition().as_str() == kind.name();
        ui.horizontal(|ui| {
            ui.label(title);
            let apply = Action::new(if applied {
                "Remove from Cut"
            } else {
                "Apply to Cut"
            })
            .enabled(eligible)
            .hint("Select the outgoing audio clip at a cut")
            .show(ui, &self.icons);
            #[cfg(test)]
            {
                self.probe
                    .borrow_mut()
                    .crossfade_apply
                    .push((kind, apply.rect));
            }
            if apply.clicked() {
                self.ui
                    .invoke_command_invoked(format!("timeline.crossfade.{}", kind.name()).into());
            }
        });
    }

    /// A video transition at the cut after the selected video clip: applies
    /// it, replaces another transition there, or removes it when already
    /// applied (`docs/QUESTIONS.md`, "Dip transitions").
    fn video_transition_row(&self, ui: &mut Ui, kind: TransitionKind) {
        let eligible = self.ui.get_has_project()
            && self.ui.get_selected_has_next()
            && !self.ui.get_selected_is_audio();
        let applied = eligible && self.ui.get_selected_transition().as_str() == kind.name();
        ui.horizontal(|ui| {
            ui.label(transition_title(kind));
            let apply = Action::new(if applied {
                "Remove from Cut"
            } else {
                "Apply to Cut"
            })
            .enabled(eligible)
            .hint("Select the outgoing video clip at a cut")
            .show(ui, &self.icons);
            #[cfg(test)]
            {
                let mut probe = self.probe.borrow_mut();
                if kind == TransitionKind::Dissolve {
                    probe.dissolve_apply = Some(apply.rect);
                }
                probe.video_transition_apply.push((kind, apply.rect));
            }
            if apply.clicked() {
                self.ui
                    .invoke_command_invoked(format!("timeline.transition.{}", kind.name()).into());
            }
        });
    }

    fn effect_preset_buttons(&self, ui: &mut Ui, list: Rect, query: &str) {
        let mut rows = ui.new_child(egui::UiBuilder::new().max_rect(list.shrink(8.0)));
        for preset in BUILT_IN_PRESETS {
            if !effect_search_matches(query, "Presets", preset.name, preset.detail) {
                continue;
            }
            let row = rows
                .add(egui::Button::new(tr(preset.name)).sense(Sense::click_and_drag()))
                .on_hover_text(tr_with(
                    "{}. Click to apply or drag onto a matching clip.",
                    &tr(preset.detail),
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
            egui::RichText::new(tr("Your presets"))
                .font(theme::font(11.0))
                .color(theme::text_dim()),
        );
        for (index, preset) in shown {
            let kind = tr(if preset.audio { "Audio" } else { "Video" });
            let row = rows
                .add(egui::Button::new(preset.name.as_str()).sense(Sense::click_and_drag()))
                .on_hover_text(tr_args(
                    "{} · {}. Click to apply or drag onto a matching clip.",
                    &[&kind, &preset.path],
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
                if menu.button(tr("Remove from list")).clicked() {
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
                let mut plugins_heading = false;
                for item in visible {
                    let plugin = usize::try_from(item.index).is_ok_and(|index| {
                        index >= crate::native_ui::plugins_ui::PLUGIN_CATALOG_OFFSET
                    });
                    if plugin && !plugins_heading {
                        plugins_heading = true;
                        ui.add_space(6.0);
                        ui.label(
                            egui::RichText::new(tr("Plugins"))
                                .font(theme::bold(11.0))
                                .color(theme::text_dim()),
                        );
                        ui.add_space(2.0);
                    }
                    let (rect, response) =
                        list_row_sensing(ui, 40.0, selected == item.index, Sense::click_and_drag());
                    response.dnd_set_drag_payload(EffectDrag::Effect(item.index));
                    super::widgets::describe_row(
                        &response,
                        selected == item.index,
                        &tr(&item.name),
                    );
                    let painter = ui.painter();
                    painter.text(
                        rect.min + vec2(10.0, 4.0),
                        Align2::LEFT_TOP,
                        "fx",
                        egui::FontId::proportional(11.0),
                        theme::text_dim(),
                    );
                    text_elided(
                        painter,
                        rect.left() + 30.0,
                        rect.top() + 12.0,
                        &tr(&item.name),
                        theme::font(12.0),
                        theme::TEXT,
                        rect.width() - 40.0,
                    );
                    text_elided(
                        painter,
                        rect.left() + 30.0,
                        rect.top() + 28.0,
                        &tr(&item.detail),
                        theme::font(10.0),
                        theme::text_faint(),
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
                    &tr_with("Autosave: {}", &status(&autosave)),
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
                    if Action::new(&tr_with(
                        "Keep {}",
                        &self.ui.get_autosave_retention().to_string(),
                    ))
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
                    &tr_with("Codecs: {}", &status(&codecs)),
                    12.0,
                    if codecs.as_str() == "READY" {
                        theme::TEXT
                    } else {
                        theme::ERROR
                    },
                );
                wrapped(ui, &self.ui.get_codec_detail(), 11.0, theme::text_dim());
                let thumbnails = self.ui.get_media_task_status();
                wrapped(
                    ui,
                    &tr_with("Thumbnails: {}", &status(&thumbnails)),
                    12.0,
                    if thumbnails.as_str() == "COMPLETE WITH ERRORS" {
                        theme::WARNING
                    } else {
                        theme::TEXT
                    },
                );
                let pending = self.ui.get_media_task_pending();
                let pending = if pending > 0 {
                    tr_with(" · {} pending", &pending.to_string())
                } else {
                    String::new()
                };
                wrapped(
                    ui,
                    &format!("{}{pending}", self.ui.get_media_task_detail()),
                    11.0,
                    theme::text_dim(),
                );
                let generating = self.ui.get_proxy_generating();
                let proxy = if generating {
                    "GENERATING".to_owned()
                } else {
                    self.ui.get_proxy_status().to_string()
                };
                wrapped(
                    ui,
                    &tr_with("Proxy: {}", &status(&proxy)),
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
        wrapped(ui, &tr_with("Cache: {}", &status(&cache)), 12.0, colour);
        wrapped(ui, &self.ui.get_cache_detail(), 11.0, theme::text_dim());
        let label = if cleaning {
            en("Cleaning Derived Cache…")
        } else {
            en("Clean Derived Cache")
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
            &tr_with("Export: {}", &status(&self.ui.get_export_status())),
            12.0,
            theme::TEXT,
        );
        wrapped(ui, &self.ui.get_export_output(), 11.0, theme::text_dim());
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
