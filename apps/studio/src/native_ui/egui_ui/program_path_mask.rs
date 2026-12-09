//! The selected clip's Path Mask drawn over the Program picture, with its
//! points and bezier handles (`crate::native_ui::program_path_mask`).

use super::program_mask::{in_picture, on_screen};
use super::{Studio, theme};
use crate::native_ui::program_path_mask::{
    Handle, PathOverlay, drag_handle, insert_point, move_point, remove_point, segment_point,
    toggle_corner,
};
use egui::{CursorIcon, Pos2, Rect, Sense, Stroke, StrokeKind, Ui, vec2};
use prism_project::{MaskPoint, flatten_path};

/// How near the pointer must be to the edge to offer a new point there.
const EDGE_REACH: f32 = 8.0;

/// Samples per curve when finding the nearest place on the edge.
const EDGE_SAMPLES: u32 = 32;

/// What a drag moves.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Grab {
    /// A point, held at an offset from where it sits.
    Point(usize, (f64, f64)),
    Handle(usize, Handle),
}

/// A drag in progress: what it moves and the points when it began.
#[derive(Clone)]
struct PathDrag {
    grab: Grab,
    start: Vec<MaskPoint>,
}

impl PathDrag {
    fn id() -> egui::Id {
        egui::Id::new("program-path-drag")
    }

    /// The points with the grabbed part at picture point `to`.
    fn points(&self, to: (f64, f64)) -> Vec<MaskPoint> {
        match self.grab {
            Grab::Point(index, (dx, dy)) => move_point(&self.start, index, (to.0 - dx, to.1 - dy)),
            Grab::Handle(index, which) => drag_handle(&self.start, index, which, to),
        }
    }
}

fn picture_point(point: &MaskPoint) -> (f64, f64) {
    (f64::from(point.x), f64::from(point.y))
}

fn handle_end(point: &MaskPoint, which: Handle) -> Option<(f64, f64)> {
    let (x, y) = match which {
        Handle::In => (point.in_x, point.in_y),
        Handle::Out => (point.out_x, point.out_y),
    };
    (x != 0.0 || y != 0.0).then(|| (f64::from(point.x + x), f64::from(point.y + y)))
}

/// The curve and place along it nearest to screen point `pointer`, with
/// that place on screen, when within [`EDGE_REACH`].
fn nearest_edge(
    overlay: &PathOverlay,
    points: &[MaskPoint],
    picture: Rect,
    pointer: Pos2,
) -> Option<(usize, f64, Pos2)> {
    let mut best: Option<(f32, usize, f64, Pos2)> = None;
    for index in 0..points.len() {
        for step in 1..EDGE_SAMPLES {
            let t = f64::from(step) / f64::from(EDGE_SAMPLES);
            let Some(place) = segment_point(points, index, t) else {
                continue;
            };
            let spot = on_screen(overlay.map, picture, place);
            let distance = spot.distance(pointer);
            if best.is_none_or(|(nearest, ..)| distance < nearest) {
                best = Some((distance, index, t, spot));
            }
        }
    }
    best.filter(|(distance, ..)| *distance <= EDGE_REACH)
        .map(|(_, index, t, spot)| (index, t, spot))
}

