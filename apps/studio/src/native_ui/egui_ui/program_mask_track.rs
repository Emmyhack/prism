//! The Program monitor's Track Backward and Track Forward buttons for the
//! selected clip's mask (`crate::native_ui::mask_tracking`), and their
//! progress while tracking runs; under them, whether scale and rotation are
//! tracked too.

use super::{Studio, theme};
use crate::native_ui::mask_tracking::Direction;
use egui::{Align2, Rect, Ui, UiBuilder, pos2, vec2};
use std::time::Duration;

impl Studio {
    /// Offers to track the selected clip's mask, top right of `picture`.
    pub(super) fn program_mask_track(&self, ui: &mut Ui, picture: Option<Rect>) {
        {
            let mut probe = self.probe.borrow_mut();
            probe.program_mask_track = None;
            probe.program_mask_track_back = None;
            probe.program_mask_track_whole = None;
        }
        let Some(picture) = picture else {
            return;
        };
        let progress = self.runtime.mask_tracking_progress();
        let target = self.runtime.mask_target(&self.ui);
        if progress.is_none() && target.is_none() {
            return;
        }
        let whole_id = egui::Id::new("program-mask-track-whole");
        let mut whole = ui.data(|data| data.get_temp::<bool>(whole_id).unwrap_or(false));
        if progress.is_none()
            && let Some(target) = &target
        {
            // A Mask has no angle, so only its size follows.
            let label = match target.kind {
                prism_project::VideoEffectKind::PathMask { .. } => "Scale & Rotation",
                _ => "Scale",
            };
            let row = Rect::from_min_size(
                pos2(picture.right() - 268.0, picture.top() + 36.0),
                vec2(260.0, 20.0),
            );
            ui.scope_builder(UiBuilder::new().max_rect(row), |ui| {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let toggle = ui.checkbox(&mut whole, label).on_hover_text(
                        "Also follow how the subject grows, shrinks and turns, by tracking \
                         two points either side of the mask's centre",
                    );
                    self.probe.borrow_mut().program_mask_track_whole = Some(toggle.rect);
                    if toggle.changed() {
                        ui.data_mut(|data| data.insert_temp(whole_id, whole));
                    }
                });
            });
        }
        let area = Rect::from_min_size(
            pos2(picture.right() - 268.0, picture.top() + 8.0),
            vec2(260.0, 24.0),
        );
        ui.scope_builder(UiBuilder::new().max_rect(area), |ui| {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if let Some(done) = progress {
                    if ui.button("Stop").clicked() {
                        self.runtime.stop_mask_tracking();
                    }
                    ui.painter().text(
                        ui.cursor().right_center() - vec2(6.0, 0.0),
                        Align2::RIGHT_CENTER,
                        format!("Tracking {:.0}%", done * 100.0),
                        theme::font(10.0),
                        theme::TEXT,
                    );
                    ui.ctx().request_repaint_after(Duration::from_millis(100));
                } else {
                    // Right to left: Forward is placed first, at the edge.
                    for (direction, label, hint) in [
                        (
                            Direction::Forward,
                            "Track Forward",
                            "Move the mask with what is under its centre, from the playhead \
                             to the end of the clip",
                        ),
                        (
                            Direction::Backward,
                            "Track Backward",
                            "Move the mask with what is under its centre, from the playhead \
                             back to the start of the clip",
                        ),
                    ] {
                        let track = ui.button(label).on_hover_text(hint);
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
                                self.runtime.start_mask_tracking(&self.ui, direction, whole)
                        {
                            self.ui.set_feedback(error.into());
                        }
                    }
                }
            });
        });
    }
}
