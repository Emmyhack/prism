//! Effect Controls' Title and Source sections.

use super::panels::ScrubBar;
use super::property_list::{Open, bind, buttons, note, row, section};
use super::widgets::Action;
use super::{Studio, theme};
use crate::i18n::{en, tr, tr_args, tr_with};
use crate::native_ui::toolkit::Model;
use egui::{Sense, Ui, vec2};
use prism_project::FontFamily;

impl Studio {
    pub(super) fn title_controls(&self, ui: &mut Ui) {
        let count = self.ui.get_title_count();
        let selected = self.ui.get_selected_title_index();
        let summary = if count == 0 {
            tr("No titles in this sequence. Press T to add one at the playhead.").into_owned()
        } else {
            tr_args(
                "Title {} of {}",
                &[&(selected + 1).to_string(), &count.to_string()],
            )
        };
        note(ui, &summary, 11.0, theme::text_dim());
        if count > 0 {
            match buttons(
                ui,
                &self.icons,
                28.0,
                &[
                    (en("Previous"), "", selected > 0, false),
                    (en("Next"), "", selected + 1 < count, false),
                ],
            ) {
                Some(0) => {
                    self.ui.set_selected_title_index(selected - 1);
                    self.ui
                        .invoke_command_invoked("timeline.select_title".into());
                }
                Some(_) => {
                    self.ui.set_selected_title_index(selected + 1);
                    self.ui
                        .invoke_command_invoked("timeline.select_title".into());
                }
                None => {}
            }
        }
        self.title_layers(ui);
        if selected < 0 {
            self.text_tools(ui);
            return;
        }
        if section(ui, &self.icons, "Text", &Open::Local(true), true, None).0 {
            self.title_text_editor(ui, selected);
            row(ui, "Font", |ui| {
                let shown = FontFamily::resolve(self.ui.get_title_font_family().as_str());
                if let Some(family) = font_menu(ui, "title-font", shown) {
                    self.ui.set_title_font_family(family.name().into());
                }
            });
            row(ui, "Size", |ui| {
                bind!(self, ui, get_title_font_size, set_title_font_size, true, "");
            });
            self.choice_row(
                ui,
                "Weight",
                &[en("Regular"), en("Bold")],
                &self.ui.get_title_font_weight(),
                |choice| self.ui.set_title_font_weight(choice.into()),
            );
            self.choice_row(
                ui,
                "Alignment",
                &[en("Left"), en("Center"), en("Right")],
                &self.ui.get_title_alignment(),
                |choice| self.ui.set_title_alignment(choice.into()),
            );
        }
        self.title_style_controls(ui);
        self.title_shape_controls(ui);
        self.title_animation_controls(ui);
        self.title_keyframe_controls(ui);
        self.title_appearance(ui);
        self.text_tools(ui);
    }

    fn title_text_editor(&self, ui: &mut Ui, index: i32) {
        let mut text = self.ui.get_title_text().to_string();
        let label = ui.label(tr("Source Text"));
        let edit = ui
            .add(
                egui::TextEdit::multiline(&mut text)
                    .id_salt(("title-text", index))
                    .desired_width(ui.available_width())
                    .desired_rows(2),
            )
            .labelled_by(label.id);
        #[cfg(test)]
        {
            self.probe.borrow_mut().title_text_editor = Some(edit.rect);
        }
        if edit.changed() {
            self.ui.set_title_text(text.into());
        }
    }

