//! Trim mode's two-up in the Program monitor: the outgoing frame on the
//! left, the incoming frame on the right, the trimmed side outlined in
//! violet, and the trim controls beneath (`native_ui/trim_mode.rs`).

use super::widgets::Action;
use super::{Studio, theme};
use crate::i18n::{en, tr, tr_with};
use crate::native_ui::trim_mode::TrimSide;
use egui::{Align2, Rect, Sense, Stroke, StrokeKind, Ui, pos2, vec2};

/// The control row's buttons: label, hover text and command.
const CONTROLS: [(&str, &str, &str); 8] = [
    (
        en("◀ Edit"),
        en("Previous edit on this track"),
        "trim.previous",
    ),
    (
        "−5",
        en("Trim five frames earlier · Ctrl/⌘ Shift ←"),
        "trim.backward_many",
    ),
    (
        "−1",
        en("Trim one frame earlier · Ctrl/⌘ ←"),
        "trim.backward",
    ),
    ("+1", en("Trim one frame later · Ctrl/⌘ →"), "trim.forward"),
    (
        "+5",
        en("Trim five frames later · Ctrl/⌘ Shift →"),
        "trim.forward_many",
    ),
    (en("Edit ▶"), en("Next edit on this track"), "trim.next"),
    (
        en("Play Around"),
        en("Play two seconds either side of the edit"),
        "trim.play_around",
    ),
    (en("Exit"), en("Leave Trim mode · Esc"), "trim.exit"),
];

/// Points of horizontal drag per trimmed frame in the two-up.
const DRAG_POINTS: f32 = 6.0;

/// Frames a horizontal drag of `dx` points trims; right is later.
#[allow(clippy::cast_possible_truncation)]
fn drag_frames(dx: f32) -> i64 {
    (dx / DRAG_POINTS).round() as i64
}

impl Studio {
    /// Whether Trim mode replaces the Program picture.
    pub(super) fn trim_active(&self) -> bool {
        self.runtime.trim.borrow().is_some()
    }

    /// Draws the two-up and its controls in `well`.
    pub(super) fn program_trim(&self, ui: &mut Ui, well: Rect) {
        let painter = ui.painter().clone();
        painter.rect_filled(well, 0.0, theme::WELL);
        let bar = Rect::from_min_max(pos2(well.left(), well.bottom() - 34.0), well.max);
        let sides = Rect::from_min_max(well.min, pos2(well.right(), bar.top()));
        let (images, captions, side) = {
            let trim = self.runtime.trim.borrow();
            let Some(session) = trim.as_ref() else {
                return;
            };
            (
                session.frames.each_ref().map(|frame| frame.image.clone()),
                session.frames.each_ref().map(|frame| frame.caption.clone()),
                session.side,
            )
        };
        let half = (sides.width() - 6.0) / 2.0;
        for (index, (image, caption)) in images.iter().zip(&captions).enumerate() {
            #[allow(clippy::cast_precision_loss)]
            let rect = Rect::from_min_size(
                sides.min + vec2(index as f32 * (half + 6.0), 0.0),
                vec2(half, sides.height()),
            );
            let picture = Rect::from_min_max(rect.min + vec2(0.0, 20.0), rect.max);
            painter.text(
                pos2(rect.left() + 6.0, rect.top() + 10.0),
                Align2::LEFT_CENTER,
                caption,
                egui::FontId::monospace(11.0),
                theme::TEXT,
            );
            let shown = image
                .as_ref()
                .is_some_and(|image| self.textures.contain(ui, image, picture));
            if !shown {
                painter.text(
                    picture.center(),
                    Align2::CENTER_CENTER,
                    tr("Decoding frame…"),
                    theme::font(11.0),
                    theme::text_faint(),
                );
            }
            let trimmed = match side {
                TrimSide::Roll => true,
                TrimSide::Out => index == 0,
                TrimSide::In => index == 1,
            };
            if trimmed {
                painter.rect_stroke(
                    picture,
                    0.0,
                    Stroke::new(2.0, theme::ACCENT),
                    StrokeKind::Inside,
                );
            }
            self.trim_picture_input(ui, &painter, picture, index);
        }
        if let Some(tracks) = self.runtime.trim_tracks() {
            painter.text(
                pos2(well.center().x, well.top() + 10.0),
                Align2::CENTER_CENTER,
                tr_with("Trimming {}", &tracks),
                egui::FontId::monospace(11.0),
                theme::ACCENT_TEXT,
            );
        }
        self.trim_controls(ui, bar, side);
    }

