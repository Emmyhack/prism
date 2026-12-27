//! The Audio Track Mixer, Scopes and Keyboard Shortcuts panels of the Source
//! group: one vertical strip per audio track then the mix;
//! histogram, waveform or vectorscope of the Program picture; the keyboard
//! layout and a searchable shortcut list.

use super::meters::vertical_meter;
use super::property_list::{note, value_field};
use super::scope_view;
use super::widgets::{Action, field, text_elided};
use super::{Studio, theme};
use crate::i18n::{en, ident, tr, tr_with};
use crate::native_ui::MixerTrackItem;
use crate::native_ui::toolkit::Model;
use egui::{Align2, Rect, Sense, Stroke, Ui, pos2, vec2};

const STRIP: f32 = 96.0;

impl Studio {
    pub(super) fn mixer_action(&self, row: i32, action: &str, value: &str) {
        self.ui
            .invoke_mixer_action(row, action.into(), value.into());
    }

    pub(super) fn mixer(&self, ui: &mut Ui, body: Rect) {
        let tracks = self.ui.get_mixer_tracks();
        let mut ui = ui.new_child(egui::UiBuilder::new().max_rect(body.shrink(6.0)));
        egui::ScrollArea::horizontal()
            .id_salt("mixer-1")
            .auto_shrink(false)
            .show(&mut ui, |ui| {
                ui.horizontal_top(|ui| {
                    ui.spacing_mut().item_spacing.x = 2.0;
                    let height = ui.available_height();
                    if tracks.row_count() == 0 {
                        ui.allocate_ui(vec2(220.0, 40.0), |ui| {
                            note(
                                ui,
                                "Add an audio track to mix it here.",
                                11.0,
                                theme::text_dim(),
                            );
                        });
                    }
                    for (row, track) in tracks.iter().enumerate() {
                        let (rect, _) = ui.allocate_exact_size(vec2(STRIP, height), Sense::hover());
                        self.track_strip(ui, rect, i32::try_from(row).unwrap_or(-1), &track);
                    }
                    let (rect, _) = ui.allocate_exact_size(vec2(STRIP, height), Sense::hover());
                    self.mix_strip(ui, rect);
                    // Wider, for Range and True peak side by side.
                    let (rect, _) =
                        ui.allocate_exact_size(vec2(STRIP * 1.5, height), Sense::hover());
                    self.loudness_strip(ui, rect);
                    let (rect, _) =
                        ui.allocate_exact_size(vec2(STRIP * 2.5, height), Sense::hover());
                    self.loudness_graph(ui, rect);
                });
            });
    }

    fn track_strip(&self, ui: &mut Ui, rect: Rect, row: i32, track: &MixerTrackItem) {
        ui.painter().rect_filled(rect, 2.0, theme::SUNKEN);
        let inner = rect.shrink(5.0);
        let at = |x: f32, y: f32, w: f32, h: f32| {
            Rect::from_min_size(inner.min + vec2(x, y), vec2(w, h))
        };
        // Pan: L, value, R.
        if Action::new("L")
            .hint("Pan 10% left")
            .quiet()
            .show_at(ui, &self.icons, at(0.0, 0.0, 20.0, 22.0))
            .clicked()
        {
            self.mixer_action(row, "pan-step", "-0.1");
        }
        let mut pan = ui.new_child(egui::UiBuilder::new().max_rect(at(
            21.0,
            0.0,
            inner.width() - 42.0,
            22.0,
        )));
        let edit = value_field(&mut pan, &format!("pan-{row}"), &track.pan, true);
        if edit.accepted {
            self.mixer_action(row, "pan", &edit.text.unwrap_or_default());
        }
        if Action::new("R")
            .hint("Pan 10% right")
            .quiet()
            .show_at(ui, &self.icons, at(inner.width() - 20.0, 0.0, 20.0, 22.0))
            .clicked()
        {
            self.mixer_action(row, "pan-step", "0.1");
        }
        // Mute, solo, centre, record arm.
        let left = (inner.width() - 82.0) / 2.0;
        let mute_hint = if track.muted {
            en("Unmute track")
        } else {
            en("Mute track")
        };
        let solo_hint = if track.solo {
            en("Stop soloing this track")
        } else {
            en("Solo this track")
        };
        if Action::new("M")
            .hint(mute_hint)
            .active(track.muted)
            .show_at(ui, &self.icons, at(left, 26.0, 19.0, 22.0))
            .clicked()
        {
            self.mixer_action(row, "mute", "");
        }
        if Action::new("S")
            .hint(solo_hint)
            .active(track.solo)
            .show_at(ui, &self.icons, at(left + 21.0, 26.0, 19.0, 22.0))
            .clicked()
        {
            self.mixer_action(row, "solo", "");
        }
        if Action::new("C")
            .hint("Pan to centre")
            .show_at(ui, &self.icons, at(left + 42.0, 26.0, 19.0, 22.0))
            .clicked()
        {
            self.mixer_action(row, "pan", "C");
        }
        let arm = Action::new("●")
            .hint(if track.armed {
                "Disarm: Record leaves this track alone"
            } else {
                "Arm for recording: Record captures the input onto this track"
            })
            .active(track.armed)
            .show_at(ui, &self.icons, at(left + 63.0, 26.0, 19.0, 22.0));
        #[cfg(test)]
        if row == 0 {
            self.probe.borrow_mut().mixer_arm = Some(arm.rect);
        }
        if arm.clicked() {
            self.mixer_action(row, "arm", "");
        }
        self.submix_route(ui, at(0.0, 52.0, inner.width(), 22.0), row, track);
        self.insert_slots(ui, at(0.0, 78.0, inner.width(), 22.0), row, track);
        self.fader(
            ui,
            Rect::from_min_max(inner.min + vec2(0.0, 104.0), inner.max - vec2(0.0, 64.0)),
            (row, &track.gain_db),
            (track.level, track.hold, track.clipped),
            (en("Raise gain by 1 dB"), en("Lower gain by 1 dB")),
        );
        self.strip_loudness(
            ui,
            Rect::from_min_size(
                pos2(inner.left(), inner.bottom() - 62.0),
                vec2(inner.width(), 16.0),
            ),
            row,
            track,
        );
        self.gain_and_name(ui, inner, row, &track.gain_db, &track.name);
        self.track_effects(ui, inner, row, track);
    }

