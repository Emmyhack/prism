//! The Program monitor's Track Backward and Track Forward buttons for the
//! selected clip's mask (`crate::native_ui::mask_tracking`), and their
//! progress while tracking runs; under them, whether scale and rotation, or
//! the perspective of the plane under the mask, are tracked too.

use super::{Studio, theme};
use crate::i18n::{en, tr, tr_with};
use crate::native_ui::mask_tracking::{Direction, TrackMode};
use egui::{Align2, Rect, Ui, UiBuilder, pos2, vec2};
use std::time::Duration;

/// Where the chosen tracking mode is kept between frames.
const MODE_ID: &str = "program-mask-track-mode";

impl Studio {
    /// Offers to track the selected clip's mask, top right of `picture`.
    pub(super) fn program_mask_track(&self, ui: &mut Ui, picture: Option<Rect>) {
        {
            let mut probe = self.probe.borrow_mut();
            probe.program_mask_track = None;
            probe.program_mask_track_back = None;
            probe.program_mask_track_whole = None;
            probe.program_mask_track_perspective = None;
        }
        let Some(picture) = picture else {
            return;
        };
        let progress = self.runtime.mask_tracking_progress();
        let target = self.runtime.mask_target(&self.ui);
        if progress.is_none() && target.is_none() {
            return;
        }
        let mut mode = ui.data(|data| {
            data.get_temp::<TrackMode>(egui::Id::new(MODE_ID))
                .unwrap_or(TrackMode::Position)
        });
        if progress.is_none()
            && let Some(target) = &target
        {
            mode = self.program_mask_track_mode(ui, picture, &target.kind, mode);
        }
        let area = Rect::from_min_size(
            pos2(picture.right() - 268.0, picture.top() + 8.0),
            vec2(260.0, 24.0),
        );
        ui.scope_builder(UiBuilder::new().max_rect(area), |ui| {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if let Some(done) = progress {
                    if ui.button(tr("Stop")).clicked() {
                        self.runtime.stop_mask_tracking();
                    }
                    ui.painter().text(
                        ui.cursor().right_center() - vec2(6.0, 0.0),
                        Align2::RIGHT_CENTER,
                        tr_with("Tracking {}%", &format!("{:.0}", done * 100.0)),
                        theme::font(10.0),
                        theme::TEXT,
                    );
                    ui.ctx().request_repaint_after(Duration::from_millis(100));
                } else {
                    // Right to left: Forward is placed first, at the edge.
                    for (direction, label, hint) in [
                        (
                            Direction::Forward,
                            en("Track Forward"),
                            en(
                                "Move the mask with what is under its centre, from the playhead \
                             to the end of the clip",
                            ),
                        ),
                        (
                            Direction::Backward,
                            en("Track Backward"),
                            en(
                                "Move the mask with what is under its centre, from the playhead \
                             back to the start of the clip",
                            ),
                        ),
                    ] {
                        let track = ui.button(tr(label)).on_hover_text(tr(hint));
                        {
                            let mut probe = self.probe.borrow_mut();
                            match direction {
                                Direction::Forward => probe.program_mask_track = Some(track.rect),
                                Direction::Backward => {
                                    probe.program_mask_track_back = Some(track.rect);
                                }
                            }
                        }
                        if track.clicked()
                            && let Err(error) =
                                self.runtime.start_mask_tracking(&self.ui, direction, mode)
                        {
                            self.ui.set_feedback(error.into());
                        }
                    }
                }
            });
        });
    }

    /// The toggles for what tracking follows of a `kind` mask, under the
    /// track buttons; the mode they leave.
    fn program_mask_track_mode(
        &self,
        ui: &mut Ui,
        picture: Rect,
        kind: &prism_project::VideoEffectKind,
        mut mode: TrackMode,
    ) -> TrackMode {
        let mode_id = egui::Id::new(MODE_ID);
        // A Mask has no angle, so only its size follows.
        let label = match kind {
            prism_project::VideoEffectKind::PathMask { .. } => en("Scale & Rotation"),
            _ => en("Scale"),
        };
        let row = Rect::from_min_size(
            pos2(picture.right() - 308.0, picture.top() + 36.0),
            vec2(300.0, 20.0),
        );
        ui.scope_builder(UiBuilder::new().max_rect(row), |ui| {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                // Right to left: Perspective is placed first, at the edge.
                for (choice, label, hint) in [
                    (
                        TrackMode::Perspective,
                        en("Perspective"),
                        en(
                            "Follow the flat surface under the mask (a sign, a screen, a \
                         wall) as it moves, turns and tilts away, from many points \
                         inside the mask",
                        ),
                    ),
                    (
                        TrackMode::ScaleRotation,
                        label,
                        en("Also follow how the subject grows, shrinks and turns, by \
                         tracking two points either side of the mask's centre"),
                    ),
                ] {
                    let mut on = mode == choice;
                    let toggle = ui.checkbox(&mut on, tr(label)).on_hover_text(tr(hint));
                    {
                        let mut probe = self.probe.borrow_mut();
                        match choice {
                            TrackMode::Perspective => {
                                probe.program_mask_track_perspective = Some(toggle.rect);
                            }
                            _ => probe.program_mask_track_whole = Some(toggle.rect),
                        }
                    }
                    if toggle.changed() {
                        mode = if on { choice } else { TrackMode::Position };
                        ui.data_mut(|data| data.insert_temp(mode_id, mode));
                    }
                }
            });
        });
        mode
    }
}
