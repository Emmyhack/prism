//! Effect Controls' Graph section (`docs/QUESTIONS.md`, "Keyframe graphs"):
//! the chosen property's value and velocity across the selected clip, and a
//! bezier editor that shapes the chosen keyframe's ease by dragging its two
//! handles, or with the arrow keys once one has the keyboard focus.

use super::property_list::{Open, note, section};
use super::{Studio, theme};
use crate::i18n::{tr_args, tr_with};
use crate::native_ui::TimelineClipItem;
use crate::native_ui::preview::parse_timing;
use crate::native_ui::timeline_keyframes::parse_property_id;
use crate::native_ui::toolkit::Model as _;
use egui::{Align2, Pos2, Rect, Sense, Stroke, StrokeKind, Ui, pos2, vec2};
use prism_project::{AnimatedProperty, BezierEase, KeyframeInterpolation, PropertyKeyframe};

/// Points drawn along each graph.
const SAMPLES: u16 = 96;
/// The value graph's and the ease editor's heights.
const VALUE_HEIGHT: f32 = 84.0;
const VELOCITY_HEIGHT: f32 = 56.0;
const EASE_SIZE: f32 = 132.0;

/// The keyframes of `property` on a timeline clip, as (fraction through the
/// clip, keyframe), in time order.
pub(super) fn property_keys(
    item: &TimelineClipItem,
    property: AnimatedProperty,
) -> Vec<(f32, PropertyKeyframe)> {
    let mut keys: Vec<(f32, PropertyKeyframe)> = item
        .keyframes
        .iter()
        .filter(|key| key.keyframe.property == property)
        .map(|key| (key.ratio, key.keyframe))
        .collect();
    keys.sort_by_key(|(_, key)| key.time);
    keys
}

/// The value at `ratio` through the clip, as playback evaluates it.
pub(super) fn value_at(keys: &[(f32, PropertyKeyframe)], ratio: f32) -> Option<f32> {
    let (first, last) = (keys.first()?, keys.last()?);
    if ratio <= first.0 {
        return Some(first.1.value);
    }
    if ratio >= last.0 {
        return Some(last.1.value);
    }
    let right = keys.partition_point(|(at, _)| *at <= ratio);
    let ((start, left), (end, next)) = (keys[right - 1], keys[right]);
    let progress = if end > start {
        (ratio - start) / (end - start)
    } else {
        1.0
    };
    let fraction = left.interpolation.fraction(progress);
    Some(left.value + (next.value - left.value) * fraction)
}

/// How fast the value changes at `ratio`, per second of a clip `seconds`
/// long.
pub(super) fn velocity_at(keys: &[(f32, PropertyKeyframe)], ratio: f32, seconds: f64) -> f32 {
    let step = 1.0 / f32::from(SAMPLES * 4);
    let before = value_at(keys, (ratio - step).max(0.0)).unwrap_or_default();
    let after = value_at(keys, (ratio + step).min(1.0)).unwrap_or_default();
    #[allow(clippy::cast_possible_truncation)]
    let span = ((ratio + step).min(1.0) - (ratio - step).max(0.0)) * seconds as f32;
    if span > 0.0 {
        (after - before) / span
    } else {
        0.0
    }
}

/// The handles a built-in ease is drawn with, so it can be reshaped.
pub(super) fn ease_of(interpolation: KeyframeInterpolation) -> BezierEase {
    let thousandths = match interpolation {
        KeyframeInterpolation::Bezier(ease) => return ease,
        KeyframeInterpolation::EaseIn => [420, 0, 1000, 1000],
        KeyframeInterpolation::EaseOut => [0, 0, 580, 1000],
        KeyframeInterpolation::EaseInOut => BezierEase::SMOOTH.thousandths(),
        KeyframeInterpolation::Hold | KeyframeInterpolation::Linear => [333, 333, 667, 667],
    };
    let [out_x, out_y, in_x, in_y] = thousandths;
    BezierEase::new(out_x, out_y, in_x, in_y).unwrap_or(BezierEase::SMOOTH)
}

