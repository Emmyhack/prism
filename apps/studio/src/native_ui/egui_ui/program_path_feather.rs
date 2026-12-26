//! The feather bar over a path mask (`docs/QUESTIONS.md`, "Compositing
//! (#505)"): with points selected, it sets the feather those points add to
//! the mask's own, softening their stretch of the edge. On a keyframed path
//! the change is a keyframe at the playhead, like moving a point.

use super::program_path_mask::selected_points;
use super::{Studio, theme};
use crate::i18n::{tr, tr_with};
use crate::native_ui::program_path_mask::PathOverlay;
use egui::{Rect, Ui, UiBuilder, vec2};
use prism_project::MAX_POINT_FEATHER;

impl Studio {
    /// The bar for the selected points of `overlay`.
    pub(super) fn point_feather_bar(&self, ui: &mut Ui, overlay: &PathOverlay, picture: Rect) {
        let selected = selected_points(ui, overlay);
        let Some(&first) = selected.first() else {
            return;
        };
        let Some(shown) = overlay.points.get(first).map(|point| point.feather) else {
            return;
        };
        // Below the shape bar, which a path of several shapes shows.
        let area = Rect::from_min_size(picture.left_top() + vec2(8.0, 92.0), vec2(260.0, 24.0));
        let id = ui.id().with("point-feather");
        ui.scope_builder(UiBuilder::new().max_rect(area), |ui| {
            ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                ui.label(
                    egui::RichText::new(if selected.len() == 1 {
                        tr("Point feather").into_owned()
                    } else {
                        tr_with("Feather of {} points", &selected.len().to_string())
                    })
                    .color(theme::TEXT)
                    .font(theme::font(11.0)),
                );
                // While dragging, the value lives here; it is saved once.
                let mut value = ui.data(|data| data.get_temp::<f32>(id)).unwrap_or(shown);
                let field = ui
                    .add(
                        egui::DragValue::new(&mut value)
                            .range(0.0..=MAX_POINT_FEATHER)
                            .speed(0.002)
                            .max_decimals(3),
                    )
                    .on_hover_text(tr(
                        "Softens the edge near the selected points, on top of the mask's Feather",
                    ));
                self.probe.borrow_mut().program_point_feather = Some(field.rect);
                if field.dragged() {
                    ui.data_mut(|data| data.insert_temp(id, value));
                    return;
                }
                ui.data_mut(|data| data.remove::<f32>(id));
                if (field.drag_stopped() || field.changed()) && (value - shown).abs() > f32::EPSILON
                {
                    let mut points = overlay.points.clone();
                    for index in &selected {
                        if let Some(point) = points.get_mut(*index) {
                            point.feather = value;
                        }
                    }
                    self.save_point_feather(overlay, &points);
                }
            });
        });
    }
}
