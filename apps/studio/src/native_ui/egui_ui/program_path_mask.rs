//! The selected clip's Path Mask drawn over the Program picture, with its
//! points and bezier handles (`crate::native_ui::program_path_mask`).

use super::program_mask::{in_picture, on_screen};
use super::{Studio, theme};
use crate::i18n::{en, tr};
use crate::native_ui::path_shapes::{insert_in_shape, remove_from_shape};
use crate::native_ui::program_path_mask::{
    Handle, PathOverlay, drag_handle, move_points, segment_point, toggle_corner,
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

/// A drag in progress: what it moves, the points when it began, and for a
/// point, every point that moves with it.
#[derive(Clone)]
struct PathDrag {
    grab: Grab,
    start: Vec<MaskPoint>,
    moving: Vec<usize>,
}

/// The points selected on one path, kept while that path keeps its clip,
/// place and number of points.
#[derive(Clone, Debug, PartialEq)]
struct Selection {
    path: (prism_core::ClipId, usize, usize),
    points: Vec<usize>,
}

impl Selection {
    fn id() -> egui::Id {
        egui::Id::new("program-path-selection")
    }

    /// The selected points of `overlay`'s path.
    fn of(ui: &Ui, overlay: &PathOverlay) -> Vec<usize> {
        ui.data(|data| data.get_temp::<Self>(Self::id()))
            .filter(|selection| selection.path == overlay.identity())
            .map(|selection| selection.points)
            .unwrap_or_default()
    }

    fn set(ui: &Ui, overlay: &PathOverlay, points: Vec<usize>) {
        select_points(ui, overlay.identity(), points);
    }
}

/// The selected points of `overlay`'s path.
pub(super) fn selected_points(ui: &Ui, overlay: &PathOverlay) -> Vec<usize> {
    Selection::of(ui, overlay)
}

/// Selects `points` of the path `path` names, as [`PathOverlay::identity`]
/// gives it, so a path just saved can show its new points selected.
pub(super) fn select_points(
    ui: &Ui,
    path: (prism_core::ClipId, usize, usize),
    mut points: Vec<usize>,
) {
    points.sort_unstable();
    points.dedup();
    let selection = Selection { path, points };
    ui.data_mut(|data| data.insert_temp(Selection::id(), selection));
}

/// Where a box selection began, on screen.
#[derive(Clone, Copy)]
struct BoxStart(Pos2);

impl BoxStart {
    fn id() -> egui::Id {
        egui::Id::new("program-path-box")
    }
}

impl PathDrag {
    fn id() -> egui::Id {
        egui::Id::new("program-path-drag")
    }

    /// The points with the grabbed part at picture point `to`.
    fn points(&self, to: (f64, f64)) -> Vec<MaskPoint> {
        match self.grab {
            Grab::Point(index, (dx, dy)) => {
                let at = self.start.get(index).map_or((0.0, 0.0), picture_point);
                let by = (to.0 - dx - at.0, to.1 - dy - at.1);
                move_points(&self.start, &self.moving, by)
            }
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
    // Each shape's curves close on its own first point.
    for range in overlay.ranges() {
        let Some(own) = points.get(range.clone()) else {
            continue;
        };
        for local in 0..own.len() {
            for step in 1..EDGE_SAMPLES {
                let t = f64::from(step) / f64::from(EDGE_SAMPLES);
                let Some(place) = segment_point(own, local, t) else {
                    continue;
                };
                let spot = on_screen(overlay.map, picture, place);
                let distance = spot.distance(pointer);
                if best.is_none_or(|(nearest, ..)| distance < nearest) {
                    best = Some((distance, range.start + local, t, spot));
                }
            }
        }
    }
    best.filter(|(distance, ..)| *distance <= EDGE_REACH)
        .map(|(_, index, t, spot)| (index, t, spot))
}

impl Studio {
    /// Draws the selected clip's Path Mask over `picture` inside `well`.
    pub(super) fn program_path_overlay(&self, ui: &mut Ui, well: Rect, picture: Option<Rect>) {
        {
            let mut probe = self.probe.borrow_mut();
            probe.program_path_points.clear();
            probe.program_path_handles.clear();
            probe.program_path_add = None;
            probe.program_path_selected = 0;
            probe.program_shape_modes.clear();
            probe.program_shape_remove = None;
            probe.program_point_feather = None;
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
        // Each shape is its own closed outline.
        for shape in overlay.ranges() {
            let Some(shape_points) = points.get(shape) else {
                continue;
            };
            let edge: Vec<Pos2> = flatten_path(shape_points, 24)
                .into_iter()
                .map(|point| on_screen(overlay.map, picture, point))
                .collect();
            painter.add(egui::Shape::closed_line(edge, Stroke::new(1.5, colour)));
        }
        let hint = if overlay.keyframed {
            en(
                "Points are keyframed: drags set a keyframe at the playhead · \
             double-click a point for corner or smooth",
            )
        } else {
            en(
                "Drag points and handles · shift-click or drag a box to select several, \
             then drag one to move them all · click the edge to add a point · \
             double-click a point for corner or smooth · right-click to remove · \
             select a shape's point to set how it combines",
            )
        };
        // Wrapped to the picture, which may be narrower than the line.
        let help = painter.layout(
            tr(hint).into_owned(),
            theme::font(10.0),
            theme::TEXT,
            (picture.width() - 16.0).max(80.0),
        );
        let corner = picture.left_bottom() + vec2(8.0, -8.0 - help.size().y);
        painter.galley(corner, help, theme::TEXT);
        // A box drag on the picture selects points; when the picture is
        // zoomed past the monitor, dragging it pans instead.
        let fits = picture.width() <= well.width() + 0.5 && picture.height() <= well.height() + 0.5;
        if fits && drag.is_none() {
            self.path_box_select(ui, &overlay, picture, &points);
        }
        // A keyframed path, or one of several shapes, keeps its number of
        // points.
        if drag.is_none()
            && overlay.can_change_count()
            && let Some(pointer) = latest.filter(|pointer| picture.contains(*pointer))
        {
            self.path_edge_add(ui, &overlay, picture, pointer);
        }
        // Under the points, so a point the bar covers can still be reached.
        if drag.is_none() {
            self.shape_bar(ui, &overlay, picture);
            self.point_feather_bar(ui, &overlay, picture);
        }
        self.path_handles(ui, &overlay, picture, &points, drag.as_ref());
        self.path_points(ui, &overlay, picture, &points, drag.as_ref());
    }

    /// Selects the points inside a box dragged on the picture (adding to the
    /// selection with Shift); a click on the picture clears the selection.
    fn path_box_select(&self, ui: &Ui, overlay: &PathOverlay, picture: Rect, points: &[MaskPoint]) {
        let response = ui.interact(
            picture,
            ui.id().with("program-path-box"),
            Sense::click_and_drag(),
        );
        if response.clicked() || response.drag_started() {
            self.ui.set_focused_panel("program".into());
        }
        if response.clicked() && !ui.input(|input| input.modifiers.shift) {
            Selection::set(ui, overlay, Vec::new());
        }
        if response.drag_started()
            && let Some(origin) = ui
                .input(|input| input.pointer.press_origin())
                .or_else(|| response.interact_pointer_pos())
        {
            ui.data_mut(|data| data.insert_temp(BoxStart::id(), BoxStart(origin)));
        }
        let Some(BoxStart(origin)) = ui.data(|data| data.get_temp::<BoxStart>(BoxStart::id()))
        else {
            return;
        };
        let Some(corner) = response
            .interact_pointer_pos()
            .or_else(|| ui.ctx().pointer_latest_pos())
        else {
            return;
        };
        let area = Rect::from_two_pos(origin, corner);
        let paint = ui.painter().with_clip_rect(picture);
        paint.rect_filled(area, 0.0, theme::ACCENT.gamma_multiply(0.12));
        paint.rect_stroke(
            area,
            0.0,
            Stroke::new(1.0, theme::ACCENT_HOVER),
            StrokeKind::Inside,
        );
        if response.drag_stopped() || !response.dragged() {
            ui.data_mut(|data| data.remove::<BoxStart>(BoxStart::id()));
        }
        if response.drag_stopped() {
            let inside = points.iter().enumerate().filter_map(|(index, point)| {
                area.contains(on_screen(overlay.map, picture, picture_point(point)))
                    .then_some(index)
            });
            let mut chosen: Vec<usize> = if ui.input(|input| input.modifiers.shift) {
                Selection::of(ui, overlay)
            } else {
                Vec::new()
            };
            chosen.extend(inside);
            Selection::set(ui, overlay, chosen);
        }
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
            .on_hover_text(tr("Add a point"));
        ui.painter()
            .circle_stroke(spot, 4.0, Stroke::new(1.0, theme::ACCENT_HOVER));
        if response.clicked()
            && let Some((points, shapes)) =
                insert_in_shape(&overlay.points, &overlay.shapes, index, t)
        {
            self.save_shapes(overlay, Some(&points), &shapes, "Add mask point");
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
        let selected = Selection::of(ui, overlay);
        self.probe.borrow_mut().program_path_selected = selected.len();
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
            if response.clicked() && !response.double_clicked() {
                let mut chosen = Selection::of(ui, overlay);
                if ui.input(|input| input.modifiers.shift) {
                    if let Some(at) = chosen.iter().position(|chosen| *chosen == index) {
                        chosen.remove(at);
                    } else {
                        chosen.push(index);
                    }
                } else {
                    chosen = vec![index];
                }
                Selection::set(ui, overlay, chosen);
            }
            if response.double_clicked() {
                // Its neighbours are those of its own shape.
                let shape = overlay.shape_of(index);
                let mut points = overlay.points.clone();
                if let Some(own) = overlay.points.get(shape.clone()) {
                    let changed = toggle_corner(own, index - shape.start);
                    points.splice(shape, changed);
                }
                self.save_path(overlay, &points, "Change mask point");
            } else if response.secondary_clicked() && !overlay.can_change_count() {
                self.ui.set_feedback(
                    "The path's points are keyframed, so points cannot be removed".into(),
                );
            } else if response.secondary_clicked() {
                match remove_from_shape(&overlay.points, &overlay.shapes, index) {
                    Some((points, shapes)) => {
                        self.save_shapes(overlay, Some(&points), &shapes, "Remove mask point");
                    }
                    None => self
                        .ui
                        .set_feedback("Each shape of a path mask needs at least 3 points".into()),
                }
            }
            let active = response.hovered()
                || drag.is_some_and(|drag| matches!(drag.grab, Grab::Point(at, _) if at == index));
            let chosen = selected.contains(&index);
            let square =
                Rect::from_center_size(centre, vec2(7.0, 7.0) * if chosen { 1.4 } else { 1.0 });
            painter.rect_filled(
                square,
                1.0,
                if chosen {
                    theme::ACCENT_TEXT
                } else if active {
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
            let moving = match grab {
                Grab::Point(index, _) => {
                    let selected = Selection::of(ui, overlay);
                    if selected.contains(&index) {
                        selected
                    } else {
                        Selection::set(ui, overlay, vec![index]);
                        vec![index]
                    }
                }
                Grab::Handle(..) => Vec::new(),
            };
            let start = PathDrag {
                grab,
                start: overlay.points.clone(),
                moving,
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
                        Grab::Point(..) if held.moving.len() > 1 => en("Move mask points"),
                        Grab::Point(..) => en("Move mask point"),
                        Grab::Handle(..) => en("Adjust mask handle"),
                    };
                    self.save_path(overlay, &points, label);
                }
            }
        }
    }

    /// Stores new `shapes` (and `points`, unless only a mode changed) for
    /// the path `overlay` shows; the selection is dropped, as its points
    /// may have moved.
    pub(super) fn save_shapes(
        &self,
        overlay: &PathOverlay,
        points: Option<&[MaskPoint]>,
        shapes: &[(usize, prism_project::ShapeMode)],
        label: &str,
    ) {
        if let Err(error) =
            self.runtime
                .apply_path_shapes(&self.ui, overlay.target(), points, shapes, label)
        {
            self.ui.set_feedback(error.into());
        }
    }

    /// Stores `points`, whose feathers changed, for the path `overlay`
    /// shows.
    pub(super) fn save_point_feather(&self, overlay: &PathOverlay, points: &[MaskPoint]) {
        self.save_path(overlay, points, "Set point feather");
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