    /// The track's short-term loudness; a click shows the track on the
    /// Loudness panel.
    fn strip_loudness(&self, ui: &mut Ui, slot: Rect, row: i32, track: &MixerTrackItem) {
        use crate::native_ui::mixer::track_loudness::{strip_hint, strip_text};
        let response = ui
            .interact(slot, ui.id().with(("strip-loudness", row)), Sense::click())
            .on_hover_text(strip_hint(track.loudness));
        #[cfg(test)]
        if row == 0 {
            self.probe.borrow_mut().mixer_strip_loudness = Some(slot);
        }
        if response.clicked() {
            self.mixer_action(row, "loudness-source", "");
        }
        if track.loudness_source {
            ui.painter().rect_filled(slot, 3.0, theme::SELECTED);
        }
        ui.painter().text(
            slot.center(),
            Align2::CENTER_CENTER,
            format!("{} LUFS", strip_text(track.loudness)),
            theme::font(10.0),
            if track.loudness_source {
                theme::ACCENT_TEXT
            } else {
                theme::text_dim()
            },
        );
    }

    /// The track's output routing: Master or a submix, plus the routed
    /// submix's gain and pan.
    fn submix_route(&self, ui: &mut Ui, slot: Rect, row: i32, track: &MixerTrackItem) {
        ui.scope_builder(egui::UiBuilder::new().max_rect(slot), |ui| {
            egui::ComboBox::from_id_salt(("mixer-submix", row))
                .width(slot.width())
                .selected_text(track.submix_name.as_str())
                .show_ui(ui, |ui| {
                    if ui
                        .selectable_label(track.submix_id == 0, tr("Master"))
                        .clicked()
                    {
                        self.mixer_action(row, "submix-route", "0");
                    }
                    for raw_id in track
                        .submix_ids
                        .split(',')
                        .filter(|value| !value.is_empty())
                    {
                        if let Ok(id) = raw_id.parse::<i32>() {
                            let label = tr_with("Submix {}", &id.to_string());
                            if ui.selectable_label(track.submix_id == id, label).clicked() {
                                self.mixer_action(row, "submix-route", raw_id);
                            }
                        }
                    }
                    ui.separator();
                    if ui.button(tr("New Submix…")).clicked() {
                        self.mixer_action(row, "submix-create", "");
                    }
                    if track.submix_id != 0 {
                        ui.separator();
                        ui.label(tr_with("{} · Gain", &track.submix_name));
                        let edit = value_field(
                            ui,
                            &format!("submix-gain-{row}"),
                            &track.submix_gain_db,
                            true,
                        );
                        if edit.accepted {
                            self.mixer_action(row, "submix-gain", &edit.text.unwrap_or_default());
                        }
                        ui.label(tr("Bus pan"));
                        let edit =
                            value_field(ui, &format!("submix-pan-{row}"), &track.submix_pan, true);
                        if edit.accepted {
                            self.mixer_action(row, "submix-pan", &edit.text.unwrap_or_default());
                        }
                    }
                });
        });
    }

