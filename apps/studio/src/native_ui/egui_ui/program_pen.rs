//! Drawing a path mask point by point on the Program picture
//! (`crate::native_ui::program_pen`): the Draw Mask and Add Shape buttons,
//! the path while it is drawn, and the keys that finish, shorten or cancel
//! it.

use super::program_mask::{in_picture, on_screen};
use super::program_path_mask::select_points;
use super::{Studio, theme};
use crate::i18n::{en, tr, tr_args, tr_with};
use crate::native_ui::path_shapes::ranges;
use crate::native_ui::program_path_mask::segment_point;
use crate::native_ui::program_pen::{PenTarget, corner_at, pulled_point};
use egui::{CursorIcon, Key, Pos2, Rect, Sense, Stroke, StrokeKind, Ui, UiBuilder, pos2, vec2};
use prism_commands::ClipRef;
use prism_project::{MIN_MASK_POINTS, MaskPoint, flatten_path};

/// How near the first point a click must land to close the path.
const CLOSE_REACH: f32 = 8.0;

/// A drag shorter than this, on screen, places a corner.
const PULL_MIN: f32 = 3.0;

/// Line pieces per curve while drawing.
const CURVE_STEPS: u32 = 24;

/// A path being drawn on one clip.
#[derive(Clone, Debug)]
pub(super) struct Pen {
    clip: ClipRef,
    points: Vec<MaskPoint>,
    /// Where the drag that will place the next point began, on screen.
    pressed: Option<Pos2>,
    /// The drawing becomes a further shape of the clip's Path Mask.
    adding: bool,
    /// Enter finished the drawing; it is saved on the next frame.
    finished: bool,
}

fn picture_point(point: &MaskPoint) -> (f64, f64) {
    (f64::from(point.x), f64::from(point.y))
}

impl Studio {
    /// Whether a path is being drawn, so the other monitor overlays stand
    /// aside.
    pub(super) fn pen_drawing(&self) -> bool {
        self.pen.borrow().is_some()
    }

    /// The Draw Mask button over `picture`, or the path being drawn.
    pub(super) fn program_pen(&self, ui: &mut Ui, well: Rect, picture: Option<Rect>) {
        {
            let mut probe = self.probe.borrow_mut();
            probe.program_pen = None;
            probe.program_pen_add_shape = None;
            probe.program_pen_points.clear();
        }
        let target = picture.and_then(|_| self.runtime.pen_target(&self.ui));
        let (Some(picture), Some(target)) = (picture, target) else {
            *self.pen.borrow_mut() = None;
            return;
        };
        // A drawing belongs to its clip; selecting another ends it.
        let pen = self
            .pen
            .borrow()
            .clone()
            .filter(|pen| pen.clip == target.clip);
        if let Some(mut pen) = pen {
            let finished = self.pen_draw(ui, well, picture, &target, &mut pen);
            *self.pen.borrow_mut() = (!finished).then_some(pen);
        } else if self.ui.get_active_tool().as_str() == "P"
            && target.refusal().is_none()
            && target.add_refusal().is_none()
        {
            *self.pen.borrow_mut() = Some(Pen {
                clip: target.clip,
                points: Vec::new(),
                pressed: None,
                adding: target.path.is_some(),
                finished: false,
            });
        } else {
            *self.pen.borrow_mut() = None;
            self.pen_button(ui, picture, &target);
        }
    }

