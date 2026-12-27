//! Floating panels (#640): each floating Source group panel is drawn in
//! its own window, an operating-system window where the platform allows
//! one (else a window inside Studio's), with a Dock button. Closing the
//! window docks the panel too.

use super::widgets::Action;
use super::{Studio, theme};
use crate::i18n::{en, tr, tr_with};
use crate::native_ui::floating_panels as floating;
use egui::{Align2, Rect, Ui, pos2, vec2};

const HEADER: f32 = 30.0;

/// The window of floating panel `id`.
pub(super) fn viewport(id: &str) -> egui::ViewportId {
    egui::ViewportId::from_hash_of(("prism-floating", id))
}

/// Where a tab's Undock Panel asks to float its panel, for its group to
/// act on after drawing.
pub(super) fn request_undock(ctx: &egui::Context, id: &str) {
    ctx.data_mut(|data| data.insert_temp(egui::Id::new("prism-undock"), id.to_owned()));
}

/// The panel a tab asked to float this frame, if any.
pub(super) fn take_undock(ctx: &egui::Context) -> Option<String> {
    ctx.data_mut(|data| data.remove_temp::<String>(egui::Id::new("prism-undock")))
}

impl Studio {
    /// Every floating panel's window.
    pub(super) fn floating_windows(&self, ctx: &egui::Context) {
        let screen = ctx
            .input(|input| input.viewport().monitor_size)
            .filter(|size| size.x > 0.0 && size.y > 0.0)
            .map_or_else(
                || ctx.content_rect(),
                |size| Rect::from_min_size(egui::Pos2::ZERO, size),
            );
        for saved in self.ui.get_floating_panels() {
            let panel = floating::on_screen(&saved, screen);
            if panel != saved {
                floating::moved(
                    &self.ui,
                    &panel.id,
                    Rect::from_min_size(pos2(panel.x, panel.y), vec2(panel.width, panel.height)),
                );
            }
            let id = panel.id.clone();
            let title = tr(floating::name(&id)).into_owned();
            let builder = egui::ViewportBuilder::default()
                .with_title(title)
                .with_position(pos2(panel.x, panel.y))
                .with_inner_size(vec2(panel.width, panel.height))
                .with_min_inner_size(vec2(160.0, 160.0));
            ctx.show_viewport_immediate(viewport(&id), builder, |ui, class| {
                self.floating_window(ui, class, &id);
            });
        }
    }

    fn floating_window(&self, ui: &mut Ui, class: egui::ViewportClass, id: &str) {
        let native = class != egui::ViewportClass::EmbeddedWindow;
        if native {
            // A window of its own has its own keys.
            self.keyboard(ui.ctx());
        }
        let rect = ui.max_rect();
        #[cfg(test)]
        self.probe.borrow_mut().floating.push((id.to_owned(), rect));
        self.floating_body(ui, rect, id);
        if native {
            let (outer, inner, closing) = ui.ctx().input(|input| {
                let viewport = input.viewport();
                (
                    viewport.outer_rect,
                    viewport.inner_rect,
                    viewport.close_requested(),
                )
            });
            if let (Some(outer), Some(inner)) = (outer, inner) {
                floating::moved(&self.ui, id, Rect::from_min_size(outer.min, inner.size()));
            }
            if closing {
                floating::dock(&self.ui, id);
            }
        }
    }

    /// The panel's name and Dock button above the panel itself.
    fn floating_body(&self, ui: &mut Ui, rect: Rect, id: &str) {
        let painter = ui.painter().clone();
        painter.rect_filled(rect, 0.0, theme::PANEL);
        let header = Rect::from_min_size(rect.min, vec2(rect.width(), HEADER));
        painter.rect_filled(header, 0.0, theme::HEADER);
        painter.text(
            pos2(header.left() + 10.0, header.center().y),
            Align2::LEFT_CENTER,
            tr(floating::name(id)),
            theme::bold(12.0),
            theme::TEXT_STRONG,
        );
        let dock = Rect::from_min_size(
            pos2(header.right() - 64.0, header.top() + 4.0),
            vec2(58.0, HEADER - 8.0),
        );
        if Action::new(en("Dock"))
            .hint(tr_with(
                "Put {} back in its panel group",
                &tr(floating::name(id)),
            ))
            .quiet()
            .show_at(ui, &self.icons, dock)
            .clicked()
        {
            floating::dock(&self.ui, id);
            return;
        }
        let body = Rect::from_min_max(pos2(rect.left(), header.bottom()), rect.max);
        let mut ui = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(body)
                .id_salt(("floating", id)),
        );
        match id {
            "Properties" => self.effect_controls(&mut ui, body),
            "Selection Properties" => self.properties_panel(&mut ui, body),
            "Mixer" => self.mixer(&mut ui, body),
            "Clip Mixer" => self.clip_mixer(&mut ui, body),
            "Colour" => self.colour_panel(&mut ui, body),
            "Scopes" => self.scopes(&mut ui, body),
            "Sound" => self.sound_panel(&mut ui, body),
            "Timecode" => self.timecode_panel(&mut ui, body),
            _ => self.reference_monitor(&mut ui, body),
        }
    }
}