    /// Appearance and Time, then Apply and Delete.
    fn title_appearance(&self, ui: &mut Ui) {
        if section(
            ui,
            &self.icons,
            "Appearance",
            &Open::Local(true),
            true,
            None,
        )
        .0
        {
            row(ui, "Fill", |ui| {
                bind!(self, ui, get_title_fill, set_title_fill, true, "");
            });
            row(ui, "Stroke", |ui| {
                let on = self.ui.get_title_stroke_enabled();
                if self.toggle(ui, on) {
                    self.ui.set_title_stroke_enabled(!on);
                }
                if on {
                    bind!(
                        self,
                        ui,
                        get_title_stroke_color,
                        set_title_stroke_color,
                        true,
                        ""
                    );
                    bind!(
                        self,
                        ui,
                        get_title_stroke_width,
                        set_title_stroke_width,
                        true,
                        ""
                    );
                }
            });
            row(ui, "Background", |ui| {
                let on = self.ui.get_title_background_enabled();
                if self.toggle(ui, on) {
                    self.ui.set_title_background_enabled(!on);
                }
                if on {
                    bind!(
                        self,
                        ui,
                        get_title_background,
                        set_title_background,
                        true,
                        ""
                    );
                }
            });
            note(
                ui,
                "Colours as #RRGGBBAA. Sizes in output pixels.",
                10.0,
                theme::text_faint(),
            );
        }
        if section(ui, &self.icons, "Time", &Open::Local(true), false, None).0 {
            row(ui, "Start", |ui| {
                bind!(self, ui, get_title_start, set_title_start, true, "");
            });
            row(ui, "Duration", |ui| {
                bind!(self, ui, get_title_duration, set_title_duration, true, "");
            });
        }
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            if Action::new("Apply Title")
                .primary()
                .show(ui, &self.icons)
                .clicked()
            {
                self.ui
                    .invoke_command_invoked("timeline.apply_title".into());
            }
            if Action::new("Delete Title").show(ui, &self.icons).clicked() {
                self.ui
                    .invoke_command_invoked("timeline.delete_title".into());
            }
        });
    }

    /// An On/Off button; true when clicked.
    fn toggle(&self, ui: &mut Ui, on: bool) -> bool {
        Action::new(if on { "On" } else { "Off" })
            .quiet()
            .active(on)
            .size(54.0, 24.0)
            .show(ui, &self.icons)
            .clicked()
    }

    fn choice_row(
        &self,
        ui: &mut Ui,
        label: &str,
        choices: &[&str],
        current: &str,
        choose: impl Fn(&str),
    ) {
        row(ui, label, |ui| {
            for choice in choices {
                if Action::new(choice)
                    .quiet()
                    .active(current == *choice)
                    .height(24.0)
                    .show(ui, &self.icons)
                    .clicked()
                {
                    choose(choice);
                }
            }
        });
    }

    pub(super) fn source_controls(&self, ui: &mut Ui) {
        let ready = self.ui.get_source_ready();
        note(
            ui,
            &self.ui.get_source_file_status(),
            11.0,
            if ready {
                theme::SUCCESS
            } else {
                theme::WARNING
            },
        );
        if self.ui.get_selected_media_index() >= 0
            && !ready
            && Action::new("Relink Source…")
                .hint("Locate the original footage on your computer")
                .show(ui, &self.icons)
                .clicked()
        {
            self.ui.invoke_command_invoked("media.relink_source".into());
        }
        note(
            ui,
            &self.ui.get_source_preview_size(),
            11.0,
            theme::text_dim(),
        );
        if section(
            ui,
            &self.icons,
            "Source Range",
            &Open::Local(true),
            false,
            None,
        )
        .0
        {
            self.source_range(ui, ready);
        }
        let set = |open: bool| self.ui.set_media_tools_open(open);
        let open = Open::Bound(self.ui.get_media_tools_open(), &set);
        if section(ui, &self.icons, "Media and Proxies", &open, false, None).0
            && self.ui.get_selected_media_index() >= 0
        {
            self.media_and_proxies(ui);
        }
    }

    fn source_range(&self, ui: &mut Ui, ready: bool) {
        let width = ui.available_width();
        if !self.ui.get_selected_media().is_empty() {
            let (well, _) = ui.allocate_exact_size(vec2(width, 82.0), Sense::hover());
            ui.painter().rect_filled(well, 0.0, theme::WELL);
            if self.ui.get_has_source_frame() {
                self.textures.contain(ui, &self.ui.get_source_frame(), well);
            }
        }
        let (bar, _) = ui.allocate_exact_size(vec2(width, 16.0), Sense::hover());
        let markers: Vec<_> = self.ui.get_source_marker_ratios().iter().collect();
        let scrub = ScrubBar {
            position: self.ui.get_source_ratio(),
            range_in: self.ui.get_source_in_ratio(),
            range_out: self.ui.get_source_out_ratio(),
            available: ready,
            show_range: true,
            markers: &markers,
        };
        if let Some(ratio) = scrub.show(ui, bar, "inspector-source-scrub") {
            self.ui.invoke_source_seek(ratio);
        }
        ui.horizontal(|ui| {
            ui.label(
                egui::RichText::new(self.ui.get_source_timecode().as_str())
                    .font(egui::FontId::monospace(11.0))
                    .color(theme::ACCENT_TEXT),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                if Action::new("Mark Out")
                    .icon_only("mark-out")
                    .hint("Mark Out")
                    .quiet()
                    .enabled(ready)
                    .show(ui, &self.icons)
                    .clicked()
                {
                    self.ui.invoke_command_invoked("source.mark_out".into());
                }
                if Action::new("Mark In")
                    .icon_only("mark-in")
                    .hint("Mark In")
                    .quiet()
                    .enabled(ready)
                    .show(ui, &self.icons)
                    .clicked()
                {
                    self.ui.invoke_command_invoked("source.mark_in".into());
                }
            });
        });
        let range = tr_args(
            "In {}   Out {}   Duration {}",
            &[
                &self.ui.get_source_in_label(),
                &self.ui.get_source_out_label(),
                &self.ui.get_source_range_label(),
            ],
        );
        note(ui, &range, 11.0, theme::text_dim());
        match buttons(
            ui,
            &self.icons,
            28.0,
            &[
                (
                    en("Use Full Clip"),
                    en("Clear source In/Out marks"),
                    ready,
                    false,
                ),
                (
                    en("Insert"),
                    en("Insert at the playhead · Comma"),
                    ready,
                    false,
                ),
                (
                    en("Overwrite"),
                    en("Overwrite at the playhead · Period"),
                    ready,
                    false,
                ),
                (en("Append"), "", ready, false),
            ],
        ) {
            Some(0) => self.ui.invoke_command_invoked("source.clear_marks".into()),
            Some(1) => self.ui.invoke_command_invoked("source.insert".into()),
            Some(2) => self.ui.invoke_command_invoked("source.overwrite".into()),
            Some(_) => self.ui.invoke_command_invoked("source.append".into()),
            None => {}
        }
        note(
            ui,
            "Insert and Overwrite use the targeted tracks; Insert shifts later clips on unlocked tracks. Original media stays untouched.",
            10.0,
            theme::text_faint(),
        );
    }

    fn media_and_proxies(&self, ui: &mut Ui) {
        note(
            ui,
            &self.ui.get_selected_source_path(),
            11.0,
            theme::text_dim(),
        );
        if Action::new("Relink Source…")
            .show(ui, &self.icons)
            .clicked()
        {
            self.ui.invoke_command_invoked("media.relink_source".into());
        }
        let proxy = self.ui.get_selected_proxy();
        let proxy_text = if proxy.is_empty() {
            tr("none assigned").into_owned()
        } else {
            proxy.to_string()
        };
        note(
            ui,
            &tr_with("Proxy: {}", &proxy_text),
            11.0,
            theme::text_dim(),
        );
        let status = self.ui.get_proxy_status();
        let colour = match status.as_str() {
            "AVAILABLE" => theme::SUCCESS,
            "STALE" => theme::WARNING,
            _ => theme::text_dim(),
        };
        note(ui, &tr_with("Status: {}", &tr(&status)), 11.0, colour);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            if Action::new("Assign")
                .icon("link")
                .show(ui, &self.icons)
                .clicked()
            {
                self.ui.invoke_command_invoked("media.assign_proxy".into());
            }
            if Action::new("Clear")
                .icon("unlink")
                .enabled(!proxy.is_empty())
                .show(ui, &self.icons)
                .clicked()
            {
                self.ui.invoke_command_invoked("media.clear_proxy".into());
            }
        });
        let generating = self.ui.get_proxy_generating();
        let available = status.as_str() == "AVAILABLE";
        let (label, command) = if generating {
            (en("Cancel Proxy Generation"), "media.cancel_proxy")
        } else if proxy.is_empty() {
            (en("Generate 540p Proxy"), "media.generate_proxy")
        } else if available {
            (en("Proxy Is Current"), "media.regenerate_proxy")
        } else {
            (en("Regenerate Proxy"), "media.regenerate_proxy")
        };
        if Action::new(label)
            .enabled(generating || !available)
            .show(ui, &self.icons)
            .clicked()
        {
            self.ui.invoke_command_invoked(command.into());
        }
        let active = self.ui.get_proxy_active();
        if Action::new(if active {
            "Using Proxy"
        } else {
            "Using Original"
        })
        .active(active)
        .enabled(available)
        .show(ui, &self.icons)
        .clicked()
        {
            self.ui.invoke_command_invoked("media.toggle_proxy".into());
        }
    }
}

/// A dropdown of the packaged font families showing `shown`: the family
/// chosen, if any. (The caption Style popup lists them as buttons instead,
/// since a dropdown inside a popup would close it.)
fn font_menu(ui: &mut Ui, salt: &str, shown: FontFamily) -> Option<FontFamily> {
    let mut chosen = None;
    egui::ComboBox::from_id_salt(salt)
        .selected_text(shown.name())
        .width(ui.available_width().min(180.0))
        .show_ui(ui, |ui| {
            for family in FontFamily::ALL {
                if ui
                    .selectable_label(family == shown, family.name())
                    .clicked()
                    && family != shown
                {
                    chosen = Some(family);
                }
            }
        });
    chosen
}