impl Studio {
    /// Draws the selected clip's Path Mask over `picture` inside `well`.
    pub(super) fn program_path_overlay(&self, ui: &Ui, well: Rect, picture: Option<Rect>) {
        {
            let mut probe = self.probe.borrow_mut();
            probe.program_path_points.clear();
            probe.program_path_handles.clear();
            probe.program_path_add = None;
        }
        let overlay = picture.and_then(|_| self.runtime.program_path_mask(&self.ui));
        let (Some(picture), Some(overlay)) = (picture, overlay) else {
            ui.data_mut(|data| data.remove::<PathDrag>(PathDrag::id()));
            return;
        };
        let drag: Option<PathDrag> = ui.data(|data| data.get_temp(PathDrag::id()));
        let latest = ui.ctx().pointer_latest_pos();
        let points = drag
            .as_ref()
            .zip(latest.and_then(|point| in_picture(overlay.map, picture, point)))
            .map_or_else(|| overlay.points.clone(), |(drag, to)| drag.points(to));
        let painter = ui.painter().with_clip_rect(well);
        let colour = theme::ACCENT;
        let edge: Vec<Pos2> = flatten_path(&points, 24)
            .into_iter()
            .map(|point| on_screen(overlay.map, picture, point))
            .collect();
        painter.add(egui::Shape::closed_line(edge, Stroke::new(1.5, colour)));
        let hint = if overlay.keyframed {
            "Points are keyframed: drags set a keyframe at the playhead · \
             double-click a point for corner or smooth"
        } else {
            "Drag points and handles · click the edge to add a point · \
             double-click a point for corner or smooth · right-click to remove"
        };
        // Wrapped to the picture, which may be narrower than the line.
        let help = painter.layout(
            hint.to_owned(),
            theme::font(10.0),
            theme::TEXT,
            (picture.width() - 16.0).max(80.0),
        );
        let corner = picture.left_bottom() + vec2(8.0, -8.0 - help.size().y);
        painter.galley(corner, help, theme::TEXT);
        // A keyframed path keeps its number of points.
        if drag.is_none()
            && !overlay.keyframed
            && let Some(pointer) = latest.filter(|pointer| picture.contains(*pointer))
        {
            self.path_edge_add(ui, &overlay, picture, pointer);
        }
        self.path_handles(ui, &overlay, picture, &points, drag.as_ref());
        self.path_points(ui, &overlay, picture, &points, drag.as_ref());
    }

    /// Offers a new point on the edge under the pointer.
    fn path_edge_add(&self, ui: &Ui, overlay: &PathOverlay, picture: Rect, pointer: Pos2) {
        let near_point = overlay.points.iter().any(|point| {
            on_screen(overlay.map, picture, picture_point(point)).distance(pointer) < 10.0
        });
        let Some((index, t, spot)) = nearest_edge(overlay, &overlay.points, picture, pointer)
            .filter(|_| !near_point && overlay.points.len() < prism_project::MAX_MASK_POINTS)
        else {
            return;
        };
        let rect = Rect::from_center_size(spot, vec2(12.0, 12.0));
        self.probe.borrow_mut().program_path_add = Some(rect);
        let response = ui
            .interact(rect, ui.id().with("program-path-add"), Sense::click())
            .on_hover_cursor(CursorIcon::Crosshair)
            .on_hover_text("Add a point");
        ui.painter()
            .circle_stroke(spot, 4.0, Stroke::new(1.0, theme::ACCENT_HOVER));
        if response.clicked()
            && let Some(points) = insert_point(&overlay.points, index, t)
        {
            self.save_path(overlay, &points, "Add mask point");
        }
    }

    fn path_handles(
        &self,
        ui: &Ui,
        overlay: &PathOverlay,
        picture: Rect,
        points: &[MaskPoint],
        drag: Option<&PathDrag>,
    ) {
        let painter = ui.painter();
        for (index, point) in points.iter().enumerate() {
            let anchor = on_screen(overlay.map, picture, picture_point(point));
            for which in [Handle::In, Handle::Out] {
                let Some(end) = handle_end(point, which) else {
                    continue;
                };
                let end = on_screen(overlay.map, picture, end);
                painter.line_segment([anchor, end], Stroke::new(1.0, theme::ACCENT_TEXT));
                let rect = Rect::from_center_size(end, vec2(10.0, 10.0));
                self.probe.borrow_mut().program_path_handles.push(rect);
                let response = ui
                    .interact(
                        rect,
                        ui.id()
                            .with(("program-path-handle", index, which == Handle::In)),
                        Sense::drag(),
                    )
                    .on_hover_cursor(CursorIcon::Grab);
                self.path_drag(
                    ui,
                    overlay,
                    picture,
                    &response,
                    Grab::Handle(index, which),
                    drag,
                );
                let active = response.hovered()
                    || drag.is_some_and(|drag| drag.grab == Grab::Handle(index, which));
                painter.circle(
                    end,
                    3.5,
                    if active {
                        theme::ACCENT_HOVER
                    } else {
                        theme::ACCENT_TEXT
                    },
                    Stroke::new(1.0, theme::ON_ACCENT),
                );
            }
        }
    }

