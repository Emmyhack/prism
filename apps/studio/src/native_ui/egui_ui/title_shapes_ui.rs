//! The Properties panel's Shapes section for the chosen title
//! (`docs/QUESTIONS.md`, "Shapes in titles"): add rectangles, ellipses,
//! polygons and lines, pick one, and set its place, size, turn, corners or
//! sides, fill (a colour or a gradient), stroke and opacity. Like
//! Text Style, the shapes are applied with the rest of the title by Apply
//! Title.

use super::property_list::{Open, note, row, section};
use super::widgets::Action;
use super::{Studio, theme};
use crate::i18n::{en, tr};
use egui::{DragValue, Ui};
use prism_project::{
    MAX_TITLE_SHAPES, POLYGON_SIDES, RgbaColor, TitleGradient, TitleShape, TitleShapeKind,
    TitleStroke, TitleStyle,
};

/// A new gradient: from the fill into the brand graphite, top to bottom.
const NEW_GRADIENT: TitleGradient = TitleGradient {
    color: RgbaColor {
        red: 0.11,
        green: 0.11,
        blue: 0.13,
        alpha: 1.0,
    },
    angle: 90.0,
    radial: false,
};

/// A new shape's stroke: two pixels of the brand violet.
const NEW_STROKE: TitleStroke = TitleStroke {
    color: RgbaColor {
        red: 0.545,
        green: 0.361,
        blue: 0.965,
        alpha: 1.0,
    },
    width: 2.0,
};

/// A new line: four pixels of white across the lower third.
const NEW_LINE: TitleShape = TitleShape {
    kind: TitleShapeKind::Line,
    center: [0.5, 0.75],
    size: [0.6, 0.02],
    rotation: 0.0,
    corner_radius: 0.0,
    fill: None,
    stroke: Some(TitleStroke {
        color: RgbaColor {
            red: 1.0,
            green: 1.0,
            blue: 1.0,
            alpha: 1.0,
        },
        width: 4.0,
    }),
    opacity: 1.0,
    sides: 0,
    gradient: None,
};

/// A new shape of `kind`: a line across the lower third, a hexagon, or a
/// white bar of that outline.
pub(super) fn new_shape(kind: TitleShapeKind) -> TitleShape {
    match kind {
        TitleShapeKind::Line => NEW_LINE,
        TitleShapeKind::Polygon => TitleShape {
            kind,
            sides: 6,
            size: [0.2, 0.3],
            ..TitleShape::BAR
        },
        _ => TitleShape {
            kind,
            ..TitleShape::BAR
        },
    }
}

/// The colour as 8-bit sRGB with straight alpha, as the colour button takes
/// it; title colours are stored the same way as fractions.
#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
fn to_bytes(colour: RgbaColor) -> [u8; 4] {
    [colour.red, colour.green, colour.blue, colour.alpha]
        .map(|channel| (channel.clamp(0.0, 1.0) * 255.0).round() as u8)
}

fn from_bytes([red, green, blue, alpha]: [u8; 4]) -> RgbaColor {
    let channel = |value: u8| f32::from(value) / 255.0;
    RgbaColor {
        red: channel(red),
        green: channel(green),
        blue: channel(blue),
        alpha: channel(alpha),
    }
}

/// The name a shape has in the list: its number and outline.
pub(super) fn shape_label(index: usize, shape: &TitleShape) -> String {
    let kind = match shape.kind {
        TitleShapeKind::Rectangle => en("Rectangle"),
        TitleShapeKind::Ellipse => en("Ellipse"),
        TitleShapeKind::Line => en("Line"),
        TitleShapeKind::Polygon => en("Polygon"),
    };
    format!("{} {}", index + 1, tr(kind))
}

/// A percentage `DragValue` editing a fraction.
fn percent(ui: &mut Ui, value: &mut f32, range: std::ops::RangeInclusive<f32>, prefix: &str) {
    let mut shown = *value * 100.0;
    if ui
        .add(
            DragValue::new(&mut shown)
                .range(range)
                .speed(0.5)
                .prefix(prefix)
                .suffix("%"),
        )
        .changed()
    {
        *value = shown / 100.0;
    }
}

/// A line's colour and thickness.
fn line_stroke_row(ui: &mut Ui, shape: &mut TitleShape) {
    let stroke = shape.stroke.get_or_insert(NEW_STROKE);
    row(ui, "Line", |ui| {
        let mut bytes = to_bytes(stroke.color);
        if ui
            .color_edit_button_srgba_unmultiplied(&mut bytes)
            .changed()
        {
            stroke.color = from_bytes(bytes);
        }
        ui.add(
            DragValue::new(&mut stroke.width)
                .range(0.5..=200.0)
                .speed(0.2)
                .suffix(" px"),
        );
    });
}

