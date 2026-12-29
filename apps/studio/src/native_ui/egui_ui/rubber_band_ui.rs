//! Rubber bands on the timeline (`docs/QUESTIONS.md`, "Timeline rubber
//! bands (#698)" and "Track volume lane (#700)"): the selected clip's
//! Opacity or Volume, or an audio track's volume automation, as a line,
//! dragged up or down; Ctrl/⌘-click adds a keyframe; keyframes drag in time
//! and value; Alt/Option-click deletes one.

use super::timeline_lanes::drag_delta;
use super::{Studio, theme};
use crate::native_ui::rubber_band::{Band, BandKey, BandTarget, height, label, value_at};
use egui::{Color32, Rect, Sense, Stroke, Ui, pos2, vec2};
use prism_project::AnimatedProperty;

/// How close to the line, in points, the pointer must be to grab it.
const GRAB: f32 = 5.0;

/// Where a band is drawn: its area (height and visible width) and the
/// linear map from places across the band (0 to 1) to x.
#[derive(Clone, Copy, Debug)]
pub(super) struct BandPlace {
    pub(super) area: Rect,
    /// x of place 0.
    pub(super) origin: f32,
    /// Points from place 0 to place 1.
    pub(super) scale: f32,
    pub(super) colour: Color32,
}

impl BandPlace {
    /// Across a clip, inset top and bottom.
    pub(super) fn clip(clip_rect: Rect) -> Self {
        let area = clip_rect.shrink2(vec2(0.0, 4.0));
        Self {
            area,
            origin: area.left(),
            scale: area.width(),
            colour: theme::ACCENT_TEXT,
        }
    }

    /// Across a track lane, mapped as the timeline maps the sequence.
    pub(super) fn track(lane: Rect, view: super::timeline::View) -> Self {
        let origin = view.x(0.0);
        let end = view.x(1.0);
        let area = lane
            .shrink2(vec2(0.0, 4.0))
            .intersect(Rect::from_x_y_ranges(origin..=end, lane.y_range()));
        Self {
            area,
            origin,
            scale: end - origin,
            colour: Color32::from_rgb(0xf2, 0xc1, 0x4e),
        }
    }

    fn x(&self, ratio: f32) -> f32 {
        self.origin + ratio * self.scale
    }

    fn ratio(&self, x: f32) -> f32 {
        if self.scale.abs() < f32::EPSILON {
            0.0
        } else {
            ((x - self.origin) / self.scale).clamp(0.0, 1.0)
        }
    }

    fn y(&self, property: AnimatedProperty, value: f32) -> f32 {
        self.area.bottom() - height(property, value) * self.area.height()
    }
}

