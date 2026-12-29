//! The Program monitor: the composed frame with safe margins and
//! the optional scope overlay, timecode and duration, the sequence scrub bar
//! with its In/Out range, and the transport.

use super::panels::ScrubBar;
use super::scope_view;
use super::widgets::Action;
use super::{Studio, theme};
use crate::i18n::{en, tr, tr_with};
use egui::{Align2, Color32, Rect, Sense, Stroke, StrokeKind, Ui, pos2, vec2};

impl Studio {
    /// Draws Program in `body`; returns the picture well above the times.
    pub(super) fn program_monitor(&self, ui: &mut Ui, body: Rect) -> Rect {
        let transport = Rect::from_min_max(pos2(body.left(), body.bottom() - 34.0), body.max);
        let bar = Rect::from_min_size(
            pos2(body.left(), transport.top() - 16.0),
            vec2(body.width(), 16.0),
        );
        let times = Rect::from_min_size(
            pos2(body.left(), bar.top() - 24.0),
            vec2(body.width(), 24.0),
        );
        let mut well = Rect::from_min_max(body.min, pos2(body.right(), times.top()));
        if !self.trim_active() {
            well = self.program_angle_grid(ui, well);
        }
        if self.trim_active() {
            self.program_trim(ui, well);
        } else {
            let picture = self.program_picture(ui, well);
            // While a path is drawn, the other mask controls stand aside.
            let editable = picture.filter(|_| !self.pen_drawing());
            self.program_mask_overlay(ui, well, editable);
            self.program_path_overlay(ui, well, editable);
            self.program_mask_track(ui, editable);
            self.program_pen(ui, well, picture);
            self.program_title_editor(ui, well);
        }
        let painter = ui.painter();
        painter.text(
            pos2(times.left() + 10.0, times.center().y),
            Align2::LEFT_CENTER,
            self.ui.get_timecode().as_str(),
            egui::FontId::monospace(13.0),
            theme::ACCENT_TEXT,
        );
        painter.text(
            pos2(times.right() - 10.0, times.center().y),
            Align2::RIGHT_CENTER,
            self.ui.get_duration_label().as_str(),
            egui::FontId::monospace(13.0),
            theme::TEXT,
        );
        let (marked_in, marked_out) = (
            self.ui.get_sequence_in_ratio(),
            self.ui.get_sequence_out_ratio(),
        );
        let has_clips = self.ui.get_clip_count() > 0;
        self.program_playback_controls(ui, times, has_clips);
        let scrub = ScrubBar {
            position: self.ui.get_playhead_ratio(),
            range_in: marked_in.max(0.0),
            range_out: if marked_out >= 0.0 { marked_out } else { 1.0 },
            available: has_clips,
            show_range: marked_in >= 0.0 || marked_out >= 0.0,
            markers: &[],
        };
        if let Some(ratio) = scrub.show(ui, bar, "program-scrub") {
            self.ui.set_focused_panel("program".into());
            self.ui.invoke_scrub(ratio);
        }
        self.program_transport(
            ui,
            transport,
            has_clips,
            marked_in >= 0.0 || marked_out >= 0.0,
        );
        well
    }

    /// Full, 1/2 or 1/4 playback resolution for the Program monitor.
    fn playback_resolution_menu(&self, ui: &mut Ui, resolution_rect: Rect) {
        use crate::native_ui::playback_resolution::PlaybackResolution;
        let current = self.ui.get_playback_resolution();
        let label = PlaybackResolution::CHOICES
            .into_iter()
            .find(|(value, _, _)| *value == current)
            .map_or(en("Full"), |(_, label, _)| label);
        ui.scope_builder(egui::UiBuilder::new().max_rect(resolution_rect), |ui| {
            egui::ComboBox::from_id_salt("program-playback-resolution")
                .width(resolution_rect.width())
                .selected_text(tr(label))
                .show_ui(ui, |ui| {
                    for (resolution, label, command) in PlaybackResolution::CHOICES {
                        if ui
                            .selectable_label(resolution == current, tr(label))
                            .clicked()
                        {
                            self.ui.invoke_command_invoked(command.into());
                        }
                    }
                })
                .response
                .on_hover_text(tr("Playback resolution"));
        });
    }

