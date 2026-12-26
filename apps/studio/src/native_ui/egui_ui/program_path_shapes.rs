//! The shape bar over a path mask of several shapes
//! (`crate::native_ui::path_shapes`): when the selected points all belong
//! to one shape, it names the shape, sets how it combines with the shapes
//! before it, and removes it.

use super::program_path_mask::selected_points;
use super::{Studio, theme};
use crate::i18n::{en, tr, tr_args};
use crate::native_ui::path_shapes::{remove_shape, set_mode, shape_index};
use crate::native_ui::program_path_mask::PathOverlay;
use egui::{Rect, Ui, UiBuilder, vec2};
use prism_project::ShapeMode;

impl Studio {
    /// The bar for the shape the selected points of `overlay` belong to.
    pub(super) fn shape_bar(&self, ui: &mut Ui, overlay: &PathOverlay, picture: Rect) {
        if overlay.shapes.len() < 2 {
            return;
        }
        let selected = selected_points(ui, overlay);
        let mut shapes = selected
            .iter()
            .map(|index| shape_index(&overlay.shapes, *index));
        let Some(Some(which)) = shapes.next() else {
            return;
        };
        if shapes.any(|other| other != Some(which)) {
            return;
        }
        let Some(&(_, current)) = overlay.shapes.get(which) else {
            return;
        };
        let area = Rect::from_min_size(picture.left_top() + vec2(8.0, 64.0), vec2(360.0, 24.0));
        ui.scope_builder(UiBuilder::new().max_rect(area), |ui| {
            ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                ui.label(
                    egui::RichText::new(tr_args(
                        "Shape {} of {}",
                        &[&(which + 1).to_string(), &overlay.shapes.len().to_string()],
                    ))
                    .color(theme::TEXT)
                    .font(theme::font(11.0)),
                );
                for mode in ShapeMode::ALL {
                    let button = ui
                        .add_enabled(
                            which > 0,
                            egui::Button::selectable(current == mode, tr(mode_label(mode))),
                        )
                        .on_hover_text(tr(mode_help(mode)))
                        .on_disabled_hover_text(tr("The first shape always adds"));
                    self.probe
                        .borrow_mut()
                        .program_shape_modes
                        .push(button.rect);
                    if button.clicked()
                        && mode != current
                        && let Some(shapes) = set_mode(&overlay.shapes, which, mode)
                    {
                        self.save_shapes(overlay, None, &shapes, "Set mask shape mode");
                    }
                }
                let remove = ui
                    .add_enabled(!overlay.keyframed, egui::Button::new(tr("Remove Shape")))
                    .on_hover_text(tr("Remove this shape and its points"))
                    .on_disabled_hover_text(tr(
                        "The path's points are keyframed, so shapes cannot be removed",
                    ));
                self.probe.borrow_mut().program_shape_remove = Some(remove.rect);
                if remove.clicked()
                    && let Some((points, shapes)) =
                        remove_shape(&overlay.points, &overlay.shapes, which)
                {
                    self.save_shapes(overlay, Some(&points), &shapes, "Remove mask shape");
                }
            });
        });
    }
}

/// The button for `mode`.
fn mode_label(mode: ShapeMode) -> &'static str {
    match mode {
        ShapeMode::Add => en("Add"),
        ShapeMode::Subtract => en("Subtract"),
        ShapeMode::Intersect => en("Intersect"),
    }
}

/// What a shape combining by `mode` does.
fn mode_help(mode: ShapeMode) -> &'static str {
    match mode {
        ShapeMode::Add => en("Show the picture inside this shape too"),
        ShapeMode::Subtract => en("Cut this shape out of the shapes before it"),
        ShapeMode::Intersect => en("Keep only where this shape overlaps the shapes before it"),
    }
}