    fn track_effects(&self, ui: &mut Ui, inner: Rect, row: i32, track: &MixerTrackItem) {
        let active = (track.stereo_width - 1.0).abs() > f32::EPSILON
            || track.invert_polarity
            || track.limiter_db.is_some()
            || track.voice
            || track.ducking.is_some();
        let button = Action::new("FX")
            .hint("Track effects")
            .quiet()
            .active(active)
            .show_at(
                ui,
                &self.icons,
                Rect::from_min_size(inner.right_bottom() - vec2(28.0, 21.0), vec2(28.0, 21.0)),
            );
        egui::Popup::menu(&button)
            .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
            .show(|ui| {
                ui.set_min_width(142.0);
                ui.label(tr("Stereo width"));
                let width = format!("{:.1}%", track.stereo_width * 100.0);
                let edit = value_field(ui, &format!("width-{row}"), &width, true);
                if edit.accepted {
                    self.mixer_action(row, "stereo-width", &edit.text.unwrap_or_default());
                }
                ui.horizontal(|ui| {
                    for (label, width) in [
                        (en("Mono"), "0"),
                        (en("Normal"), "100"),
                        (en("Wide"), "150"),
                    ] {
                        if ui.button(tr(label)).clicked() {
                            self.mixer_action(row, "stereo-width", width);
                        }
                    }
                });
                ui.separator();
                ui.label(tr("Fader automation"));
                for (mode, hint) in [
                    (
                        en("Read"),
                        en("Plays the recorded automation; fader moves change the static gain"),
                    ),
                    (
                        en("Touch"),
                        en("Records while you hold the fader, then glides back"),
                    ),
                    (en("Latch"), en("Records from your first touch until Stop")),
                    (en("Write"), en("Records the fader from Play until Stop")),
                ] {
                    if ui
                        .selectable_label(track.automation_mode == mode, tr(mode))
                        .on_hover_text(tr(hint))
                        .clicked()
                    {
                        self.mixer_action(row, "automation-mode", mode);
                    }
                }
                if ui
                    .add_enabled(
                        track.has_automation,
                        egui::Button::new(tr("Clear recorded automation")),
                    )
                    .clicked()
                {
                    self.mixer_action(row, "clear-automation", "");
                }
                let mut invert = track.invert_polarity;
                if ui.checkbox(&mut invert, tr("Invert polarity")).changed() {
                    self.mixer_action(row, "polarity", "");
                }
                ui.separator();
                self.track_limiter(ui, row, track.limiter_db);
                ui.separator();
                self.track_ducking(ui, row, track);
            });
    }

    fn track_ducking(&self, ui: &mut Ui, row: i32, track: &MixerTrackItem) {
        let mut voice = track.voice;
        if ui
            .checkbox(&mut voice, tr("Voice"))
            .on_hover_text(tr(
                "Speech on this track turns down the tracks set to duck.",
            ))
            .changed()
        {
            self.mixer_action(row, "voice", "");
        }
        let mut ducks = track.ducking.is_some();
        if ui
            .checkbox(&mut ducks, tr("Duck under voice"))
            .on_hover_text(tr(
                "Turns this track down while a voice track speaks, even when the \
                 voice fader is down. It falls ahead of the speech, holds 250 ms \
                 through pauses, then rises back.",
            ))
            .changed()
        {
            self.mixer_action(row, "duck", "");
        }
        let Some(ducking) = track.ducking else {
            return;
        };
        for (label, action, text) in [
            (
                en("Depth (dB)"),
                "duck-depth",
                format!("{:.1}", ducking.depth_db),
            ),
            (
                en("Threshold (dBFS)"),
                "duck-threshold",
                format!("{:.1}", ducking.threshold_db),
            ),
            (
                en("Fade (ms)"),
                "duck-fade",
                format!("{:.0}", ducking.fade_ms),
            ),
        ] {
            ui.label(tr(label));
            let edit = value_field(ui, &format!("{action}-{row}"), &text, true);
            if edit.accepted {
                self.mixer_action(row, action, &edit.text.unwrap_or_default());
            }
        }
    }

    fn track_limiter(&self, ui: &mut Ui, row: i32, ceiling_db: Option<f32>) {
        ui.label(tr("Limiter ceiling (dBFS)")).on_hover_text(tr(
            "Keeps the track's peaks at or under this level, before the track fader. \
             It looks 5 ms ahead to ease into each peak and recovers over 100 ms, \
             so peaks are held without clicks.",
        ));
        let ceiling = ceiling_db.map_or_else(|| tr("Off").into_owned(), |db| format!("{db:.1}"));
        let edit = value_field(ui, &format!("limiter-{row}"), &ceiling, true);
        if edit.accepted {
            self.mixer_action(row, "limiter", &edit.text.unwrap_or_default());
        }
        ui.horizontal(|ui| {
            if ui.button(tr("Bypass")).clicked() {
                self.mixer_action(row, "limiter", "off");
            }
            if ui.button("−1 dB").clicked() {
                self.mixer_action(row, "limiter", "-1");
            }
        });
    }