impl Studio {
    /// The fill: on or off (a shape keeps a fill or a stroke), and its
    /// colour.
    fn fill_row(&self, ui: &mut Ui, shape: &mut TitleShape) {
        row(ui, "Fill", |ui| {
            let on = shape.fill.is_some();
            // A shape keeps a fill or a stroke, so the last one stays on.
            if Action::new(if on { "On" } else { "Off" })
                .quiet()
                .active(on)
                .enabled(!on || shape.stroke.is_some())
                .hint("A shape keeps a fill, a stroke or both")
                .size(54.0, 24.0)
                .show(ui, &self.icons)
                .clicked()
            {
                shape.fill = (!on).then_some(TitleShape::BAR.fill).flatten();
                if on {
                    shape.gradient = None;
                }
            }
            if let Some(fill) = &mut shape.fill {
                let mut bytes = to_bytes(*fill);
                if ui
                    .color_edit_button_srgba_unmultiplied(&mut bytes)
                    .changed()
                {
                    *fill = from_bytes(bytes);
                }
            }
        });
    }

    /// Whether the fill blends into a second colour, and how: across at an
    /// angle, or out from the centre.
    fn gradient_row(&self, ui: &mut Ui, shape: &mut TitleShape) {
        row(ui, "Gradient", |ui| {
            let on = shape.gradient.is_some();
            let toggle = Action::new(if on { "On" } else { "Off" })
                .quiet()
                .active(on)
                .hint("Blend the fill into a second colour")
                .size(54.0, 24.0)
                .show(ui, &self.icons);
            #[cfg(test)]
            {
                self.probe.borrow_mut().gradient_toggle = Some(toggle.rect);
            }
            if toggle.clicked() {
                shape.gradient = (!on).then_some(NEW_GRADIENT);
            }
            if let Some(gradient) = &mut shape.gradient {
                let mut bytes = to_bytes(gradient.color);
                if ui
                    .color_edit_button_srgba_unmultiplied(&mut bytes)
                    .on_hover_text(tr("The colour the fill blends into"))
                    .changed()
                {
                    gradient.color = from_bytes(bytes);
                }
                if Action::new(if gradient.radial { "Radial" } else { "Linear" })
                    .quiet()
                    .hint("Spread out from the centre, or run across")
                    .size(64.0, 24.0)
                    .show(ui, &self.icons)
                    .clicked()
                {
                    gradient.radial = !gradient.radial;
                }
                if !gradient.radial {
                    ui.add(
                        DragValue::new(&mut gradient.angle)
                            .range(-360.0..=360.0)
                            .speed(1.0)
                            .suffix("°"),
                    )
                    .on_hover_text(tr("Which way it runs: 0° left to right, 90° top to bottom"));
                }
            }
        });
    }

    /// Shapes under the chosen title's text.
    pub(super) fn title_shape_controls(&self, ui: &mut Ui) {
        if !section(ui, &self.icons, "Shapes", &Open::Local(true), false, None).0 {
            return;
        }
        let mut style = self.ui.title_style_draft();
        let chosen_id = ui.id().with("title-shape-chosen");
        let mut chosen = ui
            .ctx()
            .data(|data| data.get_temp::<usize>(chosen_id))
            .unwrap_or(0);
        self.shape_list(ui, &mut style, &mut chosen);
        if let Some(shape) = style.shapes.get_mut(chosen) {
            self.shape_rows(ui, shape);
        } else {
            note(
                ui,
                "Add a rectangle, ellipse, polygon or line to draw behind the title's text.",
                11.0,
                theme::text_faint(),
            );
        }
        ui.ctx()
            .data_mut(|data| data.insert_temp(chosen_id, chosen));
        if style != self.ui.title_style_draft() {
            self.ui.set_title_style_draft(style);
        }
    }

    /// Add buttons, then one row per shape: pick it, move it forward or
    /// back, or remove it.
    fn shape_list(&self, ui: &mut Ui, style: &mut TitleStyle, chosen: &mut usize) {
        let room = style.shapes.len() < MAX_TITLE_SHAPES;
        row(ui, "Add", |ui| {
            for (label, hint, kind) in [
                (
                    en("Rectangle"),
                    en("Add a rectangle under the text"),
                    TitleShapeKind::Rectangle,
                ),
                (
                    en("Ellipse"),
                    en("Add an ellipse under the text"),
                    TitleShapeKind::Ellipse,
                ),
                (
                    en("Polygon"),
                    en("Add a polygon under the text"),
                    TitleShapeKind::Polygon,
                ),
                (
                    en("Line"),
                    en("Add a line under the text"),
                    TitleShapeKind::Line,
                ),
            ] {
                let add = Action::new(label)
                    .quiet()
                    .height(24.0)
                    .enabled(room)
                    .hint(hint)
                    .show(ui, &self.icons);
                #[cfg(test)]
                if kind == TitleShapeKind::Ellipse {
                    self.probe.borrow_mut().add_ellipse = Some(add.rect);
                }
                if add.clicked() {
                    style.shapes.push(new_shape(kind));
                    *chosen = style.shapes.len() - 1;
                }
            }
        });
        let mut action = None;
        for (index, shape) in style.shapes.iter().enumerate() {
            row(ui, &shape_label(index, shape), |ui| {
                let picked = Action::new(if index == *chosen { "Editing" } else { "Edit" })
                    .quiet()
                    .active(index == *chosen)
                    .height(22.0)
                    .show(ui, &self.icons);
                if picked.clicked() {
                    *chosen = index;
                }
                for (label, hint, enabled, kind) in [
                    (en("Back"), en("Send backward"), index > 0, 0),
                    (
                        en("Forward"),
                        en("Bring forward"),
                        index + 1 < style.shapes.len(),
                        1,
                    ),
                    (en("Remove"), en("Remove this shape"), true, 2),
                ] {
                    if Action::new(label)
                        .quiet()
                        .height(22.0)
                        .enabled(enabled)
                        .hint(hint)
                        .show(ui, &self.icons)
                        .clicked()
                    {
                        action = Some((index, kind));
                    }
                }
            });
        }
        match action {
            Some((index, 0)) => {
                style.shapes.swap(index, index - 1);
                *chosen = index - 1;
            }
            Some((index, 1)) => {
                style.shapes.swap(index, index + 1);
                *chosen = index + 1;
            }
            Some((index, _)) => {
                style.shapes.remove(index);
                *chosen = index.saturating_sub(1);
            }
            None => {}
        }
    }

