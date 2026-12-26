//! The Colour panel (a Source-group tab): Basic Correction sliders, tone
//! Curves and three Colour Wheels for the selected video clip. Each section
//! edits the clip's Basic Colour, Curves or Colour Wheels effect through the
//! `colour.*` commands. A drag shows its values at once and is committed
//! when released, so each adjustment is one undoable step.

use super::widgets::{Action, empty_state};
use super::{Studio, theme};
use crate::i18n::{en, tr, tr_args, tr_with};
use crate::native_ui::toolkit::Model;
use egui::{Align2, Color32, Pos2, Rect, Response, Sense, Stroke, Ui, pos2, vec2};

/// The curves' names and colours, in stored order.
const CHANNELS: [(&str, Color32); 4] = [
    (en("Master"), theme::TEXT_STRONG),
    (en("Red"), Color32::from_rgb(0xe0, 0x6c, 0x6c)),
    (en("Green"), Color32::from_rgb(0x6c, 0xc8, 0x84)),
    (en("Blue"), Color32::from_rgb(0x6c, 0x9c, 0xe8)),
];

const WHEELS: [&str; 3] = [en("Shadows"), en("Midtones"), en("Highlights")];
const BRIGHTNESS: [&str; 3] = [
    en("Shadows brightness"),
    en("Midtones brightness"),
    en("Highlights brightness"),
];

pub(super) fn memory_id(key: &str) -> egui::Id {
    egui::Id::new(("prism-colour", key))
}

/// Values being dragged in section `key`, not yet committed.
pub(super) fn pending(ui: &Ui, key: &str) -> Option<Vec<f32>> {
    ui.data(|data| data.get_temp::<Vec<f32>>(memory_id(key)))
}

pub(super) fn set_pending(ui: &Ui, key: &str, values: Option<Vec<f32>>) {
    ui.data_mut(|data| match values {
        Some(values) => {
            data.insert_temp(memory_id(key), values);
        }
        None => data.remove::<Vec<f32>>(memory_id(key)),
    });
}

/// Second derivatives of the natural cubic spline through five evenly
/// spaced points, as `FFmpeg`'s `curves` filter interpolates them.
fn spline_moments(points: &[f32; 5]) -> [f32; 5] {
    const H: f32 = 0.25;
    // Interior equations: M[i-1] + 4 M[i] + M[i+1] = 6 / h² · Δ²y; M0 = M4 = 0.
    let rhs: Vec<f32> = (1..4)
        .map(|i| 6.0 / (H * H) * (points[i + 1] - 2.0 * points[i] + points[i - 1]))
        .collect();
    // Thomas algorithm on the 3×3 system with diagonal 4 and off-diagonals 1.
    let mut diagonal = [4.0_f32; 3];
    let mut right = [rhs[0], rhs[1], rhs[2]];
    for i in 1..3 {
        let factor = 1.0 / diagonal[i - 1];
        diagonal[i] -= factor;
        right[i] -= factor * right[i - 1];
    }
    let mut moments = [0.0_f32; 5];
    moments[3] = right[2] / diagonal[2];
    moments[2] = (right[1] - moments[3]) / diagonal[1];
    moments[1] = (right[0] - moments[2]) / diagonal[0];
    moments
}

/// The curve's output at `x` (0 to 1), clamped as the filter clamps it.
pub(super) fn curve_at(points: &[f32; 5], x: f32) -> f32 {
    const H: f32 = 0.25;
    let moments = spline_moments(points);
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let segment = ((x / H).floor() as usize).min(3);
    #[allow(clippy::cast_precision_loss)]
    let (x0, x1) = (segment as f32 * H, (segment + 1) as f32 * H);
    let (a, b) = ((x1 - x) / H, (x - x0) / H);
    let value = a * points[segment]
        + b * points[segment + 1]
        + ((a * a * a - a) * moments[segment] + (b * b * b - b) * moments[segment + 1]) * H * H
            / 6.0;
    value.clamp(0.0, 1.0)
}

/// The `colour.set` command for each value of `now` that differs from `stored`.
fn changes(section: &str, stored: &[f32], now: &[f32]) -> Option<String> {
    let changed: Vec<String> = now
        .iter()
        .zip(stored)
        .enumerate()
        .filter(|(_, (now, stored))| (*now - *stored).abs() > 1e-5)
        .map(|(index, (value, _))| format!("{index}={value:.4}"))
        .collect();
    (!changed.is_empty()).then(|| format!("colour.set.{section}.{}", changed.join(",")))
}

