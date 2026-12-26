//! The Mixer fader cap: drag it to ride a strip's gain, double-click it for
//! 0 dB; with the keyboard focus, the arrows move it a decibel at a time
//! (ten with Shift) and Home returns it to 0 dB. A drag sends `touch`, then `gain-live` as the gain changes, then
//! `release` with the final gain. While Program plays, tracks in Touch, Latch
//! or Write record the whole move as automation (`docs/QUESTIONS.md`,
//! "Continuous fader automation"). When stopped, the release sets the gain
//! as one edit.

use super::{Studio, theme};
use crate::i18n::{tr, tr_with};
use crate::native_ui::toolkit::Model as _;
use egui::{Rect, Sense, Stroke, Ui, pos2, vec2};

/// The bottom of the travel, just above silence.
const FLOOR_DB: f32 = -60.0;
/// The top of the travel, the largest track gain.
const TOP_DB: f32 = 12.0;

/// Where gain text ("+0.0 dB", "-6.5", "−∞ dB") sits on the travel, from 0
/// at the bottom to 1 at the top. Silence and unreadable text rest at 0.
pub(super) fn fader_fraction(gain_db: &str) -> f32 {
    gain_db
        .trim()
        .trim_end_matches("dB")
        .trim()
        .replace('−', "-")
        .parse::<f32>()
        .ok()
        .filter(|db| db.is_finite())
        .map_or(0.0, |db| {
            ((db - FLOOR_DB) / (TOP_DB - FLOOR_DB)).clamp(0.0, 1.0)
        })
}

/// The gain text for a cap dragged to `fraction` of the travel: tenths of a
/// dB, a catch within half a dB of unity, and silence at the very bottom.
pub(super) fn fader_gain_text(fraction: f32) -> String {
    if fraction <= 0.0 {
        return "-inf".to_owned();
    }
    let db = fraction.min(1.0).mul_add(TOP_DB - FLOOR_DB, FLOOR_DB);
    let db = if db.abs() < 0.5 {
        0.0
    } else {
        (db * 10.0).round() / 10.0
    };
    format!("{db:.1}")
}

/// The gain `steps` decibels from `gain_db` (the arrow keys on a focused
/// cap), kept within the travel; silence counts as its bottom.
pub(super) fn nudged_gain(gain_db: &str, steps: f32) -> f32 {
    let now = gain_db
        .trim()
        .trim_end_matches("dB")
        .trim()
        .replace('−', "-")
        .parse::<f32>()
        .ok()
        .filter(|db| db.is_finite())
        .unwrap_or(FLOOR_DB);
    ((now + steps).clamp(FLOOR_DB, TOP_DB) * 10.0).round() / 10.0
}

impl Studio {
    /// The draggable cap for strip `row` (-1 is the mix) in `slot`.
    pub(super) fn fader_cap(&self, ui: &mut Ui, slot: Rect, row: i32, gain_db: &str) {
        let id = ui.id().with(("mixer-fader", row));
        let live_id = id.with("live");
        let response = ui
            .interact(slot, id, Sense::click_and_drag())
            .on_hover_text(tr(
                "Drag to set the gain; double-click for 0 dB. While playing, tracks \
             in Touch, Latch or Write record the move.",
            ));
        let strip = if row < 0 {
            tr("Mix").into_owned()
        } else {
            usize::try_from(row)
                .ok()
                .and_then(|row| self.ui.get_mixer_tracks().row_data(row))
                .map(|track| track.name.to_string())
                .unwrap_or_default()
        };
        let name = tr_with("{} fader", &strip);
        let gain = f64::from(nudged_gain(gain_db, 0.0));
        response.widget_info(|| egui::WidgetInfo::slider(true, gain, &name));
        let travel = slot.shrink2(vec2(0.0, 5.0));
        #[cfg(test)]
        if row == 0 {
            self.probe.borrow_mut().mixer_fader = Some(travel);
        }
        if let Some(nudge) = super::widgets::nudge(ui, &response) {
            let gain = if nudge.reset {
                0.0
            } else {
                nudged_gain(gain_db, nudge.y)
            };
            self.mixer_action(row, "gain", &format!("{gain:.1}"));
        }
        if response.double_clicked() {
            self.mixer_action(row, "gain", "0");
        } else if response.drag_started() {
            self.mixer_action(row, "touch", "");
        }
        if response.dragged()
            && let Some(pointer) = response.interact_pointer_pos()
        {
            let fraction = ((travel.bottom() - pointer.y) / travel.height()).clamp(0.0, 1.0);
            let text = fader_gain_text(fraction);
            if ui.data(|data| data.get_temp::<String>(live_id)).as_deref() != Some(text.as_str()) {
                self.mixer_action(row, "gain-live", &text);
                ui.data_mut(|data| data.insert_temp(live_id, text));
            }
        }
        let live = ui.data(|data| data.get_temp::<String>(live_id));
        if response.drag_stopped() {
            ui.data_mut(|data| data.remove::<String>(live_id));
            self.mixer_action(row, "release", live.as_deref().unwrap_or(""));
        }
        let fraction = fader_fraction(live.as_deref().unwrap_or(gain_db));
        let painter = ui.painter();
        let x = slot.center().x;
        painter.line_segment(
            [pos2(x, travel.top()), pos2(x, travel.bottom())],
            Stroke::new(3.0, theme::WELL),
        );
        let unity = travel.bottom() - travel.height() * fader_fraction("0");
        painter.line_segment(
            [pos2(x - 8.0, unity), pos2(x + 8.0, unity)],
            Stroke::new(1.0, theme::text_faint()),
        );
        let y = travel.bottom() - travel.height() * fraction;
        let cap = Rect::from_center_size(pos2(x, y), vec2(slot.width() - 6.0, 10.0));
        let fill = if response.dragged() || response.hovered() {
            theme::ACCENT_HOVER
        } else {
            theme::ACCENT
        };
        painter.rect_filled(cap, 2.0, fill);
        painter.line_segment(
            [pos2(cap.left() + 3.0, y), pos2(cap.right() - 3.0, y)],
            Stroke::new(1.0, theme::ON_ACCENT),
        );
    }
}