    /// The chosen shape's place, size, turn, corners, fill, stroke and
    /// opacity. A line has a length instead of a size, and always its
    /// stroke.
    fn shape_rows(&self, ui: &mut Ui, shape: &mut TitleShape) {
        let line = shape.kind == TitleShapeKind::Line;
        row(ui, "Position", |ui| {
            percent(ui, &mut shape.center[0], -50.0..=150.0, "X ");
            percent(ui, &mut shape.center[1], -50.0..=150.0, "Y ");
        });
        row(ui, if line { "Length" } else { "Size" }, |ui| {
            percent(
                ui,
                &mut shape.size[0],
                0.1..=200.0,
                if line { "" } else { "W " },
            );
            if !line {
                percent(ui, &mut shape.size[1], 0.1..=200.0, "H ");
            }
        });
        row(ui, "Rotation", |ui| {
            ui.add(
                DragValue::new(&mut shape.rotation)
                    .range(-360.0..=360.0)
                    .speed(0.5)
                    .suffix("°"),
            );
        });
        if shape.kind == TitleShapeKind::Rectangle {
            row(ui, "Roundness", |ui| {
                percent(ui, &mut shape.corner_radius, 0.0..=50.0, "");
            });
        }
        if shape.kind == TitleShapeKind::Polygon {
            row(ui, "Sides", |ui| {
                ui.add(
                    DragValue::new(&mut shape.sides)
                        .range(POLYGON_SIDES)
                        .speed(0.1),
                );
            });
        }
        row(ui, "Opacity", |ui| {
            percent(ui, &mut shape.opacity, 0.0..=100.0, "");
        });
        if line {
            line_stroke_row(ui, shape);
            return;
        }
        self.fill_row(ui, shape);
        if shape.fill.is_some() {
            self.gradient_row(ui, shape);
        }
        row(ui, "Stroke", |ui| {
            let on = shape.stroke.is_some();
            if Action::new(if on { "On" } else { "Off" })
                .quiet()
                .active(on)
                .enabled(!on || shape.fill.is_some())
                .hint("A shape keeps a fill, a stroke or both")
                .size(54.0, 24.0)
                .show(ui, &self.icons)
                .clicked()
            {
                shape.stroke = (!on).then_some(NEW_STROKE);
            }
            if let Some(stroke) = &mut shape.stroke {
                let mut bytes = to_bytes(stroke.color);
                if ui
                    .color_edit_button_srgba_unmultiplied(&mut bytes)
                    .changed()
                {
                    stroke.color = from_bytes(bytes);
                }
                ui.add(
                    DragValue::new(&mut stroke.width)
                        .range(0.5..=200.0)
                        .speed(0.2)
                        .suffix(" px"),
                );
            }
        });
        note(
            ui,
            "Shapes draw behind the text, the last on top. Roundness is a share of the shorter side.",
            11.0,
            theme::text_faint(),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colours_survive_the_colour_button_and_labels_count_from_one() {
        let colour = RgbaColor {
            red: 1.0,
            green: 0.5,
            blue: 0.0,
            alpha: 0.25,
        };
        let back = from_bytes(to_bytes(colour));
        assert!((back.green - 0.5).abs() < 0.01 && (back.alpha - 0.25).abs() < 0.01);
        assert_eq!(shape_label(0, &TitleShape::BAR), "1 Rectangle");
        assert_eq!(shape_label(2, &NEW_LINE), "3 Line");
        assert!(NEW_LINE.is_valid());
        for kind in TitleShapeKind::ALL {
            assert!(new_shape(kind).is_valid(), "{kind:?}");
        }
        assert_eq!(
            shape_label(1, &new_shape(TitleShapeKind::Polygon)),
            "2 Polygon"
        );
        assert!(
            TitleShape {
                gradient: Some(NEW_GRADIENT),
                ..TitleShape::BAR
            }
            .is_valid()
        );
    }
}
