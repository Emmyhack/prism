//! Display-only viewport controls for the Program monitor.

use super::Studio;
use egui::{Color32, Rect, Sense, Ui, Vec2, pos2, vec2};

const ZOOM_LEVELS: [(u16, &str); 5] = [
    (0, "Fit"),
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
    fn id() -> egui::Id {
        egui::Id::new("program-viewport")
    }

    fn read(ui: &Ui) -> Self {
        ui.data(|data| data.get_temp(Self::id()))
            .unwrap_or_default()
    }

    fn write(self, ui: &Ui) {
        ui.data_mut(|data| {
            data.insert_temp(Self::id(), self);
        });
    }

    fn size(self, bounds: Rect, canvas: Vec2, pixels_per_point: f32) -> Vec2 {
        let scale = if self.percent == 0 {
            (bounds.width() / canvas.x).min(bounds.height() / canvas.y)
        } else {
            f32::from(self.percent) / (100.0 * pixels_per_point)
        };
        canvas * scale
    }
}

fn pan_in_bounds(pan: Vec2, viewport: Vec2, image: Vec2) -> Vec2 {
    let limit = ((image - viewport) * 0.5).max(Vec2::ZERO);
    pan.clamp(-limit, limit)
}

impl Studio {
    pub(super) fn program_zoom_menu(&self, ui: &mut Ui, width: f32) {
        let view = View::read(ui);
        let label = ZOOM_LEVELS
            .into_iter()
            .find(|(percent, _)| *percent == view.percent)
            .map_or("Fit", |(_, label)| label);
        let menu = egui::ComboBox::from_id_salt("program-monitor-zoom")
            .width(width)
            .selected_text(label)
            .show_ui(ui, |ui| {
                for (percent, label) in ZOOM_LEVELS {
                    let option = ui.selectable_label(view.percent == percent, label);
                    #[cfg(test)]
                    self.probe
                        .borrow_mut()
                        .program_zoom_choices
                        .push((percent, option.rect));
                    if option.clicked() {
                        View {
                            percent,
                            pan: Vec2::ZERO,
                        }
                        .write(ui);
                    }
                }
            })
            .response
            .on_hover_text("Monitor zoom. Drag the picture to pan when zoomed in.");
        self.probe.borrow_mut().program_zoom = Some(menu.rect);
    }

    /// Paints the Program image and returns its onscreen bounds for safe guides.
    pub(super) fn program_view(&self, ui: &Ui, bounds: Rect, fit: bool) -> Option<Rect> {
        let texture = self
            .ui
            .get_has_program_frame()
            .then(|| self.ui.get_program_frame())
            .and_then(|image| self.textures.get(ui.ctx(), &image));
        let mut view = if fit { View::default() } else { View::read(ui) };
        let size = texture.as_ref().map(|texture| {
            #[allow(clippy::cast_precision_loss)]
            let canvas = vec2(
                self.ui.get_sequence_width() as f32,
                self.ui.get_sequence_height() as f32,
            );
            let source = if canvas.x > 0.0 && canvas.y > 0.0 {
                canvas
            } else {
                texture.size_vec2()
            };
            view.size(bounds, source, ui.ctx().pixels_per_point())
        });
        let can_pan = size.is_some_and(|size| size.x > bounds.width() || size.y > bounds.height());
        let response = ui.interact(
            bounds,
            ui.id().with("program-well"),
            if can_pan {
                Sense::click_and_drag()
            } else {
                Sense::click()
            },
        );
        if response.clicked() || response.drag_started() {
            self.ui.set_focused_panel("program".into());
        }
        let (texture, size) = texture.zip(size)?;
        let movement = if can_pan {
            response.drag_delta()
        } else {
            Vec2::ZERO
        };
        let pan = pan_in_bounds(view.pan + movement, bounds.size(), size);
        if pan != view.pan {
            view.pan = pan;
            view.write(ui);
        }
        if can_pan {
            response.on_hover_cursor(egui::CursorIcon::Grab);
        }
        let shown = Rect::from_center_size(bounds.center() + pan, size);
        ui.painter().with_clip_rect(bounds).image(
            texture.id(),
            shown,
            Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
            Color32::WHITE,
        );
        self.probe.borrow_mut().program_image = Some(shown);
        Some(shown)
    }
}

#[cfg(test)]
mod tests {
    use super::{Rect, Vec2, View, pan_in_bounds, pos2, vec2};

    #[test]
    fn fit_preserves_aspect_and_pixel_zoom_respects_display_scale() {
        let viewport = Rect::from_min_size(pos2(0.0, 0.0), vec2(560.0, 400.0));
        let landscape = vec2(1920.0, 1080.0);
        let fit = View::default().size(viewport, landscape, 2.0);
        assert!((fit.x - 560.0).abs() < 0.001);
        assert!((fit.y - 315.0).abs() < 0.001);
        let zoom = View {
            percent: 100,
            ..View::default()
        };
        assert_eq!(zoom.size(viewport, landscape, 2.0), vec2(960.0, 540.0));
        assert_eq!(
            pan_in_bounds(vec2(900.0, -900.0), viewport.size(), vec2(960.0, 540.0)),
            vec2(200.0, -70.0)
        );
        assert_eq!(
            pan_in_bounds(Vec2::splat(50.0), viewport.size(), fit),
            Vec2::ZERO
        );
    }
}
