//! The selected clip's mask drawn over the Program picture, with handles
//! to move it and size it (`crate::native_ui::program_mask`).

use super::{Studio, theme};
use crate::native_ui::program_mask::{MaskOverlay, MaskShape, PictureMap, outline};
use egui::{Align2, CursorIcon, Pos2, Rect, Sense, Stroke, StrokeKind, Ui, pos2, vec2};

/// Handles as steps of the half size from the centre: the centre moves the
/// mask, the sides and corners size it about the centre.
const HANDLES: [(i8, i8); 9] = [
    (0, 0),
    (1, 0),
    (-1, 0),
    (0, 1),
    (0, -1),
    (1, 1),
    (-1, -1),
    (1, -1),
    (-1, 1),
];

/// A drag in progress: the handle, the shape when it began and the picture
/// point it began at.
#[derive(Clone, Copy)]
struct MaskDrag {
    handle: (i8, i8),
    start: MaskShape,
    press: (f64, f64),
}

impl MaskDrag {
    fn id() -> egui::Id {
        egui::Id::new("program-mask-drag")
    }

    /// The shape with the handle at picture point `to`.
    fn shape(self, to: (f64, f64)) -> MaskShape {
        let mut shape = self.start;
        #[allow(clippy::cast_possible_truncation)]
        if self.handle == (0, 0) {
            shape.center_x = (f64::from(self.start.center_x) + to.0 - self.press.0) as f32;
            shape.center_y = (f64::from(self.start.center_y) + to.1 - self.press.1) as f32;
        } else {
            if self.handle.0 != 0 {
                shape.width = (2.0 * (to.0 - f64::from(self.start.center_x)).abs()) as f32;
            }
            if self.handle.1 != 0 {
                shape.height = (2.0 * (to.1 - f64::from(self.start.center_y)).abs()) as f32;
            }
        }
        shape.clamped()
    }
}

/// Screen point for picture point `point`, with `picture` the picture's
/// onscreen bounds.
pub(super) fn on_screen(map: PictureMap, picture: Rect, point: (f64, f64)) -> Pos2 {
    let (x, y) = map.to_canvas(point.0, point.1);
    let (width, height) = map.canvas();
    #[allow(clippy::cast_possible_truncation)]
    pos2(
        picture.left() + (x / width) as f32 * picture.width(),
        picture.top() + (y / height) as f32 * picture.height(),
    )
}

/// Picture point under screen point `point`.
pub(super) fn in_picture(map: PictureMap, picture: Rect, point: Pos2) -> Option<(f64, f64)> {
    if picture.width() <= 0.0 || picture.height() <= 0.0 {
        return None;
    }
    let (width, height) = map.canvas();
    map.to_picture(
        f64::from((point.x - picture.left()) / picture.width()) * width,
        f64::from((point.y - picture.top()) / picture.height()) * height,
    )
}

fn handle_point(shape: MaskShape, (x, y): (i8, i8)) -> (f64, f64) {
    (
        f64::from(shape.center_x) + f64::from(x) * f64::from(shape.width) / 2.0,
        f64::from(shape.center_y) + f64::from(y) * f64::from(shape.height) / 2.0,
    )
}

const fn cursor((x, y): (i8, i8)) -> CursorIcon {
    match (x, y) {
        (0, 0) => CursorIcon::Move,
        (_, 0) => CursorIcon::ResizeHorizontal,
        (0, _) => CursorIcon::ResizeVertical,
        _ if x == y => CursorIcon::ResizeNwSe,
        _ => CursorIcon::ResizeNeSw,
    }
}