    /// Record: captures the input onto the armed tracks while the sequence
    /// plays; while recording it reads Stop over the take's length.
    fn record_button(&self, ui: &mut Ui, inner: Rect) {
        let status = self.ui.get_input_recording();
        let recording = !status.is_empty();
        let record = Action::new(if recording { "■ Stop" } else { "● Record" })
            .hint(if recording {
                "Stop recording and add the take to the armed tracks"
            } else {
                "Record the input onto the armed tracks from the playhead"
            })
            .active(recording)
            .show_at(
                ui,
                &self.icons,
                Rect::from_min_size(inner.min, vec2(inner.width(), 22.0)),
            );
        #[cfg(test)]
        {
            self.probe.borrow_mut().mixer_record = Some(record.rect);
        }
        if record.clicked() {
            self.mixer_action(-1, "record", "");
        }
        if recording {
            ui.painter().text(
                pos2(inner.center().x, inner.top() + 36.0),
                Align2::CENTER_CENTER,
                status.as_str(),
                theme::font(11.0),
                theme::ERROR,
            );
        }
    }

    fn mix_strip(&self, ui: &mut Ui, rect: Rect) {
        ui.painter().rect_filled(rect, 2.0, theme::RAISED);
        let inner = rect.shrink(5.0);
        self.record_button(ui, inner);
        let meter = (
            self.ui.get_master_level(),
            self.ui.get_master_hold(),
            self.ui.get_master_clipped(),
        );
        let master_gain_db = self.ui.get_master_gain_db();
        self.fader(
            ui,
            Rect::from_min_max(inner.min + vec2(0.0, 52.0), inner.max - vec2(0.0, 48.0)),
            (-1, &master_gain_db),
            meter,
            (en("Raise the mix by 1 dB"), en("Lower the mix by 1 dB")),
        );
        self.gain_and_name(ui, inner, -1, &master_gain_db, &tr("Mix"));
    }

    /// Which signal the Loudness panel reads: the mix or one track.
    fn loudness_source(&self, ui: &mut Ui, slot: Rect) {
        let tracks = self.ui.get_mixer_tracks();
        let chosen = tracks
            .iter()
            .find(|track| track.loudness_source)
            .map_or_else(|| ident("Mix").to_owned(), |track| track.name.to_string());
        let shown = if chosen == "Mix" {
            tr("Mix").into_owned()
        } else {
            chosen.clone()
        };
        ui.scope_builder(egui::UiBuilder::new().max_rect(slot), |ui| {
            let combo = egui::ComboBox::from_id_salt("mixer-loudness-source")
                .width(slot.width())
                .selected_text(tr_with("Loudness · {}", &shown))
                .show_ui(ui, |ui| {
                    if ui.selectable_label(chosen == "Mix", tr("Mix")).clicked() {
                        self.mixer_action(-1, "loudness-source", "");
                    }
                    for (row, track) in tracks.iter().enumerate() {
                        if ui
                            .selectable_label(track.loudness_source, track.name.as_str())
                            .clicked()
                        {
                            self.mixer_action(
                                i32::try_from(row).unwrap_or(-1),
                                "loudness-source",
                                "",
                            );
                        }
                    }
                });
            #[cfg(test)]
            {
                self.probe.borrow_mut().mixer_loudness_source = Some(combo.response.rect);
            }
            combo
                .response
                .on_hover_text(tr("Show the loudness of the whole mix or of one track"));
        });
    }

    /// Momentary, short-term and integrated loudness of the playing mix.
    fn loudness_strip(&self, ui: &mut Ui, rect: Rect) {
        let painter = ui.painter().clone();
        painter.rect_filled(rect, 2.0, theme::RAISED);
        ui.interact(rect, ui.id().with("mixer-loudness"), Sense::hover())
            .on_hover_text(tr(
                "EBU R128 loudness of what is playing. Momentary covers the last 0.4 s, \
                 short-term the last 3 s, and integrated everything since playback \
                 started or jumped; range is how much the 3 s loudness varies \
                 (EBU loudness range), and true peak the highest peak between \
                 samples, in dBTP (amber above the export ceiling). Readings stay \
                 after playback stops.",
            ));
        let inner = rect.shrink(6.0);
        self.loudness_source(
            ui,
            Rect::from_min_size(inner.min, vec2(inner.width(), 18.0)),
        );
        let readings = self.ui.master_loudness();
        let rows = [
            (en("Momentary"), readings[0]),
            (en("Short-term"), readings[1]),
            (en("Integrated"), readings[2]),
        ];
        for (index, (label, lufs)) in (0_u8..).zip(rows) {
            let top = inner.top() + 26.0 + f32::from(index) * 42.0;
            painter.text(
                pos2(inner.left(), top),
                Align2::LEFT_TOP,
                tr(label),
                theme::font(10.0),
                theme::text_dim(),
            );
            painter.text(
                pos2(inner.left(), top + 14.0),
                Align2::LEFT_TOP,
                crate::native_ui::mixer::loudness_text(lufs),
                theme::bold(17.0),
                if index == 2 {
                    theme::ACCENT
                } else {
                    theme::TEXT_STRONG
                },
            );
        }
        self.range_and_true_peak(&painter, inner, readings[2]);
        self.loudness_target(ui, inner, readings[2]);
        if Action::new("Reset")
            .hint("Start the loudness readings again")
            .quiet()
            .show_at(
                ui,
                &self.icons,
                Rect::from_min_size(
                    pos2(inner.left(), inner.bottom() - 52.0),
                    vec2(inner.width(), 24.0),
                ),
            )
            .clicked()
        {
            self.ui
                .invoke_command_invoked("audio.reset_loudness".into());
        }
        painter.text(
            pos2(inner.center().x, inner.bottom() - 9.0),
            Align2::CENTER_CENTER,
            "LUFS",
            theme::font(12.0),
            theme::TEXT_STRONG,
        );
    }