    /// A picture of the two-up: a click picks its side; a drag trims it
    /// (#710), Ctrl/⌘-drag rolls.
    fn trim_picture_input(&self, ui: &Ui, painter: &egui::Painter, picture: Rect, index: usize) {
        let response = ui
            .interact(
                picture,
                ui.id().with(("trim-side", index)),
                Sense::click_and_drag(),
            )
            .on_hover_cursor(egui::CursorIcon::ResizeHorizontal)
            .on_hover_text(if index == 0 {
                tr("Trim the outgoing clip's out point (ripple) · drag to trim, Ctrl/⌘-drag to roll")
            } else {
                tr("Trim the incoming clip's in point (ripple) · drag to trim, Ctrl/⌘-drag to roll")
            });
        #[cfg(test)]
        {
            self.probe.borrow_mut().trim_pictures[index] = Some(picture);
        }
        // Dragging trims (#710): a frame per DRAG_POINTS, committed on
        // release.
        let frames = super::timeline_lanes::drag_delta(ui, &response)
            .map_or(0, |delta| drag_frames(delta.x));
        if response.dragged() && frames != 0 {
            painter.text(
                picture.center(),
                Align2::CENTER_CENTER,
                tr_with("{} frames", &format!("{frames:+}")),
                egui::FontId::monospace(16.0),
                theme::TEXT_STRONG,
            );
        }
        if response.drag_stopped() {
            let side = if ui.input(|input| input.modifiers.command) {
                TrimSide::Roll
            } else if index == 0 {
                TrimSide::Out
            } else {
                TrimSide::In
            };
            if let Err(error) = self.runtime.drag_trim(&self.ui, side, frames) {
                self.ui.set_feedback(error.into());
            }
        } else if response.clicked() {
            self.ui.invoke_command_invoked(
                if index == 0 {
                    "trim.side.out"
                } else {
                    "trim.side.in"
                }
                .into(),
            );
        }
    }

    /// Out, Roll and In, then the trim and playback buttons.
    fn trim_controls(&self, ui: &mut Ui, bar: Rect, side: TrimSide) {
        let mut row = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(bar.shrink2(vec2(6.0, 4.0)))
                .layout(egui::Layout::left_to_right(egui::Align::Center)),
        );
        for (label, hint, choice, command) in [
            (
                en("Out"),
                en("Ripple the outgoing clip's out point"),
                TrimSide::Out,
                "trim.side.out",
            ),
            (
                en("Roll"),
                en("Move the edit; neither clip's neighbours move"),
                TrimSide::Roll,
                "trim.side.roll",
            ),
            (
                en("In"),
                en("Ripple the incoming clip's in point"),
                TrimSide::In,
                "trim.side.in",
            ),
        ] {
            if Action::new(label)
                .hint(hint)
                .active(side == choice)
                .show(&mut row, &self.icons)
                .clicked()
            {
                self.ui.invoke_command_invoked(command.into());
            }
        }
        row.separator();
        for (label, hint, command) in CONTROLS {
            if label == "Play Around" {
                row.separator();
            }
            if Action::new(label)
                .hint(hint)
                .quiet()
                .show(&mut row, &self.icons)
                .clicked()
            {
                self.ui.invoke_command_invoked(command.into());
            }
        }
    }
}
