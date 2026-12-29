//! The selected clip's rubber band on the timeline (`docs/QUESTIONS.md`,
//! "Timeline rubber bands (#698)"): its Opacity or Volume as a line,
//! dragged up or down; Ctrl/⌘-click adds a keyframe; keyframes drag in time
//! and value.

use super::timeline_lanes::drag_delta;
use super::{Studio, theme};
use crate::native_ui::rubber_band::{Band, height, label, value_at};
use egui::{Rect, Sense, Stroke, Ui, pos2, vec2};
use prism_project::{AnimatedProperty, PropertyKeyframe};

/// How close to the line, in points, the pointer must be to grab it.
const GRAB: f32 = 5.0;

/// Where the band is drawn inside a clip: a margin top and bottom.
fn band_area(clip_rect: Rect) -> Rect {
    clip_rect.shrink2(vec2(0.0, 4.0))
}

fn y_of(area: Rect, property: AnimatedProperty, value: f32) -> f32 {
    area.bottom() - height(property, value) * area.height()
}

/// The band's height (0 to 1) at `x`, from its samples.
fn height_at(band: &Band, area: Rect, x: f32) -> f32 {
    let last = band.samples.len().saturating_sub(1);
    if last == 0 || area.width() <= 0.0 {
        return height(band.property, band.level);
    }
    #[allow(clippy::cast_precision_loss)]
    let at = ((x - area.left()) / area.width()).clamp(0.0, 1.0) * last as f32;
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let before = (at.floor() as usize).min(last);
    let after = (before + 1).min(last);
    #[allow(clippy::cast_precision_loss)]
    let blend = at - before as f32;
    let value = |index: usize| height(band.property, band.samples[index]);
    value(before) + (value(after) - value(before)) * blend
}

/// The keyframes a line drag at `ratio` moves: the two either side, or the
/// nearest at either end.
fn segment(band: &Band, ratio: f32) -> Vec<PropertyKeyframe> {
    let before = band.keys.iter().rev().find(|(at, _)| *at <= ratio);
    let after = band.keys.iter().find(|(at, _)| *at > ratio);
    before
        .into_iter()
        .chain(after)
        .map(|(_, key)| *key)
        .collect()
}

/// The line's response while the pointer is on it, pressed on it, dragging
/// it, or ending a drag of it: egui starts a drag only after the pointer
/// has moved a little, and the frame that ends it no longer holds the
/// press. Also whether the pointer is near it and whether it is dragged.
fn grab_line(
    ui: &Ui,
    line_id: egui::Id,
    area: Rect,
    band: &Band,
    hover: Option<egui::Pos2>,
) -> (Option<egui::Response>, bool, bool) {
    let dragging_line = ui.ctx().dragged_id() == Some(line_id);
    let on_line = |pos: egui::Pos2| {
        area.x_range().contains(pos.x)
            && (pos.y - (area.bottom() - height_at(band, area, pos.x) * area.height())).abs()
                <= GRAB
    };
    let near = hover.is_some_and(on_line);
    // Pressed on the line: it keeps the pointer while the button is
    // down, so a drag can begin on it, and for the frame after a drag,
    // which ends it.
    let pressed = ui.input(|input| {
        input.pointer.primary_down() && input.pointer.press_origin().is_some_and(on_line)
    });
    let held = line_id.with("held");
    let ending = ui.ctx().data_mut(|data| {
        let was = data.get_temp::<bool>(held).unwrap_or(false);
        if dragging_line {
            data.insert_temp(held, true);
        } else {
            data.remove::<bool>(held);
        }
        was && !dragging_line
    });
    let line = (near || pressed || dragging_line || ending).then(|| {
        ui.interact(area, line_id, Sense::click_and_drag())
            .on_hover_cursor(egui::CursorIcon::ResizeVertical)
    });
    (line, near, dragging_line)
}