    /// Short-term loudness over the last minute of playback, with the
    /// export target as a dashed line.
    fn loudness_graph(&self, ui: &Ui, rect: Rect) {
        use crate::native_ui::mixer::history::READINGS;
        // The scale, in LUFS.
        const TOP: f32 = -5.0;
        const BOTTOM: f32 = -50.0;
        let painter = ui.painter();
        painter.rect_filled(rect, 2.0, theme::RAISED);
        ui.interact(rect, ui.id().with("mixer-loudness-graph"), Sense::hover())
            .on_hover_text(tr(
                "Short-term (3 s) loudness every 0.1 s over the last minute of playback. \
                 Gaps are silence, seeks and resets. The dashed line is the Export \
                 panel's loudness target.",
            ));
        let inner = rect.shrink(6.0);
        painter.text(
            pos2(inner.center().x, inner.top() + 8.0),
            Align2::CENTER_CENTER,
            tr("Last minute"),
            theme::bold(11.0),
            theme::TEXT_STRONG,
        );
        let plot = Rect::from_min_max(
            pos2(inner.left() + 24.0, inner.top() + 22.0),
            pos2(inner.right(), inner.bottom() - 20.0),
        );
        painter.rect_filled(plot, 2.0, theme::SUNKEN);
        let y = |lufs: f32| {
            let share = ((lufs - BOTTOM) / (TOP - BOTTOM)).clamp(0.0, 1.0);
            plot.bottom() - share * plot.height()
        };
        for lufs in [-10.0_f32, -20.0, -30.0, -40.0] {
            painter.line_segment(
                [pos2(plot.left(), y(lufs)), pos2(plot.right(), y(lufs))],
                Stroke::new(1.0, theme::border()),
            );
            painter.text(
                pos2(plot.left() - 4.0, y(lufs)),
                Align2::RIGHT_CENTER,
                format!("{lufs:.0}"),
                theme::font(9.0),
                theme::text_faint(),
            );
        }
        if let Some((label, target)) = crate::native_ui::loudness_ui::target_label(&self.ui) {
            let at = y(target.lufs);
            painter.extend(egui::Shape::dashed_line(
                &[pos2(plot.left(), at), pos2(plot.right(), at)],
                Stroke::new(1.0, theme::WARNING),
                4.0,
                3.0,
            ));
            painter.text(
                pos2(plot.left() + 4.0, at - 2.0),
                Align2::LEFT_BOTTOM,
                label,
                theme::font(9.0),
                theme::WARNING,
            );
        }
        // Newest at the right edge; a reading every READINGS-th of the width.
        let readings = self.ui.master_loudness_history();
        #[allow(clippy::cast_precision_loss)]
        let step = plot.width() / (READINGS - 1) as f32;
        #[allow(clippy::cast_precision_loss)]
        let start = plot.right() - step * readings.len().saturating_sub(1) as f32;
        let mut stretch: Vec<egui::Pos2> = Vec::new();
        let stroke = Stroke::new(1.5, theme::ACCENT);
        for (index, lufs) in readings.iter().enumerate() {
            if lufs.is_finite() && *lufs >= -70.0 {
                #[allow(clippy::cast_precision_loss)]
                stretch.push(pos2(start + step * index as f32, y(*lufs)));
            } else if !stretch.is_empty() {
                painter.add(egui::Shape::line(std::mem::take(&mut stretch), stroke));
            }
        }
        if !stretch.is_empty() {
            painter.add(egui::Shape::line(stretch, stroke));
        }
        painter.text(
            pos2(inner.center().x, inner.bottom() - 9.0),
            Align2::CENTER_CENTER,
            tr("Short-term LUFS"),
            theme::font(12.0),
            theme::TEXT_STRONG,
        );
    }