impl Studio {
    /// Draws the selected clip's mask over `picture` inside `well`.
    pub(super) fn program_mask_overlay(&self, ui: &Ui, well: Rect, picture: Option<Rect>) {
        self.probe.borrow_mut().program_mask_handles.clear();
        let Some(picture) = picture else {
            return;
        };
        let Some(overlay) = self.runtime.program_mask(&self.ui) else {
            ui.data_mut(|data| data.remove::<MaskDrag>(MaskDrag::id()));
            return;
        };
        let drag: Option<MaskDrag> = ui.data(|data| data.get_temp(MaskDrag::id()));
        let latest = ui.ctx().pointer_latest_pos();
        let shape = drag
            .zip(latest.and_then(|point| in_picture(overlay.map, picture, point)))
            .map_or(overlay.shape, |(drag, to)| drag.shape(to));
        let painter = ui.painter().with_clip_rect(well);
        let edge = |size: f32| -> Vec<Pos2> {
            outline(shape, overlay.roundness, size)
                .into_iter()
                .map(|point| on_screen(overlay.map, picture, point))
                .collect()
        };
        let colour = if overlay.keyframed {
            theme::TEXT_DIM
        } else {
            theme::ACCENT
        };
        painter.add(egui::Shape::closed_line(
            edge(1.0),
            Stroke::new(1.5, colour),
        ));
        let soft = overlay.feather.clamp(0.0, 1.0);
        if soft > 0.0 {
            painter.add(egui::Shape::closed_line(
                edge(1.0 - soft),
                Stroke::new(1.0, colour.gamma_multiply(0.5)),
            ));
        }
        if overlay.keyframed {
            painter.text(
                picture.left_top() + vec2(8.0, 8.0),
                Align2::LEFT_TOP,
                "Mask is keyframed: change it in Effect Controls",
                theme::font(10.0),
                theme::TEXT,
            );
            return;
        }
        self.mask_handles(ui, &overlay, picture, shape, drag);
    }

    fn mask_handles(
        &self,
        ui: &Ui,
        overlay: &MaskOverlay,
        picture: Rect,
        shape: MaskShape,
        drag: Option<MaskDrag>,
    ) {
        let painter = ui.painter();
        for handle in HANDLES {
            let centre = on_screen(overlay.map, picture, handle_point(shape, handle));
            let rect = Rect::from_center_size(centre, vec2(12.0, 12.0));
            self.probe.borrow_mut().program_mask_handles.push(rect);
            let response = ui
                .interact(rect, ui.id().with(("program-mask", handle)), Sense::drag())
                .on_hover_cursor(cursor(handle));
            if response.drag_started()
                && let Some(press) = response
                    .interact_pointer_pos()
                    .and_then(|point| in_picture(overlay.map, picture, point))
            {
                let start = MaskDrag {
                    handle,
                    start: overlay.shape,
                    press,
                };
                ui.data_mut(|data| data.insert_temp(MaskDrag::id(), start));
                self.ui.set_focused_panel("program".into());
            }
            if response.drag_stopped() && drag.is_some_and(|drag| drag.handle == handle) {
                ui.data_mut(|data| data.remove::<MaskDrag>(MaskDrag::id()));
                if shape != overlay.shape
                    && let Err(error) = self.runtime.apply_program_mask(&self.ui, overlay, shape)
                {
                    self.ui.set_feedback(error.into());
                }
            }
            let active = response.hovered() || drag.is_some_and(|drag| drag.handle == handle);
            let fill = if active {
                theme::ACCENT_HOVER
            } else {
                theme::ACCENT
            };
            if handle == (0, 0) {
                painter.circle(centre, 5.0, fill, Stroke::new(1.0, theme::ON_ACCENT));
            } else {
                let square = Rect::from_center_size(centre, vec2(7.0, 7.0));
                painter.rect_filled(square, 1.0, fill);
                painter.rect_stroke(
                    square,
                    1.0,
                    Stroke::new(1.0, theme::ON_ACCENT),
                    StrokeKind::Inside,
                );
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{MaskDrag, MaskShape};

    #[test]
    fn handles_move_and_size_the_mask_about_its_centre() {
        let start = MaskShape {
            center_x: 0.5,
            center_y: 0.5,
            width: 0.4,
            height: 0.4,
        };
        let moved = MaskDrag {
            handle: (0, 0),
            start,
            press: (0.5, 0.5),
        }
        .shape((0.6, 0.45));
        assert!((moved.center_x - 0.6).abs() < 1e-6 && (moved.center_y - 0.45).abs() < 1e-6);
        assert!((moved.width - 0.4).abs() < 1e-6);
        let side = MaskDrag {
            handle: (-1, 0),
            start,
            press: (0.3, 0.5),
        }
        .shape((0.1, 0.9));
        assert!((side.width - 0.8).abs() < 1e-6 && (side.height - 0.4).abs() < 1e-6);
        let corner = MaskDrag {
            handle: (1, 1),
            start,
            press: (0.7, 0.7),
        }
        .shape((0.8, 0.6));
        assert!((corner.width - 0.6).abs() < 1e-6 && (corner.height - 0.2).abs() < 1e-6);
        // A drag past the picture stops at the edge of the ranges.
        let far = MaskDrag {
            handle: (0, 0),
            start,
            press: (0.5, 0.5),
        }
        .shape((3.0, -2.0));
        assert!((far.center_x - 1.0).abs() < 1e-6 && far.center_y.abs() < 1e-6);
    }
}
