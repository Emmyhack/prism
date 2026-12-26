//! Source monitor magnification and panning.

use super::Studio;
use crate::i18n::{en, tr};
use egui::{Color32, Rect, Sense, Stroke, StrokeKind, Ui, Vec2, pos2, vec2};

const LEVELS: [(u16, &str); 5] = [
    (0, en("Fit")),
    (25, "25%"),
    (50, "50%"),
    (100, "100%"),
    (200, "200%"),
];

#[derive(Clone, Copy, Default)]
struct View {
    percent: u16,
    pan: Vec2,
}

impl View {
    fn read(ui: &Ui) -> Self {
        ui.data(|data| data.get_temp(egui::Id::new("source-viewport")))
            .unwrap_or_default()
    }

    fn write(self, ui: &Ui) {
        ui.data_mut(|data| data.insert_temp(egui::Id::new("source-viewport"), self));
    }

    fn image_size(self, bounds: Rect, image: Vec2, pixels_per_point: f32) -> Vec2 {
        let scale = if self.percent == 0 {
            (bounds.width() / image.x).min(bounds.height() / image.y)
        } else {
            f32::from(self.percent) / (100.0 * pixels_per_point)
        };
        image * scale
    }
}

impl Studio {
    /// Paints the selected Source frame using its own fit/zoom/pan state.
    pub(super) fn source_view(&self, ui: &mut Ui, bounds: Rect) -> bool {
        let frame = self.ui.get_source_frame();
        let Some(texture) = self
            .ui
            .get_has_source_frame()
            .then(|| self.textures.get(ui.ctx(), &frame))
            .flatten()
        else {
            return false;
        };
        let mut view = View::read(ui);
        let image = texture.size_vec2();
        if image.x <= 0.0 || image.y <= 0.0 {
            return false;
        }
        let size = view.image_size(bounds, image, ui.ctx().pixels_per_point());
        let can_pan = size.x > bounds.width() || size.y > bounds.height();
        let response = ui
            .interact(
                bounds,
                ui.id().with("source-picture"),
                if can_pan {
                    Sense::drag()
                } else {
                    Sense::hover()
                },
            )
            .on_hover_cursor(if can_pan {
                egui::CursorIcon::Grab
            } else {
                egui::CursorIcon::Default
            });
        if response.dragged() {
            view.pan += response.drag_delta();
            let limit = ((size - bounds.size()) * 0.5).max(Vec2::ZERO);
            view.pan = view.pan.clamp(-limit, limit);
        }
        let shown = Rect::from_center_size(bounds.center() + view.pan, size);
        ui.painter().with_clip_rect(bounds).image(
            texture.id(),
            shown,
            Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
            Color32::WHITE,
        );
        if self.ui.get_show_safe_guides() {
            safe_guides(ui, bounds, shown);
        }
        let menu_rect =
            Rect::from_min_size(bounds.right_top() + vec2(-56.0, 5.0), vec2(50.0, 22.0));
        let quality_rect =
            Rect::from_min_size(bounds.right_top() + vec2(-112.0, 5.0), vec2(50.0, 22.0));
        self.source_quality_menu(ui, quality_rect);
        ui.scope_builder(egui::UiBuilder::new().max_rect(menu_rect), |ui| {
            let label = LEVELS
                .iter()
                .find(|(percent, _)| *percent == view.percent)
                .map_or(en("Fit"), |(_, label)| *label);
            egui::ComboBox::from_id_salt("source-monitor-zoom")
                .width(menu_rect.width())
                .selected_text(tr(label))
                .show_ui(ui, |ui| {
                    for (percent, label) in LEVELS {
                        if ui
                            .selectable_label(view.percent == percent, tr(label))
                            .clicked()
                        {
                            view = View {
                                percent,
                                pan: Vec2::ZERO,
                            };
                        }
                    }
                });
        });
        view.write(ui);
        true
    }

    /// The Source monitor's playback resolution menu.
    fn source_quality_menu(&self, ui: &mut Ui, quality_rect: Rect) {
        let resolution = self.ui.get_source_playback_resolution();
        ui.scope_builder(egui::UiBuilder::new().max_rect(quality_rect), |ui| {
            let label = super::super::playback_resolution::PlaybackResolution::CHOICES
                .into_iter()
                .find(|(value, _, _)| *value == resolution)
                .map_or(en("Full"), |(_, label, _)| label);
            egui::ComboBox::from_id_salt("source-playback-resolution")
                .width(quality_rect.width())
                .selected_text(tr(label))
                .show_ui(ui, |ui| {
                    for (value, label, command) in
                        super::super::playback_resolution::PlaybackResolution::CHOICES
                    {
                        if ui
                            .selectable_label(value == resolution, tr(label))
                            .clicked()
                        {
                            self.ui.invoke_command_invoked(
                                command.replace("playback.", "source.playback.").into(),
                            );
                        }
                    }
                });
        });
    }
}

/// Action- and title-safe margins (5% and 10%) over the shown picture.
fn safe_guides(ui: &Ui, bounds: Rect, shown: Rect) {
    let guide = Stroke::new(1.0, Color32::from_rgba_unmultiplied(0xbc, 0xb6, 0xd4, 0x80));
    for margin in [0.05, 0.1] {
        let inset = shown.shrink2(shown.size() * margin);
        ui.painter()
            .with_clip_rect(bounds)
            .rect_stroke(inset, 0.0, guide, StrokeKind::Inside);
    }
}