/// The band's height (0 to 1) at `x`, from its samples.
fn height_at(band: &Band, place: &BandPlace, x: f32) -> f32 {
    let last = band.samples.len().saturating_sub(1);
    let span = band.to - band.from;
    if last == 0 || span <= 0.0 {
        return band
            .samples
            .first()
            .map_or(height(band.property, band.level), |value| {
                height(band.property, *value)
            });
    }
    #[allow(clippy::cast_precision_loss)]
    let at = ((place.ratio(x) - band.from) / span).clamp(0.0, 1.0) * last as f32;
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
fn segment(band: &Band, ratio: f32) -> Vec<BandKey> {
    let before = band.keys.iter().rev().find(|key| key.ratio <= ratio);
    let after = band.keys.iter().find(|key| key.ratio > ratio);
    before.into_iter().chain(after).copied().collect()
}

/// The line's response while the pointer is on it, pressed on it, dragging
/// it, or ending a drag of it: egui starts a drag only after the pointer
/// has moved a little, and the frame that ends it no longer holds the
/// press. Also whether the pointer is near it and whether it is dragged.
fn grab_line(
    ui: &Ui,
    line_id: egui::Id,
    place: &BandPlace,
    band: &Band,
    hover: Option<egui::Pos2>,
) -> (Option<egui::Response>, bool, bool) {
    let area = place.area;
    let dragging_line = ui.ctx().dragged_id() == Some(line_id);
    let on_line = |pos: egui::Pos2| {
        area.x_range().contains(pos.x)
            && (pos.y - (area.bottom() - height_at(band, place, pos.x) * area.height())).abs()
                <= GRAB
    };
    let near = hover.is_some_and(on_line);
    // Pressed on the line: it keeps the pointer while the button is down,
    // so a drag can begin on it, and for the frame after a drag, which
    // ends it.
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
    /// Each audio track's volume automation as a band across its lane
    /// (View › Show Track Volume).
    pub(super) fn track_volume_lanes(
        &self,
        ui: &mut Ui,
        lanes: Rect,
        area: Rect,
        view: super::timeline::View,
        tracks: &[crate::native_ui::TrackItem],
    ) {
        let rows = super::timeline::Rows::of(tracks);
        for track in tracks.iter().filter(|track| track.audio) {
            let Ok(row) = usize::try_from(track.display_row) else {
                continue;
            };
            let lane = Rect::from_min_size(
                pos2(lanes.left(), area.top() + rows.top(track.display_row)),
                vec2(lanes.width(), rows.height(track.display_row) - 1.0),
            );
            self.rubber_band(
                ui,
                lanes,
                BandPlace::track(lane, view),
                BandTarget::Track(row),
                AnimatedProperty::AudioGain,
            );
        }
    }

    /// Draws and edits `target`'s band of `property` at `place`.
    pub(super) fn rubber_band(
        &self,
        ui: &mut Ui,
        lanes: Rect,
        place: BandPlace,
        target: BandTarget,
        property: AnimatedProperty,
    ) {
        let area = place.area;
        if area.height() < 6.0 || area.width() < 4.0 {
            return;
        }
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let samples = ((area.width() / 4.0) as usize).clamp(2, 256);
        let range = (place.ratio(area.left()), place.ratio(area.right()));
        let Some(band) = self.runtime.band(target, property, range, samples) else {
            return;
        };
        let painter = ui
            .painter()
            .with_clip_rect(lanes.intersect(area.expand(2.0)));
        let line_id = ui.id().with(("rubber-band", target));
        let hover = ui.input(|input| input.pointer.hover_pos());
        let (line, near, dragging_line) = grab_line(ui, line_id, &place, &band, hover);
        let lift = line
            .as_ref()
            .and_then(|response| drag_delta(ui, response))
            .map_or(0.0, |delta| -delta.y / area.height());
        let moved: Vec<BandKey> = match (&line, band.keys.is_empty()) {
            (Some(response), false) if lift != 0.0 => {
                // Where the drag began picks the segment.
                let origin = ui
                    .input(|input| input.pointer.press_origin())
                    .or_else(|| response.interact_pointer_pos())
                    .unwrap_or(area.center());
                segment(&band, place.ratio(origin.x))
            }
            _ => Vec::new(),
        };
        let lifted = |x: f32| {
            if lift == 0.0 {
                return false;
            }
            if band.keys.is_empty() {
                return true;
            }
            let ratio = place.ratio(x);
            let first = moved.first().map_or(0.0, |key| key.ratio);
            let last = moved.last().map_or(1.0, |key| key.ratio);
            ratio >= first && ratio <= last
        };
        let shown_height = |x: f32| {
            let base = height_at(&band, &place, x);
            if lifted(x) {
                (base + lift).clamp(0.0, 1.0)
            } else {
                base
            }
        };
        let last = band.samples.len().saturating_sub(1).max(1);
        #[allow(clippy::cast_precision_loss)]
        let points: Vec<_> = (0..=last)
            .map(|step| {
                let x = area.left() + area.width() * step as f32 / last as f32;
                pos2(x, area.bottom() - shown_height(x) * area.height())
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
                    place.colour
                },
            ),
        ));
        if let Some(response) = &line {
            let x = response
                .interact_pointer_pos()
                .or(hover)
                .map_or(area.center().x, |pos| pos.x);
            let shown = value_at(band.property, shown_height(x));
            let response = response.clone().on_hover_text(format!(
                "{}\n{}",
                label(band.property, shown),
                crate::i18n::tr("Drag to change · Ctrl/⌘-click to add a keyframe")
            ));
            self.band_line_input(ui, &response, target, &band, &moved, lift, place.ratio(x));
        }
        self.band_keys(ui, lanes, &place, target, &band);
    }

    /// Ctrl/⌘-click on the line adds a keyframe; releasing a drag sets the
    /// level, or the dragged segment's keyframes.
    #[allow(clippy::too_many_arguments)]
    fn band_line_input(
        &self,
        ui: &Ui,
        response: &egui::Response,
        target: BandTarget,
        band: &Band,
        moved: &[BandKey],
        lift: f32,
        ratio: f32,
    ) {
        let property = band.property;
        let command = ui.input(|input| input.modifiers.command);
        let result = if response.clicked() && command {
            self.runtime.add_band_key(&self.ui, target, property, ratio)
        } else if response.drag_stopped() && lift != 0.0 {
            if band.keys.is_empty() {
                let level = (height(property, band.level) + lift).clamp(0.0, 1.0);
                self.runtime
                    .set_band_level(&self.ui, target, property, value_at(property, level))
            } else {
                let changes: Vec<_> = moved
                    .iter()
                    .map(|key| {
                        let level = (height(property, key.value) + lift).clamp(0.0, 1.0);
                        (key.time, value_at(property, level))
                    })
                    .collect();
                self.runtime
                    .set_band_keys(&self.ui, target, property, &changes)
            }
        } else {
            Ok(())
        };
        if let Err(error) = result {
            self.ui.set_feedback(error.into());
        }
    }

    /// The band's keyframes: drag to move in time and value; Alt/Option-click
    /// deletes; a click on a clip's keyframe picks it as before.
    fn band_keys(
        &self,
        ui: &mut Ui,
        lanes: Rect,
        place: &BandPlace,
        target: BandTarget,
        band: &Band,
    ) {
        let area = place.area;
        let painter = ui
            .painter()
            .with_clip_rect(lanes.intersect(area.expand(4.0)));
        for key in &band.keys {
            let centre = pos2(place.x(key.ratio), place.y(band.property, key.value));
            let hit = Rect::from_center_size(centre, vec2(12.0, 12.0)).intersect(lanes);
            if !hit.is_positive() || !area.expand(6.0).contains(centre) {
                continue;
            }
            let response = ui.interact(
                hit,
                ui.id()
                    .with(("band-key", target, key.time.value(), key.time.timescale())),
                Sense::click_and_drag(),
            );
            let delta = drag_delta(ui, &response).unwrap_or_default();
            let x = (centre.x + delta.x).clamp(area.left(), area.right());
            let y = (centre.y + delta.y).clamp(area.top(), area.bottom());
            let value = value_at(band.property, (area.bottom() - y) / area.height());
            let response = response.on_hover_text(format!(
                "{}\n{}",
                label(band.property, value),
                crate::i18n::tr("Drag to move in time and value · Alt/Option-click to delete")
            ));
            let radius = 4.0;
            let fill = if response.hovered() || response.dragged() {
                theme::TEXT_STRONG
            } else {
                place.colour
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
            let alt = ui.input(|input| input.modifiers.alt);
            let result = if response.drag_stopped() && delta != egui::Vec2::ZERO {
                self.runtime.move_band_key(
                    &self.ui,
                    target,
                    band.property,
                    key.time,
                    place.ratio(x),
                    value,
                )
            } else if response.clicked() && alt {
                self.runtime
                    .delete_band_key(&self.ui, target, band.property, key.time)
            } else if response.clicked() {
                self.pick_band_key(target, band.property, key)
            } else {
                Ok(())
            };
            if let Err(error) = result {
                self.ui.set_feedback(error.into());
            }
        }
    }

    /// A plain click on a clip keyframe picks it in Effect Controls, as the
    /// diamonds do; a track point has nothing to pick.
    fn pick_band_key(
        &self,
        target: BandTarget,
        property: AnimatedProperty,
        key: &BandKey,
    ) -> Result<(), String> {
        let BandTarget::Clip(index) = target else {
            return Ok(());
        };
        let keyframe = {
            let project = self.runtime.project.borrow();
            let project = project.as_ref().ok_or("Open a project first")?;
            let reference = crate::native_ui::selection::clip_at(project, index)
                .ok_or("Select a clip first")?;
            project
                .clip_keyframes(reference.clip_id)
                .iter()
                .find(|stored| stored.property == property && stored.time == key.time)
                .copied()
                .ok_or("Keyframe unavailable")?
        };
        self.runtime
            .use_timeline_keyframe(&self.ui, index, keyframe, None)
    }
}