/// Names the ease handle `name` ("out" or "in") for screen readers, and
/// gives `ease` with that handle moved by this frame's arrow keys while it
/// has the keyboard focus: a hundredth per press (a tenth with Shift), and
/// Home puts it back where Linear has it.
fn keyed_ease(
    ui: &Ui,
    response: &egui::Response,
    ease: BezierEase,
    name: &str,
) -> Option<BezierEase> {
    let out = name == "out";
    super::widgets::describe(
        response,
        egui::WidgetType::Slider,
        if out {
            "Ease out handle"
        } else {
            "Ease in handle"
        },
    );
    let nudge = super::widgets::nudge(ui, response)?;
    let slot = if out { 0 } else { 2 };
    let mut fractions = ease.fractions();
    if nudge.reset {
        let linear = ease_of(KeyframeInterpolation::Linear).fractions();
        fractions[slot] = linear[slot];
        fractions[slot + 1] = linear[slot + 1];
    } else {
        fractions[slot] += f64::from(nudge.x) * 0.01;
        fractions[slot + 1] += f64::from(nudge.y) * 0.01;
    }
    Some(BezierEase::from_fractions(fractions))
}

/// A point `(x, y)`, each 0 to 1, inside `rect`, with y up.
fn at(rect: Rect, x: f32, y: f32) -> Pos2 {
    pos2(
        rect.left() + x * rect.width(),
        rect.bottom() - y * rect.height(),
    )
}

/// The ratio of each graph sample.
fn sample_ratios() -> impl Iterator<Item = f32> {
    (0..=SAMPLES).map(|step| f32::from(step) / f32::from(SAMPLES))
}

impl Studio {
    /// The Graph section, for a clip whose chosen property has keyframes.
    pub(super) fn keyframe_graph(&self, ui: &mut Ui, enabled: bool) {
        let index = self.ui.get_selected_clip_index();
        let Some(item) = usize::try_from(index)
            .ok()
            .and_then(|row| self.ui.get_timeline_clips().row_data(row))
        else {
            return;
        };
        let Some(property) = parse_property_id(&self.ui.get_keyframe_property()) else {
            return;
        };
        let keys = property_keys(&item, property);
        if keys.is_empty() {
            return;
        }
        if !section(ui, &self.icons, "Graph", &Open::Local(true), true, None).0 {
            return;
        }
        if keys.len() < 2 {
            note(
                ui,
                "Add a second keyframe to see how the value moves between them.",
                11.0,
                theme::text_dim(),
            );
            return;
        }
        let seconds = parse_timing(&self.ui.get_clip_duration())
            .map_or(1.0, prism_timeline::RationalTime::as_seconds_f64)
            .max(1e-3);
        let chosen = parse_timing(&self.ui.get_keyframe_time())
            .ok()
            .and_then(|time| keys.iter().position(|(_, key)| key.time == time));
        self.value_graph(ui, &keys, index, chosen);
        velocity_graph(ui, &keys, seconds);
        self.ease_editor(ui, &keys, index, chosen, enabled);
    }

    /// The value across the clip, with each keyframe as a clickable diamond.
    fn value_graph(
        &self,
        ui: &mut Ui,
        keys: &[(f32, PropertyKeyframe)],
        index: i32,
        chosen: Option<usize>,
    ) {
        let (rect, _) =
            ui.allocate_exact_size(vec2(ui.available_width(), VALUE_HEIGHT), Sense::hover());
        #[cfg(test)]
        {
            self.probe.borrow_mut().graph_value = Some(rect);
        }
        let values: Vec<f32> = sample_ratios()
            .filter_map(|ratio| value_at(keys, ratio))
            .collect();
        let low = values.iter().copied().fold(f32::INFINITY, f32::min);
        let high = values.iter().copied().fold(f32::NEG_INFINITY, f32::max);
        let span = (high - low).max(1e-6);
        let inner = rect.shrink2(vec2(6.0, 8.0));
        let painter = ui.painter_at(rect);
        painter.rect_filled(rect, 3.0, theme::WELL);
        let line: Vec<Pos2> = sample_ratios()
            .zip(&values)
            .map(|(ratio, value)| at(inner, ratio, (value - low) / span))
            .collect();
        painter.add(egui::Shape::line(line, Stroke::new(1.5, theme::ACCENT)));
        for text in [(high, Align2::LEFT_TOP), (low, Align2::LEFT_BOTTOM)] {
            let corner = if text.1 == Align2::LEFT_TOP {
                rect.left_top() + vec2(4.0, 2.0)
            } else {
                rect.left_bottom() + vec2(4.0, -2.0)
            };
            painter.text(
                corner,
                text.1,
                format!("{:.2}", text.0),
                theme::font(9.0),
                theme::text_faint(),
            );
        }
        for (position, (ratio, key)) in keys.iter().enumerate() {
            let centre = at(inner, *ratio, (key.value - low) / span);
            let hit = Rect::from_center_size(centre, vec2(12.0, 12.0));
            let response = ui
                .interact(hit, ui.id().with(("graph-key", position)), Sense::click())
                .on_hover_text(tr_with("Keyframe · {}", &key.value.to_string()));
            let fill = if chosen == Some(position) || response.hovered() {
                theme::TEXT_STRONG
            } else {
                theme::ACCENT_TEXT
            };
            let radius = 4.5;
            painter.add(egui::Shape::convex_polygon(
                vec![
                    centre - vec2(0.0, radius),
                    centre + vec2(radius, 0.0),
                    centre + vec2(0.0, radius),
                    centre - vec2(radius, 0.0),
                ],
                fill,
                Stroke::new(1.0, theme::WELL),
            ));
            if response.clicked()
                && let Err(error) = self
                    .runtime
                    .use_timeline_keyframe(&self.ui, index, *key, None)
            {
                self.ui.set_feedback(error.into());
            }
        }
    }