    fn path_points(
        &self,
        ui: &Ui,
        overlay: &PathOverlay,
        picture: Rect,
        points: &[MaskPoint],
        drag: Option<&PathDrag>,
    ) {
        let painter = ui.painter();
        for (index, point) in points.iter().enumerate() {
            let centre = on_screen(overlay.map, picture, picture_point(point));
            let rect = Rect::from_center_size(centre, vec2(12.0, 12.0));
            self.probe.borrow_mut().program_path_points.push(rect);
            let response = ui
                .interact(
                    rect,
                    ui.id().with(("program-path-point", index)),
                    Sense::click_and_drag(),
                )
                .on_hover_cursor(CursorIcon::Move);
            let offset = response
                .interact_pointer_pos()
                .and_then(|pointer| in_picture(overlay.map, picture, pointer))
                .map_or((0.0, 0.0), |pressed| {
                    let at = picture_point(&overlay.points[index.min(overlay.points.len() - 1)]);
                    (pressed.0 - at.0, pressed.1 - at.1)
                });
            self.path_drag(
                ui,
                overlay,
                picture,
                &response,
                Grab::Point(index, offset),
                drag,
            );
            if response.double_clicked() {
                self.save_path(
                    overlay,
                    &toggle_corner(&overlay.points, index),
                    "Change mask point",
                );
            } else if response.secondary_clicked() {
                match remove_point(&overlay.points, index) {
                    Some(points) => self.save_path(overlay, &points, "Remove mask point"),
                    None => self
                        .ui
                        .set_feedback("A path mask needs at least 3 points".into()),
                }
            }
            let active = response.hovered()
                || drag.is_some_and(|drag| matches!(drag.grab, Grab::Point(at, _) if at == index));
            let square = Rect::from_center_size(centre, vec2(7.0, 7.0));
            painter.rect_filled(
                square,
                1.0,
                if active {
                    theme::ACCENT_HOVER
                } else {
                    theme::ACCENT
                },
            );
            painter.rect_stroke(
                square,
                1.0,
                Stroke::new(1.0, theme::ON_ACCENT),
                StrokeKind::Inside,
            );
        }
    }

    /// Starts and finishes a drag of `grab` through `response`.
    fn path_drag(
        &self,
        ui: &Ui,
        overlay: &PathOverlay,
        picture: Rect,
        response: &egui::Response,
        grab: Grab,
        drag: Option<&PathDrag>,
    ) {
        if response.drag_started() {
            let start = PathDrag {
                grab,
                start: overlay.points.clone(),
            };
            ui.data_mut(|data| data.insert_temp(PathDrag::id(), start));
            self.ui.set_focused_panel("program".into());
        }
        let same = |held: &PathDrag| match (held.grab, grab) {
            (Grab::Point(a, _), Grab::Point(b, _)) => a == b,
            (held, grab) => held == grab,
        };
        if response.drag_stopped()
            && let Some(held) = drag.filter(|held| same(held))
        {
            ui.data_mut(|data| data.remove::<PathDrag>(PathDrag::id()));
            let to = response
                .interact_pointer_pos()
                .or_else(|| ui.ctx().pointer_latest_pos())
                .and_then(|pointer| in_picture(overlay.map, picture, pointer));
            if let Some(to) = to {
                let points = held.points(to);
                if points != overlay.points {
                    let label = match grab {
                        Grab::Point(..) => "Move mask point",
                        Grab::Handle(..) => "Adjust mask handle",
                    };
                    self.save_path(overlay, &points, label);
                }
            }
        }
    }

    fn save_path(&self, overlay: &PathOverlay, points: &[MaskPoint], label: &str) {
        if let Err(error) = self
            .runtime
            .apply_program_path(&self.ui, overlay, points, label)
        {
            self.ui.set_feedback(error.into());
        }
    }
}
