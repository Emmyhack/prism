//! Program comparison with the Reference Monitor's held frame: side by
//! side, or a split wipe over the picture with a draggable divider.

use super::{Studio, theme, widgets::Action};
use crate::i18n::{en, tr};
use egui::{Align2, Id, Rect, Sense, Stroke, Ui, pos2, vec2};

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

    fn split_chosen(ui: &Ui) -> bool {
        ui.data(|data| data.get_temp(Id::new("program-comparison-split")))
            .unwrap_or(false)
    }

    /// 0 single, 1 side by side, 2 split.
    pub(super) fn comparison_mode(ui: &Ui) -> i32 {
        match (Self::comparison_enabled(ui), Self::split_chosen(ui)) {
            (false, _) => 0,
            (true, false) => 1,
            (true, true) => 2,
        }
    }

    /// Chooses a comparison, holding the Program frame first when there is
    /// no reference yet.
    pub(super) fn choose_comparison(&self, ui: &Ui, mode: i32) {
        if mode == 0 {
            Self::set_comparison(ui, false);
            return;
        }
        if self.reference_frame(ui).is_some() || self.capture_reference(ui) {
            ui.data_mut(|data| data.insert_temp(Id::new("program-comparison-split"), mode == 2));
            Self::set_comparison(ui, true);
        }
    }

    /// In split comparison, draws the reference over the left of `picture`
    /// up to the divider, which drags.
    pub(super) fn program_split(&self, ui: &mut Ui, picture: Rect) {
        if Self::comparison_mode(ui) != 2 {
            return;
        }
        let Some(texture) = self
            .reference_frame(ui)
            .and_then(|image| self.textures.get(ui.ctx(), &image))
        else {
            return;
        };
        let id = Id::new("program-split-at");
        let at: f32 = ui.data(|data| data.get_temp(id)).unwrap_or(0.5);
        let x = picture.left() + picture.width() * at;
        let handle =
            Rect::from_center_size(pos2(x, picture.center().y), vec2(12.0, picture.height()));
        let response = ui
            .interact(handle, ui.id().with("program-split"), Sense::drag())
            .on_hover_cursor(egui::CursorIcon::ResizeHorizontal);
        if response.dragged()
            && let Some(pointer) = response.interact_pointer_pos()
        {
            let at = ((pointer.x - picture.left()) / picture.width().max(1.0)).clamp(0.0, 1.0);
            ui.data_mut(|data| data.insert_temp(id, at));
        }
        super::widgets::describe(&response, egui::WidgetType::Slider, "Wipe divider");
        // With the keyboard focus, the arrows move the divider a hundredth of
        // the picture (a tenth with Shift) and Home centres it.
        if let Some(nudge) = super::widgets::nudge(ui, &response) {
            let moved = if nudge.reset {
                0.5
            } else {
                (at + nudge.x * 0.01).clamp(0.0, 1.0)
            };
            ui.data_mut(|data| data.insert_temp(id, moved));
            ui.ctx().request_repaint();
        }
        let shown = Rect::from_min_max(picture.min, pos2(x, picture.bottom()));
        let uv = Rect::from_min_max(pos2(0.0, 0.0), pos2(at, 1.0));
        let painter = ui.painter();
        painter.image(texture.id(), shown, uv, egui::Color32::WHITE);
        painter.vline(x, picture.y_range(), Stroke::new(2.0, theme::ACCENT));
        for (anchor, align, name) in [
            (
                pos2(picture.left() + 8.0, picture.top() + 8.0),
                Align2::LEFT_TOP,
                en("Reference"),
            ),
            (
                pos2(picture.right() - 8.0, picture.top() + 8.0),
                Align2::RIGHT_TOP,
                en("Program"),
            ),
        ] {
            painter.text(
                anchor,
                align,
                tr(name),
                theme::font(10.0),
                theme::TEXT_STRONG,
            );
        }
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
            } else {
                self.choose_comparison(ui, 1);
            }
        }
    }

    /// Draws the reference pane and returns the bounds of the live Program picture.
    pub(super) fn program_comparison(&self, ui: &mut Ui, well: Rect) -> (Rect, bool) {
        if Self::comparison_mode(ui) != 1 {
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
        Stroke::new(1.0, theme::border()),
    );
    for (pane, name) in [(left, en("Reference")), (right, live_name)] {
        ui.painter().text(
            pos2(pane.left() + 8.0, well.top() + 12.0),
            Align2::LEFT_CENTER,
            crate::i18n::tr(name),
            theme::font(11.0),
            theme::text_dim(),
        );
    }
    (left, right)
}