impl Studio {
    pub(super) fn colour_panel(&self, ui: &mut Ui, body: Rect) {
        if !self.ui.get_colour_clip() {
            empty_state(
                ui,
                body,
                "No video clip selected",
                "Select a video clip to adjust its colour.",
            );
            return;
        }
        let mut ui = ui.new_child(egui::UiBuilder::new().max_rect(body.shrink(12.0)));
        egui::ScrollArea::vertical()
            .id_salt("colour")
            .auto_shrink(false)
            .show(&mut ui, |ui| {
                ui.spacing_mut().item_spacing.y = 6.0;
                ui.label(
                    egui::RichText::new(tr(
                        "Each section is an effect on the clip; turn them off or reorder them in \
                         Effect Controls.",
                    ))
                    .font(theme::font(10.0))
                    .color(theme::text_dim()),
                );
                self.lut_section(ui);
                self.basic_section(ui);
                self.tone_section(ui);
                self.curves_section(ui);
                self.wheels_section(ui);
                self.hue_saturation_section(ui);
                self.secondary_section(ui);
                self.match_section(ui);
                self.vignette_section(ui);
            });
    }

    /// A section heading with a Reset button.
    pub(super) fn section_heading(&self, ui: &mut Ui, title: &str, section: &str) {
        ui.add_space(6.0);
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 24.0), Sense::hover());
        ui.painter().text(
            rect.left_center(),
            Align2::LEFT_CENTER,
            tr(title),
            theme::bold(12.0),
            theme::TEXT_STRONG,
        );
        let reset = Rect::from_min_size(pos2(rect.right() - 56.0, rect.top()), vec2(56.0, 24.0));
        if Action::new("Reset")
            .quiet()
            .hint(tr_with("Make {} neutral", &tr(title)))
            .show_at(ui, &self.icons, reset)
            .clicked()
        {
            self.ui
                .invoke_command_invoked(format!("colour.reset.{section}").into());
        }
    }

    /// The curve point the arrow keys work on: Left and Right choose it, Up
    /// and Down move it a hundredth, and Home puts it back on the line,
    /// each press one edit. Returns the chosen point (0 to 4).
    fn curve_keys(
        &self,
        ui: &Ui,
        response: &Response,
        (stored, values): (&[f32], &mut [f32]),
        first: usize,
    ) -> usize {
        let chosen_id = memory_id("curve-chosen");
        let mut chosen = ui
            .data(|data| data.get_temp::<usize>(chosen_id))
            .unwrap_or(2);
        if let Some(nudge) = super::widgets::nudge(ui, response) {
            chosen = super::widgets::step_index(chosen, nudge.x, 4);
            ui.data_mut(|data| data.insert_temp(chosen_id, chosen));
            if nudge.reset || nudge.y != 0.0 {
                values[first + chosen] = if nudge.reset {
                    prism_project::IDENTITY_CURVE[chosen]
                } else {
                    ((values[first + chosen] + nudge.y * 0.01).clamp(0.0, 1.0) * 1000.0).round()
                        / 1000.0
                };
                self.commit_now(ui, "curves", stored, values);
            }
        }
        chosen
    }

    /// Commits section `key`'s values at once: each key press is one edit.
    pub(super) fn commit_now(&self, ui: &Ui, key: &str, stored: &[f32], now: &[f32]) {
        set_pending(ui, key, None);
        if let Some(command) = changes(key, stored, now) {
            self.ui.invoke_command_invoked(command.into());
        }
    }

    /// Commits section `key`'s dragged values when the gesture ends.
    pub(super) fn finish(&self, ui: &Ui, response: &Response, key: &str, stored: &[f32]) {
        if !(response.drag_stopped() || response.clicked()) {
            return;
        }
        if let Some(now) = pending(ui, key) {
            set_pending(ui, key, None);
            if let Some(command) = changes(key, stored, &now) {
                self.ui.invoke_command_invoked(command.into());
            }
        }
    }

    /// The clip's LUT file: choose, relink when missing, remove.
    fn lut_section(&self, ui: &mut Ui) {
        ui.add_space(6.0);
        let (heading, _) = ui.allocate_exact_size(vec2(ui.available_width(), 24.0), Sense::hover());
        ui.painter().text(
            heading.left_center(),
            Align2::LEFT_CENTER,
            "LUT",
            theme::bold(12.0),
            theme::TEXT_STRONG,
        );
        let name = self.ui.get_colour_lut();
        let missing = self.ui.get_colour_lut_missing();
        let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), 28.0), Sense::hover());
        let (text, colour) = if name.is_empty() {
            (tr("None").into_owned(), theme::text_dim())
        } else if missing {
            (tr_with("{} (missing)", &name), theme::WARNING)
        } else {
            (name.to_string(), theme::TEXT)
        };
        ui.painter().text(
            row.left_center(),
            Align2::LEFT_CENTER,
            text,
            theme::font(11.0),
            colour,
        );
        let mut right = row.right();
        let mut button = |label: &str, hint: &str, command: &str| {
            let width = 84.0;
            let slot = Rect::from_min_size(pos2(right - width, row.top()), vec2(width, 28.0));
            right -= width + 6.0;
            if Action::new(label)
                .hint(hint)
                .show_at(ui, &self.icons, slot)
                .clicked()
            {
                self.ui.invoke_command_invoked(command.into());
            }
        };
        if !name.is_empty() {
            button(
                &tr("Remove"),
                &tr("Remove the LUT from the clip"),
                "colour.lut.remove",
            );
        }
        if missing {
            button(
                &tr("Relink…"),
                &tr("Find the moved LUT file"),
                "colour.lut.relink",
            );
        }
        button(
            &tr("Choose…"),
            &tr("Apply a .cube or .3dl LUT file to the clip"),
            "colour.lut.choose",
        );
        self.lut_intensity(ui);
    }

    /// The clip's LUT intensity, 0 to 1, when it has a LUT: a drag shows at
    /// once and is committed on release as one undoable step.
    fn lut_intensity(&self, ui: &mut Ui) {
        let index = self.ui.get_colour_lut_index();
        if index < 0 {
            return;
        }
        let key = "lut-intensity";
        let stored = self.ui.get_colour_lut_intensity();
        let mut value = pending(ui, key)
            .and_then(|values| values.first().copied())
            .unwrap_or(stored);
        let response = ui
            .horizontal(|ui| {
                ui.label(
                    egui::RichText::new(tr("Intensity"))
                        .font(theme::font(11.0))
                        .color(theme::TEXT),
                );
                ui.add(egui::Slider::new(&mut value, 0.0..=1.0).fixed_decimals(2))
            })
            .inner
            .on_hover_text(tr("How much of the LUT's look applies: 0 none, 1 all."));
        if response.changed() {
            set_pending(ui, key, Some(vec![value]));
        }
        if response.drag_stopped() || (response.changed() && !response.dragged()) {
            set_pending(ui, key, None);
            if (value - stored).abs() > 1e-5 {
                self.ui
                    .invoke_effect_edit(index, 0, format!("{value:.4}").into());
            }
        }
    }

    fn basic_section(&self, ui: &mut Ui) {
        let stored: Vec<f32> = self.ui.get_colour_basic().iter().collect();
        self.slider_section(ui, "Basic Correction", "basic", &stored);
    }

    /// HSL Secondary: a key colour, its range and softness, and the
    /// correction for colours near it. The key colour is shown as a swatch.
    fn secondary_section(&self, ui: &mut Ui) {
        let stored: Vec<f32> = self.ui.get_colour_secondary().iter().collect();
        self.slider_section(ui, "HSL Secondary", "secondary", &stored);
        let values = pending(ui, "secondary").unwrap_or(stored);
        if let [hue, saturation, lightness, ..] = values[..] {
            let [red, green, blue] = prism_project::SecondaryKey {
                hue,
                saturation,
                lightness,
                ..prism_project::SecondaryKey::DEFAULT
            }
            .rgb();
            let (swatch, _) =
                ui.allocate_exact_size(vec2(ui.available_width(), 26.0), Sense::hover());
            let chip = Rect::from_min_size(swatch.min + vec2(0.0, 4.0), vec2(36.0, 18.0));
            ui.painter()
                .rect_filled(chip, 3.0, Color32::from_rgb(red, green, blue));
            ui.painter().text(
                pos2(chip.right() + 8.0, chip.center().y),
                Align2::LEFT_CENTER,
                tr("Key colour"),
                theme::font(11.0),
                theme::text_dim(),
            );
            self.pick_button(
                ui,
                Rect::from_min_size(pos2(chip.right() + 84.0, swatch.min.y), vec2(150.0, 26.0)),
            );
        }
    }

    /// Arms the eyedropper: the next click on the Program picture sets the
    /// key colour. Clicking again while armed stands it down.
    fn pick_button(&self, ui: &mut Ui, slot: Rect) {
        let picking = self.ui.colour_picking();
        let response = Action::new(if picking {
            "Click Program…"
        } else {
            "Pick from Program"
        })
        .enabled(self.ui.get_has_program_frame())
        .hint("Set the key colour from a point on the Program picture")
        .show_at(ui, &self.icons, slot);
        #[cfg(test)]
        {
            self.probe.borrow_mut().colour_pick = Some(response.rect);
        }
        if response.clicked() {
            self.ui.set_colour_pick_effect(None);
            self.ui.set_colour_picking(!picking);
        }
    }

    /// Colour Match: matches the clip's colour statistics to the held
    /// reference frame (Program's Compare or the Reference Monitor).
    fn match_section(&self, ui: &mut Ui) {
        self.section_heading(ui, "Colour Match", "match");
        let stored: Vec<f32> = self.ui.get_colour_match().iter().collect();
        let reference = self.reference_frame(ui);
        let program = self.ui.get_program_frame();
        let ready = reference.is_some() && self.ui.get_has_program_frame();
        ui.label(
            egui::RichText::new(if ready {
                tr("Matches the clip at the playhead to the held reference frame.")
            } else {
                tr("Hold a reference frame first (Program › Compare or the Reference Monitor).")
            })
            .font(theme::font(10.0))
            .color(theme::text_dim()),
        );
        let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), 28.0), Sense::hover());
        let slot = Rect::from_min_size(row.min, vec2(160.0, 28.0));
        let clicked = Action::new("Match to Reference")
            .enabled(ready)
            .hint("Set this clip's Colour Match from the reference frame")
            .show_at(ui, &self.icons, slot)
            .clicked();
        if !clicked {
            return;
        }
        let (Some(reference), Some(current)) = (
            reference.as_ref().and_then(|image| image.pixels()),
            program.pixels(),
        ) else {
            return;
        };
        let applied = match stored[..] {
            [r, g, b, red, green, blue] => ([r, g, b], [red, green, blue]),
            _ => ([1.0; 3], [0.0; 3]),
        };
        if let Some((gain, offset)) = crate::native_ui::colour_ui::match_parameters(
            &reference.pixels,
            &current.pixels,
            applied,
        ) {
            let changes: Vec<String> = gain
                .iter()
                .chain(&offset)
                .enumerate()
                .map(|(index, value)| format!("{index}={value:.4}"))
                .collect();
            self.ui
                .invoke_command_invoked(format!("colour.set.match.{}", changes.join(",")).into());
        }
    }

    /// Vignette: amount, midpoint, roundness and feather.
    fn vignette_section(&self, ui: &mut Ui) {
        let stored: Vec<f32> = self.ui.get_colour_vignette().iter().collect();
        self.slider_section(ui, "Vignette", "vignette", &stored);
    }

    /// Tone: highlights, shadows, whites and blacks.
    fn tone_section(&self, ui: &mut Ui) {
        let stored: Vec<f32> = self.ui.get_colour_tone().iter().collect();
        self.slider_section(ui, "Tone", "tone", &stored);
    }

    /// A heading, then one slider per setting of section `key`, each from its
    /// low to high with 0 neutral; a drag commits on release.
    fn slider_section(&self, ui: &mut Ui, title: &str, key: &str, stored: &[f32]) {
        self.section_heading(ui, title, key);
        let mut values = pending(ui, key).unwrap_or_else(|| stored.to_vec());
        let defaults = crate::native_ui::colour_ui::slider_defaults(key);
        for (index, (label, low, high)) in (0..).zip(crate::native_ui::colour_ui::sliders(key)) {
            let Some(mut value) = values.get(index).copied() else {
                break;
            };
            let (rect, response) =
                ui.allocate_exact_size(vec2(ui.available_width(), 24.0), Sense::click_and_drag());
            let name = crate::i18n::tr(&label).into_owned();
            response.widget_info(|| egui::WidgetInfo::slider(true, f64::from(value), &name));
            let track = Rect::from_min_max(
                pos2(rect.left() + 92.0, rect.center().y - 2.0),
                pos2(rect.right() - 52.0, rect.center().y + 2.0),
            );
            let along = |v: f32| track.left() + (v - low) / (high - low) * track.width();
            if response.double_clicked() {
                value = defaults.get(index).copied().unwrap_or(0.0);
                values[index] = value;
                set_pending(ui, key, Some(values.clone()));
            } else if let Some(pointer) = response
                .interact_pointer_pos()
                .filter(|_| response.is_pointer_button_down_on() || response.clicked())
            {
                let fraction = ((pointer.x - track.left()) / track.width()).clamp(0.0, 1.0);
                value = ((low + fraction * (high - low)) * 100.0).round() / 100.0;
                values[index] = value;
                set_pending(ui, key, Some(values.clone()));
            }
            if let Some(nudge) = super::widgets::nudge(ui, &response) {
                value = if nudge.reset {
                    defaults.get(index).copied().unwrap_or(0.0)
                } else {
                    let step = (high - low) / 100.0;
                    ((value + (nudge.x + nudge.y) * step).clamp(low, high) * 100.0).round() / 100.0
                };
                values[index] = value;
                self.commit_now(ui, key, stored, &values);
            }
            let painter = ui.painter();
            painter.text(
                rect.left_center(),
                Align2::LEFT_CENTER,
                &name,
                theme::font(11.0),
                theme::TEXT,
            );
            painter.rect_filled(track, 2.0, theme::WELL);
            let (zero, at) = (along(0.0), along(value));
            painter.rect_filled(
                Rect::from_min_max(
                    pos2(zero.min(at), track.top()),
                    pos2(zero.max(at), track.bottom()),
                ),
                2.0,
                theme::ACCENT,
            );
            painter.circle_filled(pos2(at, track.center().y), 6.0, theme::TEXT_STRONG);
            painter.text(
                pos2(rect.right(), rect.center().y),
                Align2::RIGHT_CENTER,
                format!("{value:.2}"),
                egui::FontId::monospace(11.0),
                theme::TEXT,
            );
            let response = response.on_hover_text(tr_args(
                "{}: {} to {}. Drag to change; double-click to reset.",
                &[&name, &low.to_string(), &high.to_string()],
            ));
            self.finish(ui, &response, key, stored);
        }
    }

    fn curves_section(&self, ui: &mut Ui) {
        self.section_heading(ui, "Curves", "curves");
        let stored: Vec<f32> = self.ui.get_colour_curves().iter().collect();
        if stored.len() != 20 {
            return;
        }
        let channel_id = memory_id("channel");
        let channel = ui
            .data(|data| data.get_temp::<usize>(channel_id))
            .unwrap_or(0);
        let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), 26.0), Sense::hover());
        for (index, (name, _)) in (0..).zip(CHANNELS) {
            #[allow(clippy::cast_precision_loss)]
            let slot = Rect::from_min_size(
                pos2(row.left() + index as f32 * 70.0, row.top()),
                vec2(66.0, 26.0),
            );
            if Action::new(name)
                .active(channel == index)
                .quiet()
                .show_at(ui, &self.icons, slot)
                .clicked()
            {
                ui.data_mut(|data| data.insert_temp(channel_id, index));
            }
        }
        let mut values = pending(ui, "curves").unwrap_or_else(|| stored.clone());
        let side = ui.available_width().min(240.0);
        let (graph, response) = ui.allocate_exact_size(vec2(side, side), Sense::click_and_drag());
        super::widgets::describe(&response, egui::WidgetType::Other, "Curves");
        let to_screen = |x: f32, y: f32| pos2(graph.left() + x * side, graph.bottom() - y * side);
        let first = channel * 5;
        let handle_id = memory_id("curve-handle");
        if (response.drag_started() || response.clicked() || response.double_clicked())
            && let Some(pointer) = response.interact_pointer_pos()
        {
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
            let handle = (((pointer.x - graph.left()) / side * 4.0)
                .round()
                .clamp(0.0, 4.0)) as usize;
            ui.data_mut(|data| data.insert_temp(handle_id, handle));
        }
        let handle = ui.data(|data| data.get_temp::<usize>(handle_id));
        if let (Some(handle), Some(pointer)) = (handle, response.interact_pointer_pos()) {
            if response.double_clicked() {
                values[first + handle] = prism_project::IDENTITY_CURVE[handle];
                set_pending(ui, "curves", Some(values.clone()));
            } else if response.is_pointer_button_down_on() || response.clicked() {
                let output = ((graph.bottom() - pointer.y) / side).clamp(0.0, 1.0);
                values[first + handle] = (output * 1000.0).round() / 1000.0;
                set_pending(ui, "curves", Some(values.clone()));
            }
        }
        let chosen = self.curve_keys(ui, &response, (&stored, &mut values), first);
        let focused = response.has_focus();
        let painter = ui.painter();
        painter.rect_filled(graph, 2.0, theme::WELL);
        for step in 1..4 {
            #[allow(clippy::cast_precision_loss)]
            let at = step as f32 / 4.0;
            let stroke = Stroke::new(1.0, theme::divider());
            painter.line_segment([to_screen(at, 0.0), to_screen(at, 1.0)], stroke);
            painter.line_segment([to_screen(0.0, at), to_screen(1.0, at)], stroke);
        }
        painter.line_segment(
            [to_screen(0.0, 0.0), to_screen(1.0, 1.0)],
            Stroke::new(1.0, theme::border()),
        );
        let points: [f32; 5] = [0, 1, 2, 3, 4].map(|point| values[first + point]);
        let colour = CHANNELS[channel].1;
        let line: Vec<Pos2> = (0..=64)
            .map(|step| {
                #[allow(clippy::cast_precision_loss)]
                let x = step as f32 / 64.0;
                to_screen(x, curve_at(&points, x))
            })
            .collect();
        painter.add(egui::Shape::line(line, Stroke::new(2.0, colour)));
        for (index, output) in (0..).zip(points) {
            #[allow(clippy::cast_precision_loss)]
            let centre = to_screen(index as f32 / 4.0, output);
            painter.circle_filled(centre, 5.0, colour);
            painter.circle_stroke(centre, 5.0, Stroke::new(1.0, theme::WELL));
            if focused && usize::try_from(index) == Ok(chosen) {
                painter.circle_stroke(centre, 8.0, Stroke::new(2.0, theme::ACCENT_TEXT));
            }
        }
        let response = response.on_hover_text(tr(
            "Drag a point up or down; double-click a point to put it back on the line.",
        ));
        if response.drag_stopped() || response.clicked() {
            ui.data_mut(|data| data.remove::<usize>(handle_id));
        }
        self.finish(ui, &response, "curves", &stored);
    }

    fn wheels_section(&self, ui: &mut Ui) {
        self.section_heading(ui, "Colour Wheels", "wheels");
        let stored: Vec<f32> = self.ui.get_colour_wheels().iter().collect();
        if stored.len() != 9 {
            return;
        }
        let mut values = pending(ui, "wheels").unwrap_or_else(|| stored.clone());
        let gap = 12.0;
        let size = ((ui.available_width() - 2.0 * gap) / 3.0).clamp(60.0, 150.0);
        let (row, _) =
            ui.allocate_exact_size(vec2(ui.available_width(), size + 34.0), Sense::hover());
        for (index, name) in WHEELS.into_iter().enumerate() {
            #[allow(clippy::cast_precision_loss)]
            let rect = Rect::from_min_size(
                pos2(row.left() + index as f32 * (size + gap), row.top()),
                vec2(size, size),
            );
            let response = ui.interact(rect, memory_id(name), Sense::click_and_drag());
            super::widgets::describe(&response, egui::WidgetType::Other, name);
            let radius = size / 2.0;
            let centre = rect.center();
            if response.double_clicked() {
                values[index * 2] = 0.0;
                values[index * 2 + 1] = 0.0;
                set_pending(ui, "wheels", Some(values.clone()));
            } else if let Some(pointer) = response
                .interact_pointer_pos()
                .filter(|_| response.is_pointer_button_down_on() || response.clicked())
            {
                let offset = pointer - centre;
                let hue = (-offset.y).atan2(offset.x).to_degrees().rem_euclid(360.0);
                let amount = (offset.length() / radius).min(1.0);
                values[index * 2] = (hue * 10.0).round() / 10.0;
                values[index * 2 + 1] = (amount * 1000.0).round() / 1000.0;
                set_pending(ui, "wheels", Some(values.clone()));
            }
            if let Some(nudge) = super::widgets::nudge(ui, &response) {
                let (hue, amount) = if nudge.reset {
                    (0.0, 0.0)
                } else {
                    nudged_wheel(values[index * 2], values[index * 2 + 1], nudge.x, nudge.y)
                };
                values[index * 2] = hue;
                values[index * 2 + 1] = amount;
                self.commit_now(ui, "wheels", &stored, &values);
            }
            paint_wheel(ui, centre, radius, values[index * 2], values[index * 2 + 1]);
            ui.painter().text(
                pos2(centre.x, rect.bottom() + 8.0),
                Align2::CENTER_TOP,
                format!("{} · {:.0}%", tr(name), values[index * 2 + 1] * 100.0),
                theme::font(11.0),
                theme::TEXT,
            );
            let response = response.on_hover_text(tr_with(
                "{}: drag toward a colour to push these tones that way; double-click to reset.",
                &tr(name),
            ));
            self.finish(ui, &response, "wheels", &stored);
        }
        for (index, label) in BRIGHTNESS.into_iter().enumerate() {
            let setting = index + 6;
            let mut brightness = values[setting];
            let response = ui.add(
                egui::Slider::new(&mut brightness, -1.0..=1.0)
                    .fixed_decimals(2)
                    .text(tr(label)),
            );
            if response.changed() {
                values[setting] = brightness;
                set_pending(ui, "wheels", Some(values.clone()));
                if !response.is_pointer_button_down_on()
                    && !response.drag_stopped()
                    && let Some(command) = changes("wheels", &stored, &values)
                {
                    set_pending(ui, "wheels", None);
                    self.ui.invoke_command_invoked(command.into());
                }
            }
            self.finish(ui, &response, "wheels", &stored);
        }
    }
}