#[cfg(test)]
pub(super) mod tests {
    use super::super::Studio;
    use super::super::offscreen::Offscreen;
    use super::{fader_fraction, fader_gain_text, nudged_gain};
    use std::cell::RefCell;

    type TestResult = Result<(), Box<dyn std::error::Error>>;

    /// Drags A1's cap from unity to the top of its travel: the strip sends
    /// touch, the live gains and a release with the final gain.
    pub(in crate::native_ui::egui_ui) fn drag_a_fader(
        screen: &mut Offscreen,
        studio: &Studio,
        actions: &RefCell<Vec<(i32, String, String)>>,
    ) -> TestResult {
        let travel = studio.probe.borrow().mixer_fader.ok_or("no fader")?;
        let from = egui::pos2(
            travel.center().x,
            travel.bottom() - travel.height() * fader_fraction("0.0"),
        );
        let button = |pos, pressed| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        let before = actions.borrow().len();
        let mut steps = vec![
            vec![egui::Event::PointerMoved(from)],
            vec![button(from, true)],
        ];
        for step in 1..=8_u8 {
            let at = from - egui::vec2(0.0, f32::from(step) * travel.height() / 6.0);
            steps.push(vec![egui::Event::PointerMoved(at)]);
        }
        let top = from - egui::vec2(0.0, travel.height() * 8.0 / 6.0);
        steps.push(vec![button(top, false)]);
        steps.push(Vec::new());
        for events in steps {
            screen.frame(events, |ui| studio.draw(ui))?;
        }
        let sent: Vec<(i32, String, String)> =
            actions.borrow().get(before..).unwrap_or_default().to_vec();
        assert_eq!(
            sent.first(),
            Some(&(0, "touch".to_owned(), String::new())),
            "{sent:?}"
        );
        assert!(
            sent.iter()
                .any(|(row, action, _)| *row == 0 && action == "gain-live"),
            "{sent:?}"
        );
        assert_eq!(
            sent.last(),
            Some(&(0, "release".to_owned(), "12.0".to_owned())),
            "{sent:?}"
        );
        Ok(())
    }

    #[test]
    fn the_travel_runs_from_silence_to_plus_twelve_and_catches_unity() {
        assert!(fader_fraction("−∞ dB").abs() < 1e-6);
        assert!((fader_fraction("+12.0 dB") - 1.0).abs() < 1e-6);
        assert!((fader_fraction("+0.0 dB") - 60.0 / 72.0).abs() < 1e-6);
        assert!((fader_fraction("-6.0") - 54.0 / 72.0).abs() < 1e-6);
        assert_eq!(fader_gain_text(0.0), "-inf");
        assert_eq!(fader_gain_text(1.0), "12.0");
        assert_eq!(fader_gain_text(60.3 / 72.0), "0.0");
        assert_eq!(fader_gain_text(54.0 / 72.0), "-6.0");
        for text in ["-6.0", "3.5", "-42.1"] {
            assert_eq!(fader_gain_text(fader_fraction(text)), text);
        }
    }

    #[test]
    fn arrow_keys_step_the_gain_within_the_travel() {
        assert!((nudged_gain("+0.0 dB", 1.0) - 1.0).abs() < 1e-6);
        assert!((nudged_gain("-6.5", -10.0) + 16.5).abs() < 1e-6);
        assert!((nudged_gain("+11.5 dB", 10.0) - 12.0).abs() < 1e-6);
        assert!((nudged_gain("−∞ dB", 1.0) + 59.0).abs() < 1e-6);
        assert!((nudged_gain("-59.5", -10.0) + 60.0).abs() < 1e-6);
    }
}
