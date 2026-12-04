//! The Program monitor: the composed frame with safe margins and
//! the optional scope overlay, timecode and duration, the sequence scrub bar
//! with its In/Out range, and the transport.

use super::meters::scope_plot;
use super::panels::ScrubBar;
use super::widgets::Action;
use super::{Studio, theme};
use crate::native_ui::toolkit::Model;
use egui::{Align2, Color32, Rect, Sense, Stroke, StrokeKind, Ui, pos2, vec2};

/// One transport button: width, label, icon, hint, command; `None` is a
/// 10-point gap.
type Button = Option<(f32, &'static str, &'static str, &'static str, &'static str)>;

/// The Program transport: marks, navigation and play, then range edits,
/// Export Frame and Safe Margins.
fn transport_buttons(playing: bool) -> [Button; 14] {
    [
        Some((
            28.0,
            "Add Marker",
            "marker",
            "Add Marker · M",
            "timeline.add_marker",
        )),
        Some((
            28.0,
            "Mark In",
            "mark-in",
            "Mark sequence In · I with Program or the Timeline focused",
            "sequence.mark_in",
        )),
        Some((
            28.0,
            "Mark Out",
            "mark-out",
            "Mark sequence Out · O with Program or the Timeline focused",
            "sequence.mark_out",
        )),
        None,
        Some((
            28.0,
            "Go to Previous Edit",
            "previous-edit",
            "Go to Previous Edit · Up Arrow",
            "playback.previous_edit",
        )),
        Some((
            28.0,
            "Step Back 1 Frame",
            "previous-frame",
            "Step Back 1 Frame · Left Arrow",
            "playback.step_backward",
        )),
        Some((
            32.0,
            if playing { "Stop" } else { "Play" },
            if playing { "stop" } else { "play" },
            "Play/Stop · Space",
            "playback.play_pause",
        )),
        Some((
            28.0,
            "Step Forward 1 Frame",
            "next-frame",
            "Step Forward 1 Frame · Right Arrow",
            "playback.step_forward",
        )),
        Some((
            28.0,
            "Go to Next Edit",
            "next-edit",
            "Go to Next Edit · Down Arrow",
            "playback.next_edit",
        )),
        None,
        Some((
            28.0,
            "Lift",
            "lift",
            "Lift: remove the marked range, leaving a gap · ;",
            "sequence.lift",
        )),
        Some((
            28.0,
            "Extract",
            "extract",
            "Extract: remove the marked range and close the gap · '",
            "sequence.extract",
        )),
        Some((
            28.0,
            "Export Frame",
            "camera",
            "Export Frame: save the frame at the playhead as a PNG",
            "program.export_frame",
        )),
        Some((28.0, "Safe Margins", "safe-guides", "Safe Margins", "")),
    ]
}