    /// The chosen keyframe's ease as a curve with two draggable handles.
    fn ease_editor(
        &self,
        ui: &mut Ui,
        keys: &[(f32, PropertyKeyframe)],
        index: i32,
        chosen: Option<usize>,
        enabled: bool,
    ) {
        let Some(position) = chosen.filter(|position| position + 1 < keys.len()) else {
            note(
                ui,
                "Click a keyframe with another after it to shape its ease.",
                11.0,
                theme::text_dim(),
            );
            return;
        };
        let key = keys[position].1;
        let (rect, _) = ui.allocate_exact_size(vec2(EASE_SIZE, EASE_SIZE), Sense::hover());
        let inner = rect.shrink(10.0);
        let drag_id = ui.id().with("ease-drag");
        let dragged: Option<BezierEase> = ui.ctx().data(|data| data.get_temp(drag_id));
        let ease = dragged.unwrap_or_else(|| ease_of(key.interpolation));
        let [out_x, out_y, in_x, in_y] = ease.fractions().map(|value| {
            #[allow(clippy::cast_possible_truncation)]
            let value = value as f32;
            value
        });
        let painter = ui.painter_at(rect);
        painter.rect_filled(rect, 3.0, theme::WELL);
        painter.rect_stroke(
            inner,
            0.0,
            Stroke::new(1.0, theme::divider()),
            StrokeKind::Inside,
        );
        let curve: Vec<Pos2> = sample_ratios()
            .map(|ratio| {
                #[allow(clippy::cast_possible_truncation)]
                let eased = ease.progress(f64::from(ratio)) as f32;
                at(inner, ratio, eased)
            })
            .collect();
        painter.add(egui::Shape::line(curve, Stroke::new(1.5, theme::ACCENT)));
        let handles = [
            (at(inner, 0.0, 0.0), at(inner, out_x, out_y), "out"),
            (at(inner, 1.0, 1.0), at(inner, in_x, in_y), "in"),
        ];
        let mut changed = ease;
        let mut released = false;
        for (anchor, handle, name) in handles {
            painter.line_segment([anchor, handle], Stroke::new(1.0, theme::text_dim()));
            let response = ui.interact(
                Rect::from_center_size(handle, vec2(14.0, 14.0)),
                ui.id().with(("ease-handle", name)),
                if enabled {
                    Sense::drag()
                } else {
                    Sense::hover()
                },
            );
            #[cfg(test)]
            if name == "out" {
                self.probe.borrow_mut().graph_ease_out = Some(response.rect);
            }
            painter.circle_filled(handle, 4.5, theme::ACCENT_TEXT);
            if let Some(pointer) = response
                .interact_pointer_pos()
                .filter(|_| response.dragged() || response.drag_stopped())
            {
                let x = f64::from((pointer.x - inner.left()) / inner.width());
                let y = f64::from((inner.bottom() - pointer.y) / inner.height());
                let mut fractions = changed.fractions();
                let slot = if name == "out" { 0 } else { 2 };
                fractions[slot] = x;
                fractions[slot + 1] = y;
                changed = BezierEase::from_fractions(fractions);
                released |= response.drag_stopped();
            }
            if let Some(keyed) = keyed_ease(ui, &response, changed, name) {
                changed = keyed;
                released = true;
            }
        }
        if released {
            ui.ctx().data_mut(|data| data.remove::<BezierEase>(drag_id));
            if let Err(error) = self
                .runtime
                .set_keyframe_ease(&self.ui, index, key, changed)
            {
                self.ui.set_feedback(error.into());
            }
        } else if changed != ease {
            ui.ctx().data_mut(|data| data.insert_temp(drag_id, changed));
        }
        let [out_x, _, in_x, _] = changed.thousandths();
        note(
            ui,
            &tr_args(
                "Ease out {}% · in {}%. Drag a handle to reshape it.",
                &[
                    &(out_x / 10).to_string(),
                    &((BezierEase::SCALE - in_x) / 10).to_string(),
                ],
            ),
            10.0,
            theme::text_faint(),
        );
    }
}