    fn program_playback_controls(&self, ui: &mut Ui, times: Rect, has_clips: bool) {
        let settings = Rect::from_center_size(times.center(), vec2(432.0, 22.0));
        let back_nudge = Rect::from_min_size(settings.min, vec2(28.0, settings.height()));
        let forward_nudge = Rect::from_min_size(
            pos2(back_nudge.right() + 2.0, settings.top()),
            back_nudge.size(),
        );
        for (rect, label, command) in [
            (back_nudge, "‹", "timeline.move_left"),
            (forward_nudge, "›", "timeline.move_right"),
        ] {
            ui.scope_builder(egui::UiBuilder::new().max_rect(rect), |ui| {
                if ui
                    .add(egui::Button::new(label).frame(false))
                    .on_hover_text(if command == "timeline.move_left" {
                        tr("Nudge selected clip one frame earlier")
                    } else {
                        tr("Nudge selected clip one frame later")
                    })
                    .clicked()
                {
                    self.ui.invoke_command_invoked(command.into());
                }
            });
        }
        let loop_button = Rect::from_min_size(
            pos2(forward_nudge.right() + 4.0, settings.top()),
            vec2(48.0, settings.height()),
        );
        if Action::new("Loop")
            .hint("Loop forward playback between sequence marks or repeat the whole sequence")
            .quiet()
            .active(self.ui.get_program_loop())
            .enabled(has_clips)
            .show_at(ui, &self.icons, loop_button)
            .clicked()
        {
            self.ui.invoke_command_invoked("playback.loop".into());
        }
        let gang_rect = Rect::from_min_size(
            pos2(loop_button.right() + 4.0, settings.top()),
            vec2(42.0, settings.height()),
        );
        if Action::new("Gang")
            .hint("Keep the Source monitor on the clip under Program's playhead")
            .quiet()
            .active(self.ui.get_program_ganged_source())
            .enabled(has_clips)
            .show_at(ui, &self.icons, gang_rect)
            .clicked()
        {
            self.ui
                .invoke_command_invoked("playback.gang_source".into());
        }
        let resolution_rect = Rect::from_min_size(
            pos2(gang_rect.right() + 4.0, settings.top()),
            vec2(52.0, settings.height()),
        );
        let zoom_rect = Rect::from_min_size(
            pos2(resolution_rect.right() + 8.0, settings.top()),
            vec2(60.0, settings.height()),
        );
        let compare_rect = Rect::from_min_size(
            pos2(zoom_rect.right() + 8.0, settings.top()),
            vec2(68.0, settings.height()),
        );
        let buttons_rect = Rect::from_min_max(
            pos2(compare_rect.right() + 4.0, settings.top()),
            settings.max,
        );
        self.program_button_editor(ui, buttons_rect);
        self.program_compare_button(ui, compare_rect);
        self.playback_resolution_menu(ui, resolution_rect);
        ui.scope_builder(egui::UiBuilder::new().max_rect(zoom_rect), |ui| {
            if Self::comparison_enabled(ui) {
                ui.add_enabled(false, egui::Button::new(tr("Fit")))
                    .on_disabled_hover_text(tr("Comparison fits both pictures"));
            } else {
                self.program_zoom_menu(ui, zoom_rect.width());
            }
        });
    }