/// A wheel's hue and amount after the arrow keys move its puck `x` and `y`
/// hundredths of the radius (up and right positive), as a drag would.
pub(super) fn nudged_wheel(hue: f32, amount: f32, x: f32, y: f32) -> (f32, f32) {
    let angle = hue.to_radians();
    let (along, up) = (
        amount.mul_add(angle.cos(), x * 0.01),
        amount.mul_add(angle.sin(), y * 0.01),
    );
    let amount = along.hypot(up).min(1.0);
    if amount < 1e-4 {
        return (0.0, 0.0);
    }
    let hue = up.atan2(along).to_degrees().rem_euclid(360.0);
    (
        (hue * 10.0).round() / 10.0,
        (amount * 1000.0).round() / 1000.0,
    )
}

/// A hue disc, grey at the centre, with a puck at `hue` and `amount`.
fn paint_wheel(ui: &Ui, centre: Pos2, radius: f32, hue: f32, amount: f32) {
    let mut mesh = egui::Mesh::default();
    let grey = Color32::from_gray(0x5a);
    mesh.colored_vertex(centre, grey);
    let steps = 72_u32;
    for step in 0..=steps {
        #[allow(clippy::cast_precision_loss)]
        let turn = step as f32 / steps as f32;
        let angle = turn * std::f32::consts::TAU;
        let colour: Color32 = egui::ecolor::Hsva::new(turn, 0.55, 0.7, 1.0).into();
        mesh.colored_vertex(centre + vec2(angle.cos(), -angle.sin()) * radius, colour);
        if step > 0 {
            mesh.add_triangle(0, step, step + 1);
        }
    }
    let painter = ui.painter();
    painter.add(egui::Shape::mesh(mesh));
    painter.circle_stroke(centre, radius, Stroke::new(1.0, theme::border()));
    let angle = hue.to_radians();
    let puck = centre + vec2(angle.cos(), -angle.sin()) * radius * amount;
    painter.circle_filled(puck, 5.0, theme::TEXT_STRONG);
    painter.circle_stroke(puck, 5.0, Stroke::new(1.5, theme::WELL));
}

#[cfg(test)]
mod tests {
    use super::{changes, curve_at};

    #[test]
    #[allow(clippy::cast_precision_loss)]
    fn the_drawn_curve_passes_through_its_points_and_straight_stays_straight() {
        let straight = prism_project::IDENTITY_CURVE;
        for step in 0..=20 {
            let x = step as f32 / 20.0;
            assert!((curve_at(&straight, x) - x).abs() < 1e-5);
        }
        let lifted = [0.0, 0.2, 0.6, 0.8, 1.0];
        for (index, output) in lifted.iter().enumerate() {
            assert!((curve_at(&lifted, index as f32 / 4.0) - output).abs() < 1e-5);
        }
        assert_eq!(
            changes("wheels", &[0.0, 0.0], &[240.0, 0.0]),
            Some("colour.set.wheels.0=240.0000".to_owned())
        );
        assert_eq!(changes("basic", &[0.5], &[0.5]), None);
    }
}