/// How fast the value changes across the clip, around a zero line.
fn velocity_graph(ui: &mut Ui, keys: &[(f32, PropertyKeyframe)], seconds: f64) {
    let (rect, _) =
        ui.allocate_exact_size(vec2(ui.available_width(), VELOCITY_HEIGHT), Sense::hover());
    let speeds: Vec<f32> = sample_ratios()
        .map(|ratio| velocity_at(keys, ratio, seconds))
        .collect();
    let peak = speeds
        .iter()
        .fold(0.0_f32, |peak, speed| peak.max(speed.abs()))
        .max(1e-6);
    let inner = rect.shrink2(vec2(6.0, 6.0));
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 3.0, theme::WELL);
    painter.line_segment(
        [at(inner, 0.0, 0.5), at(inner, 1.0, 0.5)],
        Stroke::new(1.0, theme::divider()),
    );
    let line: Vec<Pos2> = sample_ratios()
        .zip(&speeds)
        .map(|(ratio, speed)| at(inner, ratio, 0.5 + speed / peak / 2.0))
        .collect();
    painter.add(egui::Shape::line(
        line,
        Stroke::new(1.5, theme::ACCENT_TEXT),
    ));
    painter.text(
        rect.left_top() + vec2(4.0, 2.0),
        Align2::LEFT_TOP,
        tr_with("Velocity · up to {}/s", &format!("{peak:.2}")),
        theme::font(9.0),
        theme::text_faint(),
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use prism_timeline::RationalTime;

    fn key(seconds: i64, value: f32, interpolation: KeyframeInterpolation) -> PropertyKeyframe {
        PropertyKeyframe {
            property: AnimatedProperty::Opacity,
            time: RationalTime::from_integer(seconds),
            value,
            interpolation,
        }
    }

    #[test]
    fn values_and_velocity_follow_the_ease() {
        let linear = [
            (0.0, key(0, 0.0, KeyframeInterpolation::Linear)),
            (1.0, key(2, 1.0, KeyframeInterpolation::Linear)),
        ];
        assert_eq!(value_at(&linear, 0.5), Some(0.5));
        assert!((velocity_at(&linear, 0.5, 2.0) - 0.5).abs() < 1e-3);
        let eased = [
            (
                0.0,
                key(0, 0.0, KeyframeInterpolation::Bezier(BezierEase::SMOOTH)),
            ),
            (1.0, key(2, 1.0, KeyframeInterpolation::Linear)),
        ];
        assert!(velocity_at(&eased, 0.02, 2.0) < velocity_at(&eased, 0.5, 2.0) / 4.0);
        assert_eq!(value_at(&eased, 1.5), Some(1.0));
    }

    #[test]
    fn built_in_eases_get_matching_handles() {
        assert_eq!(
            ease_of(KeyframeInterpolation::EaseInOut),
            BezierEase::SMOOTH
        );
        let straight = ease_of(KeyframeInterpolation::Linear);
        assert!((straight.progress(0.25) - 0.25).abs() < 2e-3);
        assert!(ease_of(KeyframeInterpolation::EaseIn).progress(0.2) < 0.1);
        assert!(ease_of(KeyframeInterpolation::EaseOut).progress(0.2) > 0.3);
    }
}