    fn pen_button(&self, ui: &mut Ui, picture: Rect, target: &PenTarget) {
        let area = Rect::from_min_size(picture.left_top() + vec2(8.0, 8.0), vec2(260.0, 24.0));
        ui.scope_builder(UiBuilder::new().max_rect(area), |ui| {
            ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                let label = if target.path.is_some() {
                    en("Redraw Mask")
                } else {
                    en("Draw Mask")
                };
                let button = ui
                    .add_enabled(target.refusal().is_none(), egui::Button::new(tr(label)))
                    .on_hover_text(tr(
                        "Draw a path mask point by point: click for a corner, drag for a curve",
                    ))
                    .on_disabled_hover_text(target.refusal().unwrap_or_default());
                self.probe.borrow_mut().program_pen = Some(button.rect);
                let mut start = button.clicked().then_some(false);
                if target.path.is_some() {
                    let add = ui
                        .add_enabled(
                            target.add_refusal().is_none(),
                            egui::Button::new(tr("Add Shape")),
                        )
                        .on_hover_text(tr(
                            "Draw a further shape for this mask; select its points to choose \
                             how it combines",
                        ))
                        .on_disabled_hover_text(target.add_refusal().unwrap_or_default());
                    self.probe.borrow_mut().program_pen_add_shape = Some(add.rect);
                    if add.clicked() {
                        start = Some(true);
                    }
                }
                if let Some(adding) = start {
                    *self.pen.borrow_mut() = Some(Pen {
                        clip: target.clip,
                        points: Vec::new(),
                        pressed: None,
                        adding,
                        finished: false,
                    });
                    self.ui.set_focused_panel("program".into());
                }
            });
        });
    }

    /// Draws and extends `pen`; returns whether the drawing ended.
    fn pen_draw(
        &self,
        ui: &Ui,
        well: Rect,
        picture: Rect,
        target: &PenTarget,
        pen: &mut Pen,
    ) -> bool {
        if pen.finished {
            self.pen_finish(ui, target, pen);
            return true;
        }
        let map = target.map;
        let response = ui
            .interact(
                picture,
                ui.id().with("program-pen"),
                Sense::click_and_drag(),
            )
            .on_hover_cursor(CursorIcon::Crosshair);
        let first = pen
            .points
            .first()
            .map(|point| on_screen(map, picture, picture_point(point)));
        let closes = |at: Pos2| {
            pen.points.len() >= MIN_MASK_POINTS
                && first.is_some_and(|first| first.distance(at) <= CLOSE_REACH)
        };
        if response.drag_started() {
            pen.pressed = ui
                .input(|input| input.pointer.press_origin())
                .or_else(|| response.interact_pointer_pos());
        }
        let latest = ui.ctx().pointer_latest_pos();
        // The point a click or drag places, or `None` when it closes.
        let mut placed: Option<Option<MaskPoint>> = None;
        if response.clicked()
            && let Some(at) = response.interact_pointer_pos()
        {
            placed = Some(
                (!closes(at))
                    .then(|| in_picture(map, picture, at).map(corner_at))
                    .flatten(),
            );
        }
        if response.drag_stopped()
            && let Some(origin) = pen.pressed.take()
        {
            let end = response.interact_pointer_pos().or(latest).unwrap_or(origin);
            placed = Some(
                (!closes(origin))
                    .then(|| pull(map, picture, origin, end))
                    .flatten(),
            );
        }
        let shown = pen
            .pressed
            .zip(latest)
            .and_then(|(origin, end)| pull(map, picture, origin, end));
        let mut points = pen.points.clone();
        points.extend(shown);
        let room = target.room(pen.adding);
        self.pen_paint(
            ui,
            well,
            picture,
            (target, room),
            &points,
            latest,
            first,
            &closes,
        );
        match placed {
            Some(Some(point)) => {
                pen.points.push(point);
                if pen.points.len() >= target.room(pen.adding) {
                    self.pen_finish(ui, target, pen);
                    return true;
                }
                false
            }
            Some(None) if pen.points.len() >= MIN_MASK_POINTS => {
                self.pen_finish(ui, target, pen);
                true
            }
            _ => false,
        }
    }

    /// Paints the path so far: its curves, a line on to the pointer, the
    /// points (the first ringed when a click there would close), and help.
    #[allow(clippy::too_many_arguments)]
    fn pen_paint(
        &self,
        ui: &Ui,
        well: Rect,
        picture: Rect,
        (target, room): (&PenTarget, usize),
        points: &[MaskPoint],
        latest: Option<Pos2>,
        first: Option<Pos2>,
        closes: &dyn Fn(Pos2) -> bool,
    ) {
        let map = target.map;
        let painter = ui.painter().with_clip_rect(well);
        let stroke = Stroke::new(1.5, theme::ACCENT);
        // The mask's present shapes, faint, to draw against.
        for range in ranges(&target.shapes) {
            let Some(shape) = target.points.get(range) else {
                continue;
            };
            let edge: Vec<Pos2> = flatten_path(shape, CURVE_STEPS)
                .into_iter()
                .map(|place| on_screen(map, picture, place))
                .collect();
            painter.add(egui::Shape::closed_line(
                edge,
                Stroke::new(1.0, theme::ACCENT.gamma_multiply(0.45)),
            ));
        }
        // Open curves: each point to the next, never back to the first.
        for index in 0..points.len().saturating_sub(1) {
            let line: Vec<Pos2> = (0..=CURVE_STEPS)
                .filter_map(|step| {
                    let along = f64::from(step) / f64::from(CURVE_STEPS);
                    segment_point(&points[..=index + 1], index, along)
                })
                .map(|place| on_screen(map, picture, place))
                .collect();
            painter.add(egui::Shape::line(line, stroke));
        }
        let last = points
            .last()
            .map(|point| on_screen(map, picture, picture_point(point)));
        if let (Some(last), Some(pointer)) = (last, latest.filter(|at| picture.contains(*at))) {
            painter.line_segment([last, pointer], Stroke::new(1.0, theme::ACCENT_TEXT));
        }
        for point in points {
            let anchor = on_screen(map, picture, picture_point(point));
            for (x, y) in [(point.in_x, point.in_y), (point.out_x, point.out_y)] {
                if x != 0.0 || y != 0.0 {
                    let end = on_screen(
                        map,
                        picture,
                        (f64::from(point.x + x), f64::from(point.y + y)),
                    );
                    painter.line_segment([anchor, end], Stroke::new(1.0, theme::ACCENT_TEXT));
                    painter.circle_filled(end, 3.0, theme::ACCENT_TEXT);
                }
            }
            let square = Rect::from_center_size(anchor, vec2(7.0, 7.0));
            self.probe.borrow_mut().program_pen_points.push(square);
            painter.rect_filled(square, 1.0, theme::ACCENT);
            painter.rect_stroke(
                square,
                1.0,
                Stroke::new(1.0, theme::ON_ACCENT),
                StrokeKind::Inside,
            );
        }
        if let Some(first) = first.filter(|_| latest.is_some_and(closes)) {
            painter.circle_stroke(first, 7.0, Stroke::new(1.5, theme::ACCENT_HOVER));
        }
        let hint = tr_args(
            "Click for a corner · drag for a curve · click the first point or press Enter \
             to finish · Backspace removes the last point · Esc cancels ({} of {} points)",
            &[&points.len().to_string(), &room.to_string()],
        );
        let help = painter.layout(
            hint,
            theme::font(10.0),
            theme::TEXT,
            (picture.width() - 16.0).max(80.0),
        );
        let corner = pos2(picture.left() + 8.0, picture.bottom() - 8.0 - help.size().y);
        painter.galley(corner, help, theme::TEXT);
    }

    /// Saves `pen`'s drawing; an added shape's points are then selected,
    /// so the shape bar offers its mode.
    fn pen_finish(&self, ui: &Ui, target: &PenTarget, pen: &Pen) {
        match self
            .runtime
            .apply_drawn_path(&self.ui, target, &pen.points, pen.adding)
        {
            Ok(()) => {
                if pen.adding
                    && let Some(effect) = target.path
                {
                    let (before, total) =
                        (target.points.len(), target.points.len() + pen.points.len());
                    select_points(
                        ui,
                        (target.clip.clip_id, effect, total),
                        (before..total).collect(),
                    );
                }
            }
            Err(error) => self.ui.set_feedback(error.into()),
        }
    }

    /// A key while a path is drawn: Enter finishes it, Backspace or Delete
    /// removes the last point, Escape cancels. `None` when no path is drawn
    /// or the key is not one of these.
    pub(super) fn pen_key(&self, key: Key) -> Option<bool> {
        let mut pen = self.pen.borrow().clone()?;
        match key {
            Key::Escape => {
                *self.pen.borrow_mut() = None;
                self.ui.set_feedback("Mask drawing cancelled".into());
            }
            Key::Backspace | Key::Delete => {
                pen.points.pop();
                *self.pen.borrow_mut() = Some(pen);
            }
            Key::Enter if pen.points.len() < MIN_MASK_POINTS => {
                self.ui.set_feedback(
                    tr_with(
                        "Place at least {} points to finish the mask",
                        &MIN_MASK_POINTS.to_string(),
                    )
                    .into(),
                );
            }
            Key::Enter => {
                // Saved by the next frame's drawing, which has the monitor.
                pen.finished = true;
                *self.pen.borrow_mut() = Some(pen);
            }
            _ => return None,
        }
        Some(true)
    }
}

/// The point a drag from `origin` to `end` places: smooth, or a corner when
/// the drag barely moved.
fn pull(
    map: crate::native_ui::program_mask::PictureMap,
    picture: Rect,
    origin: Pos2,
    end: Pos2,
) -> Option<MaskPoint> {
    let at = in_picture(map, picture, origin)?;
    if origin.distance(end) < PULL_MIN {
        return Some(corner_at(at));
    }
    Some(pulled_point(at, in_picture(map, picture, end)?))
}