impl Studio {
    /// Draws and edits the band of `property` on the selected clip at
    /// `index`.
    pub(super) fn rubber_band(
        &self,
        ui: &mut Ui,
        lanes: Rect,
        clip_rect: Rect,
        index: i32,
        property: AnimatedProperty,
    ) {
        let area = band_area(clip_rect);
        if area.height() < 6.0 || area.width() < 4.0 {
            return;
        }
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let samples = ((area.width() / 4.0) as usize).clamp(2, 256);
        let Some(band) = self.runtime.rubber_band(index, property, samples) else {
            return;
        };
        let painter = ui.painter().with_clip_rect(lanes.intersect(clip_rect));
        let line_id = ui.id().with(("rubber-band", index));
        let hover = ui.input(|input| input.pointer.hover_pos());
        let (line, near, dragging_line) = grab_line(ui, line_id, area, &band, hover);
        let lift = line
            .as_ref()
            .and_then(|response| drag_delta(ui, response))
            .map_or(0.0, |delta| -delta.y / area.height());
        let shifted = |x: f32| {
            // Only the dragged segment moves when there are keyframes.
            (height_at(&band, area, x) + lift).clamp(0.0, 1.0)
        };
        let moved: Vec<PropertyKeyframe> = match (&line, band.keys.is_empty()) {
            (Some(response), false) if lift != 0.0 => {
                // Where the drag began picks the segment.
                let origin = ui
                    .input(|input| input.pointer.press_origin())
                    .or_else(|| response.interact_pointer_pos())
                    .unwrap_or(area.center());
                segment(&band, (origin.x - area.left()) / area.width())
            }
            _ => Vec::new(),
        };
        let lifts_x = |x: f32| {
            if lift == 0.0 {
                return false;
            }
            if band.keys.is_empty() {
                return true;
            }
            let ratio = (x - area.left()) / area.width();
            let first = moved
                .first()
                .and_then(|key| band.keys.iter().find(|(_, k)| k == key))
                .map_or(0.0, |(at, _)| *at);
            let last = moved
                .last()
                .and_then(|key| band.keys.iter().find(|(_, k)| k == key))
                .map_or(1.0, |(at, _)| *at);
            ratio >= first && ratio <= last
        };
        let last = band.samples.len().saturating_sub(1).max(1);
        #[allow(clippy::cast_precision_loss)]
        let points: Vec<_> = (0..=last)
            .map(|step| {
                let x = area.left() + area.width() * step as f32 / last as f32;
                let h = if lifts_x(x) {
                    shifted(x)
                } else {
                    height_at(&band, area, x)
                };
                pos2(x, area.bottom() - h * area.height())
            })
            .collect();
        let active = near || dragging_line;
        painter.add(egui::Shape::line(
            points,
            Stroke::new(
                if active { 2.0 } else { 1.5 },
                if active {
                    theme::TEXT_STRONG
                } else {
                    theme::ACCENT_TEXT
                },
            ),
        ));
        if let Some(response) = &line {
            let x = response
                .interact_pointer_pos()
                .or(hover)
                .map_or(area.center().x, |pos| pos.x);
            let shown = value_at(band.property, shifted(x));
            let response = response.clone().on_hover_text(format!(
                "{}\n{}",
                label(band.property, shown),
                crate::i18n::tr("Drag to change · Ctrl/⌘-click to add a keyframe")
            ));
            self.band_line_input(ui, &response, index, &band, &moved, lift, x, area);
        }
        self.band_keys(ui, lanes, area, index, &band);
    }

    /// Ctrl/⌘-click on the line adds a keyframe; releasing a drag sets the
    /// level, or the dragged segment's keyframes.
    #[allow(clippy::too_many_arguments)]
    fn band_line_input(
        &self,
        ui: &Ui,
        response: &egui::Response,
        index: i32,
        band: &Band,
        moved: &[PropertyKeyframe],
        lift: f32,
        x: f32,
        area: Rect,
    ) {
        let property = band.property;
        let command = ui.input(|input| input.modifiers.command);
        if response.clicked() && command {
            let ratio = (x - area.left()) / area.width();
            if let Err(error) = self.runtime.add_band_key(&self.ui, index, property, ratio) {
                self.ui.set_feedback(error.into());
            }
        } else if response.drag_stopped() && lift != 0.0 {
            let result = if band.keys.is_empty() {
                let level = (height(band.property, band.level) + lift).clamp(0.0, 1.0);
                self.runtime.set_band_level(
                    &self.ui,
                    index,
                    property,
                    value_at(band.property, level),
                )
            } else {
                let changes: Vec<_> = moved
                    .iter()
                    .map(|key| {
                        let level = (height(key.property, key.value) + lift).clamp(0.0, 1.0);
                        (*key, value_at(key.property, level))
                    })
                    .collect();
                self.runtime.set_band_keys(&self.ui, index, &changes)
            };
            if let Err(error) = result {
                self.ui.set_feedback(error.into());
            }
        }
    }

    /// The band's keyframes: drag to move in time and value; click to pick
    /// the keyframe as before.
    fn band_keys(&self, ui: &mut Ui, lanes: Rect, area: Rect, index: i32, band: &Band) {
        let painter = ui
            .painter()
            .with_clip_rect(lanes.intersect(area.expand(4.0)));
        for (offset, (ratio, key)) in band.keys.iter().enumerate() {
            let centre = pos2(
                area.left() + ratio * area.width(),
                y_of(area, key.property, key.value),
            );
            let hit = Rect::from_center_size(centre, vec2(12.0, 12.0)).intersect(lanes);
            if !hit.is_positive() {
                continue;
            }
            let response = ui.interact(
                hit,
                ui.id().with(("band-key", index, offset)),
                Sense::click_and_drag(),
            );
            let delta = drag_delta(ui, &response).unwrap_or_default();
            let x = (centre.x + delta.x).clamp(area.left(), area.right());
            let y = (centre.y + delta.y).clamp(area.top(), area.bottom());
            let value = value_at(key.property, (area.bottom() - y) / area.height());
            let response = response.on_hover_text(format!(
                "{}\n{}",
                label(key.property, value),
                crate::i18n::tr("Drag to move in time and value")
            ));
            let radius = 4.0;
            let fill = if response.hovered() || response.dragged() {
                theme::TEXT_STRONG
            } else {
                theme::ACCENT_TEXT
            };
            painter.add(egui::Shape::convex_polygon(
                vec![
                    pos2(x, y - radius),
                    pos2(x + radius, y),
                    pos2(x, y + radius),
                    pos2(x - radius, y),
                ],
                fill,
                Stroke::new(1.0, theme::WELL),
            ));
            let result = if response.drag_stopped() && delta != egui::Vec2::ZERO {
                let ratio = (x - area.left()) / area.width();
                self.runtime
                    .move_band_key(&self.ui, index, *key, ratio, value)
            } else if response.clicked() {
                self.runtime
                    .use_timeline_keyframe(&self.ui, index, *key, None)
            } else {
                Ok(())
            };
            if let Err(error) = result {
                self.ui.set_feedback(error.into());
            }
        }
    }
}