impl Studio {
    pub(super) fn program_monitor(&self, ui: &mut Ui, body: Rect) {
        let transport = Rect::from_min_max(pos2(body.left(), body.bottom() - 34.0), body.max);
        let bar = Rect::from_min_size(
            pos2(body.left(), transport.top() - 16.0),
            vec2(body.width(), 16.0),
        );
        let times = Rect::from_min_size(
            pos2(body.left(), bar.top() - 24.0),
            vec2(body.width(), 24.0),
        );
        let well = Rect::from_min_max(body.min, pos2(body.right(), times.top()));
        self.program_picture(ui, well);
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
            self.ui.invoke_seek(ratio);
        }
        self.program_transport(
            ui,
            transport,
            has_clips,
            marked_in >= 0.0 || marked_out >= 0.0,
        );
    }

    fn program_playback_controls(&self, ui: &mut Ui, times: Rect, has_clips: bool) {
        use crate::native_ui::playback_resolution::PlaybackResolution;
        let settings = Rect::from_center_size(times.center(), vec2(244.0, 22.0));
        let loop_button = Rect::from_min_size(settings.min, vec2(48.0, settings.height()));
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
        let current = self.ui.get_playback_resolution();
        let label = PlaybackResolution::CHOICES
            .into_iter()
            .find(|(value, _, _)| *value == current)
            .map_or("Full", |(_, label, _)| label);
        let resolution_rect = Rect::from_min_size(
            pos2(loop_button.right() + 4.0, settings.top()),
            vec2(52.0, settings.height()),
        );
        let zoom_rect = Rect::from_min_size(
            pos2(resolution_rect.right() + 8.0, settings.top()),
            vec2(60.0, settings.height()),
        );
        let compare_rect =
            Rect::from_min_max(pos2(zoom_rect.right() + 8.0, settings.top()), settings.max);
        self.program_compare_button(ui, compare_rect);
        ui.scope_builder(egui::UiBuilder::new().max_rect(resolution_rect), |ui| {
            egui::ComboBox::from_id_salt("program-playback-resolution")
                .width(resolution_rect.width())
                .selected_text(label)
                .show_ui(ui, |ui| {
                    for (resolution, label, command) in PlaybackResolution::CHOICES {
                        if ui.selectable_label(resolution == current, label).clicked() {
                            self.ui.invoke_command_invoked(command.into());
                        }
                    }
                })
                .response
                .on_hover_text("Playback resolution");
        });
        ui.scope_builder(egui::UiBuilder::new().max_rect(zoom_rect), |ui| {
            if Self::comparison_enabled(ui) {
                ui.add_enabled(false, egui::Button::new("Fit"))
                    .on_disabled_hover_text("Comparison fits both pictures");
            } else {
                self.program_zoom_menu(ui, zoom_rect.width());
            }
        });
    }

    fn program_picture(&self, ui: &mut Ui, well: Rect) {
        let painter = ui.painter().clone();
        painter.rect_filled(well, 0.0, theme::WELL);
        let (well, comparing) = self.program_comparison(ui, well);
        let picture = self.program_view(ui, well, comparing);
        if picture.is_none() {
            painter.text(
                well.center(),
                Align2::CENTER_CENTER,
                self.ui.get_preview_status().as_str(),
                theme::font(11.0),
                theme::TEXT_FAINT,
            );
        }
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
        let histogram: Vec<f32> = self.ui.get_program_luma_scope().iter().collect();
        if self.ui.get_show_monitor_scope() && picture.is_some() && !histogram.is_empty() {
            let overlay = Rect::from_min_size(
                pos2(well.right() - 150.0, well.bottom() - 74.0),
                vec2(142.0, 66.0),
            );
            painter.rect_filled(overlay, 2.0, Color32::from_black_alpha(0xcc));
            painter.rect_stroke(
                overlay,
                2.0,
                Stroke::new(1.0, theme::BORDER),
                StrokeKind::Inside,
            );
            let mode = self.ui.get_program_scope_mode();
            let name = match mode {
                0 => "Histogram",
                1 => "Waveform",
                2 => "Vectorscope",
                _ => "RGB parade",
            };
            painter.text(
                overlay.min + vec2(5.0, 3.0),
                Align2::LEFT_TOP,
                format!("{name} · click to change"),
                theme::font(8.0),
                theme::TEXT_DIM,
            );
            scope_plot(
                &painter,
                Rect::from_min_max(overlay.min + vec2(5.0, 14.0), overlay.max - vec2(5.0, 5.0)),
                mode,
                &self.scope_data(),
            );
            if ui
                .interact(overlay, ui.id().with("scope-overlay"), Sense::click())
                .clicked()
            {
                self.ui.set_program_scope_mode((mode + 1) % 4);
            }
        }
    }

    fn program_transport(&self, ui: &mut Ui, rect: Rect, has_clips: bool, marked: bool) {
        let playing = self.ui.get_playing();
        let buttons = transport_buttons(playing);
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
            let safe = label == "Safe Margins";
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