    /// Loudness range beside the highest true peak, amber above the export
    /// target's ceiling (-1 dBTP with no target).
    fn range_and_true_peak(&self, painter: &egui::Painter, inner: Rect, integrated: f32) {
        let top = inner.top() + 152.0;
        let right = inner.left() + inner.width() / 2.0;
        let ceiling = crate::native_ui::loudness_ui::chosen_target(&self.ui)
            .map_or(-1.0, |target| target.true_peak_ceiling_dbtp);
        let (peak, over) =
            crate::native_ui::mixer::true_peak_text(self.ui.master_true_peak(), ceiling);
        for (left, label, value, unit, colour) in [
            (
                inner.left(),
                en("Range"),
                crate::native_ui::mixer::range_text(self.ui.master_loudness_range(), integrated),
                "",
                theme::TEXT_STRONG,
            ),
            (
                right,
                en("True peak"),
                peak,
                "dBTP",
                if over {
                    theme::WARNING
                } else {
                    theme::TEXT_STRONG
                },
            ),
        ] {
            painter.text(
                pos2(left, top),
                Align2::LEFT_TOP,
                tr(label),
                theme::font(10.0),
                theme::text_dim(),
            );
            let shown = painter.text(
                pos2(left, top + 14.0),
                Align2::LEFT_TOP,
                value,
                theme::bold(14.0),
                colour,
            );
            painter.text(
                pos2(shown.right() + 3.0, shown.bottom() - 2.0),
                Align2::LEFT_BOTTOM,
                unit,
                theme::font(9.0),
                theme::text_dim(),
            );
        }
    }

    /// Match: when the panel reads a track that is off target, sets the
    /// track's fader so its integrated loudness meets the target.
    fn match_track_loudness(
        &self,
        ui: &mut Ui,
        inner: Rect,
        top: f32,
        (on_target, target_lufs): (bool, Option<f32>),
    ) {
        let tracks = self.ui.get_mixer_tracks();
        let Some((strip, track)) = tracks
            .iter()
            .enumerate()
            .find(|(_, track)| track.loudness_source)
        else {
            return;
        };
        let Some(target_lufs) = target_lufs.filter(|_| !on_target) else {
            return;
        };
        let button = Action::new("Match")
            .hint(tr_with(
                "Set {}'s fader so its integrated loudness meets the target",
                &track.name,
            ))
            .quiet()
            .show_at(
                ui,
                &self.icons,
                Rect::from_min_size(pos2(inner.right() - 58.0, top + 10.0), vec2(58.0, 22.0)),
            );
        #[cfg(test)]
        {
            self.probe.borrow_mut().mixer_loudness_match = Some(button.rect);
        }
        if button.clicked() {
            self.mixer_action(
                i32::try_from(strip).unwrap_or(-1),
                "loudness-match",
                &format!("{target_lufs}"),
            );
        }
    }

    /// The Export panel's loudness target and how far integrated is from it.
    fn loudness_target(&self, ui: &mut Ui, inner: Rect, integrated: f32) {
        let painter = ui.painter().clone();
        let top = inner.top() + 190.0;
        let target = crate::native_ui::loudness_ui::target_label(&self.ui);
        let label = target.as_ref().map_or_else(
            || tr("Target off").into_owned(),
            |(label, _)| tr_with("Target {}", &tr(label)),
        );
        painter.text(
            pos2(inner.left(), top),
            Align2::LEFT_TOP,
            label,
            theme::font(10.0),
            theme::text_dim(),
        );
        let target_lufs = target.as_ref().map(|(_, target)| target.lufs);
        if let Some((gap, on_target)) = target
            .and_then(|(_, target)| crate::native_ui::mixer::target_gap(integrated, target.lufs))
        {
            self.match_track_loudness(ui, inner, top, (on_target, target_lufs));
            painter.text(
                pos2(inner.left(), top + 14.0),
                Align2::LEFT_TOP,
                gap,
                theme::bold(12.0),
                if on_target {
                    theme::SUCCESS
                } else {
                    theme::WARNING
                },
            );
        }
    }

    /// The meter with +1 dB above and −1 dB below beside it.
    fn fader(
        &self,
        ui: &mut Ui,
        rect: Rect,
        (row, gain_db): (i32, &str),
        (level, hold, clipped): (f32, f32, bool),
        (up, down): (&str, &str),
    ) {
        let left = rect.center().x - 22.5;
        if rect.height() > 80.0 {
            self.fader_cap(
                ui,
                Rect::from_min_max(
                    pos2(left + 15.0, rect.top() + 28.0),
                    pos2(left + 45.0, rect.bottom() - 28.0),
                ),
                row,
                gain_db,
            );
        }
        vertical_meter(
            ui.painter(),
            Rect::from_min_size(pos2(left, rect.top()), vec2(9.0, rect.height())),
            level,
            hold,
            clipped,
        );
        if Action::new("+1")
            .hint(up)
            .quiet()
            .show_at(
                ui,
                &self.icons,
                Rect::from_min_size(pos2(left + 15.0, rect.top()), vec2(30.0, 24.0)),
            )
            .clicked()
        {
            self.mixer_action(row, "gain-step", "1");
        }
        if Action::new("−1")
            .hint(down)
            .quiet()
            .show_at(
                ui,
                &self.icons,
                Rect::from_min_size(pos2(left + 15.0, rect.bottom() - 24.0), vec2(30.0, 24.0)),
            )
            .clicked()
        {
            self.mixer_action(row, "gain-step", "-1");
        }
    }

