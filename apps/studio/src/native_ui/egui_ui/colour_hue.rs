//! The Colour panel's Hue/Saturation section: hue, saturation and
//! luminance changes for six colour ranges, drawn as Hue-vs-Hue,
//! Hue-vs-Saturation and Hue-vs-Luminance graphs over a hue strip. It edits
//! the clip's Hue/Saturation effect through `colour.set.huesat`; a drag
//! shows at once and is committed on release.

use super::colour::{memory_id, pending, set_pending};
use super::widgets::Action;
use super::{Studio, theme};
use crate::i18n::{en, tr};
use crate::native_ui::toolkit::Model;
use egui::{Color32, Pos2, Rect, Sense, Stroke, Ui, pos2, vec2};

/// The graphs: label, first value index, and the value one graph unit is.
const MODES: [(&str, usize, f32); 3] = [
    (en("Hue"), 0, 180.0),
    (en("Saturation"), 6, 1.0),
    (en("Luminance"), 12, 1.0),
];

impl Studio {
    pub(super) fn hue_saturation_section(&self, ui: &mut Ui) {
        self.section_heading(ui, "Hue/Saturation", "huesat");
        let stored: Vec<f32> = self.ui.get_colour_huesat().iter().collect();
        if stored.len() != 18 {
            return;
        }
        let mode_id = memory_id("huesat-mode");
        let mode = ui.data(|data| data.get_temp::<usize>(mode_id)).unwrap_or(1);
        let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), 26.0), Sense::hover());
        for (index, (name, _, _)) in (0..).zip(MODES) {
            #[allow(clippy::cast_precision_loss)]
            let slot = Rect::from_min_size(
                pos2(row.left() + index as f32 * 92.0, row.top()),
                vec2(88.0, 26.0),
            );
            if Action::new(name)
                .active(mode == index)
                .quiet()
                .show_at(ui, &self.icons, slot)
                .clicked()
            {
                ui.data_mut(|data| data.insert_temp(mode_id, index));
            }
        }
        let (_, first, unit) = MODES[mode.min(2)];
        let mut values = pending(ui, "huesat").unwrap_or_else(|| stored.clone());
        let width = ui.available_width().min(360.0);
        let (graph, response) = ui.allocate_exact_size(vec2(width, 140.0), Sense::click_and_drag());
        super::widgets::describe(&response, egui::WidgetType::Other, "Hue curves");
        let plot = Rect::from_min_max(graph.min, pos2(graph.right(), graph.bottom() - 14.0));
        let handle_id = memory_id("huesat-handle");
        if (response.drag_started() || response.clicked() || response.double_clicked())
            && let Some(pointer) = response.interact_pointer_pos()
        {
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
            let handle = (((pointer.x - plot.left()) / plot.width() * 6.0)
                .floor()
                .clamp(0.0, 5.0)) as usize;
            ui.data_mut(|data| data.insert_temp(handle_id, handle));
        }
        if let (Some(handle), Some(pointer)) = (
            ui.data(|data| data.get_temp::<usize>(handle_id)),
            response.interact_pointer_pos(),
        ) {
            if response.double_clicked() {
                values[first + handle] = 0.0;
                set_pending(ui, "huesat", Some(values.clone()));
            } else if response.is_pointer_button_down_on() || response.clicked() {
                let fraction =
                    ((plot.center().y - pointer.y) / (plot.height() / 2.0)).clamp(-1.0, 1.0);
                values[first + handle] = (fraction * unit * 100.0).round() / 100.0;
                set_pending(ui, "huesat", Some(values.clone()));
            }
        }
        // From the keyboard, Left and Right choose a colour's point and Up
        // and Down move it a hundredth of the range; Home puts it back.
        let chosen_id = memory_id("huesat-chosen");
        let mut chosen = ui
            .data(|data| data.get_temp::<usize>(chosen_id))
            .unwrap_or(0);
        if let Some(nudge) = super::widgets::nudge(ui, &response) {
            chosen = super::widgets::step_index(chosen, nudge.x, 5);
            ui.data_mut(|data| data.insert_temp(chosen_id, chosen));
            if nudge.reset || nudge.y != 0.0 {
                values[first + chosen] = if nudge.reset {
                    0.0
                } else {
                    let moved = values[first + chosen] + nudge.y * unit / 100.0;
                    (moved.clamp(-unit, unit) * 100.0).round() / 100.0
                };
                self.commit_now(ui, "huesat", &stored, &values);
            }
        }
        paint(ui, plot, graph, &values[first..first + 6], unit);
        if response.has_focus() {
            #[allow(clippy::cast_precision_loss)]
            let x = plot.left() + (chosen as f32 + 0.5) / 6.0 * plot.width();
            let y = plot.center().y
                - (values[first + chosen] / unit).clamp(-1.0, 1.0) * plot.height() / 2.0;
            ui.painter()
                .circle_stroke(pos2(x, y), 8.0, Stroke::new(2.0, theme::ACCENT_TEXT));
        }
        let response = response.on_hover_text(tr(
            "Drag a colour's point up or down; double-click it to put it back. \
             Hue shifts up to 180°; saturation and luminance change by up to 100%.",
        ));
        if response.drag_stopped() || response.clicked() {
            ui.data_mut(|data| data.remove::<usize>(handle_id));
        }
        self.finish(ui, &response, "huesat", &stored);
    }
}

/// The graph: its well, centre line, hue strip and six points.
fn paint(ui: &Ui, plot: Rect, graph: Rect, values: &[f32], unit: f32) {
    #[allow(clippy::cast_precision_loss)]
    let x_of = |index: usize| plot.left() + (index as f32 + 0.5) / 6.0 * plot.width();
    let y_of = |value: f32| plot.center().y - (value / unit).clamp(-1.0, 1.0) * plot.height() / 2.0;
    let painter = ui.painter();
    painter.rect_filled(plot, 2.0, theme::WELL);
    painter.line_segment(
        [
            pos2(plot.left(), plot.center().y),
            pos2(plot.right(), plot.center().y),
        ],
        Stroke::new(1.0, theme::border()),
    );
    // The hue strip under the graph: each range's colour.
    let strip = Rect::from_min_max(pos2(graph.left(), plot.bottom() + 4.0), graph.max);
    let mut mesh = egui::Mesh::default();
    for step in 0..=36_u16 {
        let turn = f32::from(step) / 36.0;
        let colour: Color32 = egui::ecolor::Hsva::new(turn, 0.7, 0.8, 1.0).into();
        let x = strip.left() + turn * strip.width();
        mesh.colored_vertex(pos2(x, strip.top()), colour);
        mesh.colored_vertex(pos2(x, strip.bottom()), colour);
        if step > 0 {
            let base = u32::from(step) * 2;
            mesh.add_triangle(base - 2, base - 1, base);
            mesh.add_triangle(base - 1, base, base + 1);
        }
    }
    painter.add(egui::Shape::mesh(mesh));
    let points: Vec<Pos2> = (0..6)
        .map(|index| pos2(x_of(index), y_of(values[index])))
        .collect();
    painter.add(egui::Shape::line(
        points.clone(),
        Stroke::new(2.0, theme::TEXT_STRONG),
    ));
    for (index, point) in points.into_iter().enumerate() {
        #[allow(clippy::cast_precision_loss)]
        let colour: Color32 = egui::ecolor::Hsva::new(index as f32 / 6.0, 0.8, 0.9, 1.0).into();
        painter.circle_filled(point, 5.0, colour);
        painter.circle_stroke(point, 5.0, Stroke::new(1.0, theme::WELL));
    }
}