    /// Draws the Program picture and its overlays; the picture's onscreen
    /// bounds, unless it is missing or split for a comparison.
    fn program_picture(&self, ui: &mut Ui, well: Rect) -> Option<Rect> {
        let painter = ui.painter().clone();
        painter.rect_filled(well, 0.0, theme::WELL);
        let (well, comparing) = self.program_comparison(ui, well);
        let picture = self.program_view(ui, well, comparing);
        if let Some(picture) = picture {
            self.program_split(ui, picture);
        }
        if picture.is_none() {
            painter.text(
                well.center(),
                Align2::CENTER_CENTER,
                self.ui.get_preview_status().as_str(),
                theme::font(11.0),
                theme::text_faint(),
            );
        }
        self.matte_label(&painter, picture.unwrap_or(well));
        if self.ui.get_show_safe_guides() {
            let bounds = picture.unwrap_or(well);
            let guide = Stroke::new(1.0, Color32::from_rgba_unmultiplied(0xbc, 0xb6, 0xd4, 0x80));
            for margin in [0.05, 0.1] {
                let inset = Rect::from_min_max(
                    pos2(
                        bounds.left() + bounds.width() * margin,
                        bounds.top() + bounds.height() * margin,
                    ),
                    pos2(
                        bounds.right() - bounds.width() * margin,
                        bounds.bottom() - bounds.height() * margin,
                    ),
                );
                painter
                    .with_clip_rect(well)
                    .rect_stroke(inset, 0.0, guide, StrokeKind::Inside);
            }
        }
        self.program_guides(ui, picture.unwrap_or(well));
        let dropped = self.ui.get_dropped_video_frames();
        if self.ui.get_playing() || dropped > 0 {
            painter.text(
                well.left_top() + vec2(8.0, 8.0),
                egui::Align2::LEFT_TOP,
                tr_with("Dropped frames: {}", &dropped.to_string()),
                theme::font(9.0),
                if dropped == 0 {
                    theme::text_dim()
                } else {
                    theme::ERROR
                },
            );
        }
        let measured = if self.ui.get_show_monitor_scope() && picture.is_some() {
            self.program_scopes(ui.ctx())
        } else {
            None
        };
        if let Some(measured) = measured {
            let overlay = Rect::from_min_size(
                pos2(well.right() - 150.0, well.bottom() - 74.0),
                vec2(142.0, 66.0),
            );
            painter.rect_filled(overlay, 2.0, Color32::from_black_alpha(0xcc));
            painter.rect_stroke(
                overlay,
                2.0,
                Stroke::new(1.0, theme::border()),
                StrokeKind::Inside,
            );
            let mode = self.ui.get_program_scope_mode();
            let name = match mode {
                0 => en("Histogram"),
                1 => en("Waveform"),
                2 => en("Vectorscope"),
                _ => en("RGB parade"),
            };
            painter.text(
                overlay.min + vec2(5.0, 3.0),
                Align2::LEFT_TOP,
                tr_with("{} · click to change", &tr(name)),
                theme::font(8.0),
                theme::text_dim(),
            );
            scope_view::draw(
                &painter,
                Rect::from_min_max(overlay.min + vec2(5.0, 14.0), overlay.max - vec2(5.0, 5.0)),
                mode,
                &measured,
                self.ui.get_scope_units(),
                false,
                scope_view::BACKGROUND,
            );
            if ui
                .interact(overlay, ui.id().with("scope-overlay"), Sense::click())
                .clicked()
            {
                self.ui.set_program_scope_mode((mode + 1) % 4);
            }
        }
        picture.filter(|_| !comparing)
    }

    /// With Show Matte on, says what the picture shows.
    fn matte_label(&self, painter: &egui::Painter, bounds: Rect) {
        if !self.ui.get_show_matte() {
            return;
        }
        painter.text(
            bounds.left_top() + vec2(8.0, 6.0),
            Align2::LEFT_TOP,
            if self.ui.get_playing() {
                tr("Matte shows when paused")
            } else {
                tr("Matte: white is opaque")
            },
            theme::font(11.0),
            theme::ACCENT,
        );
    }

    fn program_transport(&self, ui: &mut Ui, rect: Rect, has_clips: bool, marked: bool) {
        let playing = self.ui.get_playing();
        let layout = self.ui.get_program_buttons();
        let buttons = crate::native_ui::program_toolbar::slots(playing, layout.as_deref());
        let total: f32 = buttons
            .iter()
            .map(|button| button.map_or(10.0, |button| button.0 + 2.0))
            .sum::<f32>()
            - 2.0;
        let mut x = rect.center().x - total / 2.0;
        for button in buttons {
            let Some((width, label, icon, hint, command)) = button else {
                x += 10.0;
                continue;
            };
            let slot = Rect::from_min_size(pos2(x, rect.top() + 3.0), vec2(width, 28.0));
            x += width + 2.0;
            let safe = command == "view.safe_margins";
            let enabled = match command {
                "sequence.lift" | "sequence.extract" => marked,
                _ => safe || has_clips,
            };
            let active = (label == "Stop" && playing) || (safe && self.ui.get_show_safe_guides());
            if Action::new(label)
                .icon_only(icon)
                .hint(hint)
                .quiet()
                .active(active)
                .enabled(enabled)
                .show_at(ui, &self.icons, slot)
                .clicked()
            {
                if safe {
                    self.ui
                        .set_show_safe_guides(!self.ui.get_show_safe_guides());
                    continue;
                }
                if command.starts_with("sequence.mark") {
                    self.ui.set_focused_panel("program".into());
                }
                self.ui.invoke_command_invoked(command.into());
            }
        }
    }
}