    fn gain_and_name(&self, ui: &mut Ui, inner: Rect, row: i32, gain: &str, name: &str) {
        let mut slot = ui.new_child(egui::UiBuilder::new().max_rect(Rect::from_min_size(
            pos2(inner.left(), inner.bottom() - 44.0),
            vec2(inner.width(), 22.0),
        )));
        let edit = value_field(&mut slot, &format!("gain-{row}"), gain, true);
        if edit.accepted {
            self.mixer_action(row, "gain", &edit.text.unwrap_or_default());
        }
        ui.painter().text(
            pos2(
                inner.center().x - if row >= 0 { 14.0 } else { 0.0 },
                inner.bottom() - 9.0,
            ),
            Align2::CENTER_CENTER,
            name,
            theme::font(12.0),
            theme::TEXT_STRONG,
        );
    }

    pub(super) fn scopes(&self, ui: &mut Ui, body: Rect) {
        let mut ui = ui.new_child(egui::UiBuilder::new().max_rect(body.shrink(10.0)));
        egui::ScrollArea::vertical()
            .id_salt("mixer-2").auto_shrink(false).show(&mut ui, |ui| {
            ui.spacing_mut().item_spacing.y = 8.0;
            let mode = self.ui.get_program_scope_mode();
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 2.0;
                for (index, (label, hint)) in (0..).zip([(en("Histogram"), en("Luma histogram")), (en("Waveform"), en("Luma waveform")), (en("Vectorscope"), en("Chroma vectorscope")), (en("RGB Parade"), en("Red, green and blue waveforms side by side"))]) {
                    if Action::new(label).hint(hint).quiet().active(mode == index).height(26.0).show(ui, &self.icons).clicked() {
                        self.ui.set_program_scope_mode(index);
                    }
                }
                ui.add_space(12.0);
                let overlay = self.ui.get_show_monitor_scope();
                if Action::new("Overlay on Program").quiet().active(overlay).height(26.0).show(ui, &self.icons).clicked() {
                    self.ui.set_show_monitor_scope(!overlay);
                }
            });
            self.scope_signal_row(ui);
            let units = self.ui.get_scope_units();
            let measured = self.program_scopes(ui.ctx());
            if let Some(measured) = &measured {
                note(ui, &scope_view::stats_line(&measured.frame, units), 11.0, theme::TEXT);
            }
            let (plot, _) = ui.allocate_exact_size(vec2(ui.available_width(), 200.0), Sense::hover());
            ui.painter().rect_filled(plot, 0.0, egui::Color32::from_rgb(0x10, 0x13, 0x19));
            if let Some(measured) = &measured {
                scope_view::draw(ui.painter(), plot.shrink(6.0), mode, measured, units, true, scope_view::BACKGROUND);
            } else {
                ui.painter().text(plot.center(), Align2::CENTER_CENTER, tr("Play or scrub a video clip to inspect its picture"), theme::font(11.0), theme::text_faint());
            }
            let explain = match mode {
                0 => en("Luma histogram: black on the left, the signal's peak on the right."),
                1 => en("Luma waveform: image position left to right, signal level bottom to top."),
                2 => en("Vectorscope: neutral at the centre. Squares mark 100% colour bars, circles 75%; the amber line is the skin-tone line."),
                _ => en("RGB parade: red, green and blue waveforms side by side. Matching heights in a white or grey area mean it is neutral."),
            };
            note(ui, explain, 11.0, theme::text_dim());
            let read = match scope_view::signal(self.ui.get_scope_signal()) {
                prism_color::ScopeSignal::Rec709 => en("Rec.709 SDR: BT.709 luma, levels on a 100-nit BT.1886 display."),
                prism_color::ScopeSignal::Pq => en("PQ (ST 2084): BT.2020 luma, absolute nits. Amber marks reference white (203 nits) and the 1,000-nit highlight limit."),
                prism_color::ScopeSignal::Hlg => en("HLG: BT.2020 luma, nits on the 1,000-nit reference display. Amber marks reference white at 75%."),
            };
            note(ui, read, 10.0, theme::text_faint());
            if measured.is_some() {
                let how = if self.ui.get_playing() { en("65,536 pixels sampled during playback") } else { en("every pixel of the paused frame") };
                note(ui, &tr_with("Measures the decoded preview frame's code values ({}). Pick the signal the clip was mastered in.", &tr(how)), 10.0, theme::text_faint());
            }
        });
    }

    /// The signal and SDR units the scopes read the picture as.
    fn scope_signal_row(&self, ui: &mut Ui) {
        let signal = self.ui.get_scope_signal();
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            for (index, (label, hint)) in (0..).zip([
                (en("Rec.709"), en("Read the picture as SDR Rec.709")),
                ("PQ", en("Read the picture as HDR PQ (SMPTE ST 2084)")),
                ("HLG", en("Read the picture as HDR hybrid log-gamma")),
            ]) {
                if Action::new(label)
                    .hint(hint)
                    .quiet()
                    .active(signal == index)
                    .height(24.0)
                    .show(ui, &self.icons)
                    .clicked()
                {
                    self.ui.set_scope_signal(index);
                }
            }
            if signal == 0 {
                ui.add_space(12.0);
                let units = self.ui.get_scope_units();
                for (index, (label, hint)) in (0..).zip([
                    ("IRE", en("Levels in IRE, 0 to 100")),
                    ("8-bit", en("8-bit video levels, 16 to 235")),
                    ("10-bit", en("10-bit video levels, 64 to 940")),
                ]) {
                    if Action::new(label)
                        .hint(hint)
                        .quiet()
                        .active(units == index)
                        .height(24.0)
                        .show(ui, &self.icons)
                        .clicked()
                    {
                        self.ui.set_scope_units(index);
                    }
                }
            }
        });
    }

    pub(super) fn shortcuts(&self, ui: &mut Ui, body: Rect) {
        let mut ui = ui.new_child(egui::UiBuilder::new().max_rect(body.shrink(10.0)));
        egui::ScrollArea::vertical()
            .id_salt("mixer-3").auto_shrink(false).show(&mut ui, |ui| {
            ui.spacing_mut().item_spacing.y = 6.0;
            let preset = self.ui.get_keyboard_preset();
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                ui.label(egui::RichText::new(tr("Keyboard layout")).font(theme::font(12.0)).color(theme::TEXT));
                for (id, label) in [(ident("Premiere"), en("Standard")), (ident("Prism"), en("Prism"))] {
                    if Action::new(label).quiet().active(preset.as_str() == id).size(96.0, 28.0).show(ui, &self.icons).clicked() {
                        self.ui.set_keyboard_preset(id.into());
                    }
                }
            });
            note(ui, "The standard layout uses the keys most editors share. Keys for commands Prism does not have yet stay reserved and say so. Save Layout keeps the choice with the project.", 11.0, theme::text_dim());
            // Your own keys for this layout (#642), kept for every project.
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                for (label, hint, command) in [
                    (en("Reset to Defaults"), en("Give every shortcut in this layout its own keys back"), "keyboard.reset"),
                    (en("Export…"), en("Save your changed keys as a file"), "keyboard.export"),
                    (en("Import…"), en("Use changed keys from a file"), "keyboard.import"),
                ] {
                    if Action::new(label).hint(hint).quiet().height(26.0).show(ui, &self.icons).clicked() {
                        self.ui.invoke_command_invoked(command.into());
                    }
                }
            });
            let mut query = self.ui.get_shortcut_query().to_string();
            let width = ui.available_width();
            field(ui, &self.icons, &mut query, "Find a command or key", true, width);
            if query != self.ui.get_shortcut_query().as_str() {
                self.ui.set_shortcut_query(query.into());
                self.ui.invoke_shortcuts_changed();
            }
            let items = self.ui.get_shortcut_items();
            if items.row_count() == 0 {
                note(ui, "No matching shortcut", 11.0, theme::text_dim());
            }
            ui.spacing_mut().item_spacing.y = 0.0;
            let capturing = self.ui.get_shortcut_capture();
            for item in items.iter() {
                let (rect, _) = ui.allocate_exact_size(vec2(width, 44.0), Sense::hover());
                let waiting = capturing.as_str() == item.id.as_str();
                let painter = ui.painter().clone();
                if waiting {
                    painter.rect_filled(rect, 3.0, theme::ACCENT.gamma_multiply(0.18));
                }
                painter.hline(rect.x_range(), rect.bottom() - 0.5, egui::Stroke::new(1.0, theme::divider()));
                let (keys, name) = if item.available { (theme::ACCENT_TEXT, theme::TEXT) } else { (theme::text_faint(), theme::text_dim()) };
                let text_width = rect.width() - 124.0 - 84.0;
                text_elided(&painter, rect.left() + 4.0, rect.top() + 12.0, &item.keys, egui::FontId::monospace(12.0), keys, 110.0);
                text_elided(&painter, rect.left() + 120.0, rect.top() + 12.0, &tr(&item.name), theme::font(12.0), name, text_width);
                let detail = if waiting {
                    tr("Press the new keys · Esc cancels · Delete clears the key").into_owned()
                } else if !item.available {
                    tr_with("Not built yet · {}", &tr(&item.detail))
                } else if item.custom {
                    tr_with("Custom · {}", &tr(&item.detail))
                } else {
                    tr(&item.detail).into_owned()
                };
                let colour = if waiting { theme::ACCENT_TEXT } else { theme::text_faint() };
                text_elided(&painter, rect.left() + 120.0, rect.top() + 29.0, &detail, theme::font(10.0), colour, text_width);
                let change = Rect::from_min_size(pos2(rect.right() - 80.0, rect.top() + 9.0), vec2(64.0, 26.0));
                let button = Action::new(en("Change"))
                    .hint(tr_with("Change the keys for {}", &tr(&item.name)))
                    .quiet()
                    .active(waiting)
                    .show_at(ui, &self.icons, change);
                if button.clicked() {
                    crate::native_ui::shortcut_editor::start_change(&self.ui, &item.id);
                }
            }
        });
    }
}
