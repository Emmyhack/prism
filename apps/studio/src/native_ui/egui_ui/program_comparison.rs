//! Side-by-side Program comparison using the Reference Monitor's held frame.

use super::{Studio, theme, widgets::Action};
use egui::{Align2, Id, Rect, Stroke, Ui, pos2, vec2};

impl Studio {
    pub(super) fn comparison_enabled(ui: &Ui) -> bool {
        ui.data(|data| data.get_temp(Id::new("program-comparison")))
            .unwrap_or(false)
    }

    fn set_comparison(ui: &Ui, enabled: bool) {
        ui.data_mut(|data| {
            data.insert_temp(Id::new("program-comparison"), enabled);
        });
    }

    pub(super) fn program_compare_button(&self, ui: &mut Ui, rect: Rect) {
        let has_reference = self.reference_frame(ui).is_some();
        let active = has_reference && Self::comparison_enabled(ui);
        let can_capture = self.can_capture_reference();
        let button = Action::new("Compare")
            .hint("Compare Program with a held reference frame")
            .quiet()
            .active(active)
            .enabled(has_reference || can_capture)
            .show_at(ui, &self.icons, rect);
        self.probe.borrow_mut().program_compare = Some(button.rect);
        if button.clicked() {
            if active {
                Self::set_comparison(ui, false);
            } else if has_reference || self.capture_reference(ui) {
                Self::set_comparison(ui, true);
            }
        }
    }

    /// Draws the reference pane and returns the bounds of the live Program picture.
    pub(super) fn program_comparison(&self, ui: &mut Ui, well: Rect) -> (Rect, bool) {
        if !Self::comparison_enabled(ui) {
            return (well, false);
        }
        let Some(reference) = self.reference_frame(ui) else {
            Self::set_comparison(ui, false);
            return (well, false);
        };
        let (left, right) = comparison_panes(ui, well, "Program");
        if self.set_reference_button(
            ui,
            left,
            "Hold the current Program frame as the comparison reference",
            self.can_capture_reference(),
        ) {
            self.capture_reference(ui);
        }
        self.textures.contain(ui, &reference, left);
        (right, true)
    }

    pub(super) fn set_reference_button(
        &self,
        ui: &mut Ui,
        pane: Rect,
        hint: &str,
        enabled: bool,
    ) -> bool {
        let rect = Rect::from_min_size(
            pos2(pane.right() - 106.0, pane.top() - 24.0),
            vec2(106.0, 22.0),
        );
        Action::new("Set Reference")
            .quiet()
            .hint(hint)
            .enabled(enabled)
            .show_at(ui, &self.icons, rect)
            .clicked()
    }
}

pub(super) fn comparison_panes(ui: &Ui, well: Rect, live_name: &str) -> (Rect, Rect) {
    let center = well.center().x;
    let top = (well.top() + 24.0).min(well.bottom());
    let left = Rect::from_min_max(pos2(well.left(), top), pos2(center - 3.0, well.bottom()));
    let right = Rect::from_min_max(pos2(center + 3.0, top), well.max);
    ui.painter().line_segment(
        [pos2(center, well.top()), pos2(center, well.bottom())],
        Stroke::new(1.0, theme::BORDER),
    );
    for (pane, name) in [(left, "Reference"), (right, live_name)] {
        ui.painter().text(
            pos2(pane.left() + 8.0, well.top() + 12.0),
            Align2::LEFT_CENTER,
            name,
            theme::font(11.0),
            theme::TEXT_DIM,
        );
    }
    (left, right)
}
