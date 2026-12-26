//! Display-only viewport controls for the Program monitor.

use super::Studio;
use crate::i18n::{en, tr};
use egui::{Color32, Rect, Sense, Ui, Vec2, pos2, vec2};

const ZOOM_LEVELS: [(u16, &str); 5] = [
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
            .map_or(en("Fit"), |(_, label)| label);
        let menu = egui::ComboBox::from_id_salt("program-monitor-zoom")
            .width(width)
            .selected_text(tr(label))
            .show_ui(ui, |ui| {
                for (percent, label) in ZOOM_LEVELS {
                    let option = ui.selectable_label(view.percent == percent, tr(label));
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
            .on_hover_text(tr("Monitor zoom. Drag the picture to pan when zoomed in."));
        self.probe.borrow_mut().program_zoom = Some(menu.rect);
    }

    /// Paints the Program image and returns its onscreen bounds for safe guides.
    pub(super) fn program_view(&self, ui: &Ui, bounds: Rect, fit: bool) -> Option<Rect> {
        // During GPU playback the frame is in the GPU's texture.
        let texture = if self.ui.get_program_on_gpu() {
            self.textures.program_gpu()
        } else {
            None
        }
        .or_else(|| {
            self.ui
                .get_has_program_frame()
                .then(|| self.ui.get_program_frame())
                .and_then(|image| self.textures.get(ui.ctx(), &image))
                .map(|texture| (texture.id(), texture.size_vec2()))
        })
        .filter(|_| self.ui.get_has_program_frame());
        let mut view = if fit { View::default() } else { View::read(ui) };
        let size = texture.as_ref().map(|(_, size)| {
            #[allow(clippy::cast_precision_loss)]
            let canvas = vec2(
                self.ui.get_sequence_width() as f32,
                self.ui.get_sequence_height() as f32,
            );
            let source = if canvas.x > 0.0 && canvas.y > 0.0 {
                canvas
            } else {
                *size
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
        super::widgets::describe(&response, egui::WidgetType::Image, "Program monitor");
        if response.clicked() || response.drag_started() {
            self.ui.set_focused_panel("program".into());
        }
        let (texture, size) = texture.zip(size)?;
        let picking = self.ui.colour_picking();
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
        let shown = Rect::from_center_size(bounds.center() + pan, size);
        if picking {
            self.pick_colour(&response, shown);
        } else if can_pan {
            response.on_hover_cursor(egui::CursorIcon::Grab);
        }
        ui.painter().with_clip_rect(bounds).image(
            texture.0,
            shown,
            Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
            Color32::WHITE,
        );
        self.probe.borrow_mut().program_image = Some(shown);
        Some(shown)
    }
}

impl Studio {
    /// While an eyedropper is armed: a crosshair over the picture, and a
    /// click there sets the HSL Secondary key colour, or the Colour Mask's
    /// the eyedropper was armed for.
    fn pick_colour(&self, response: &egui::Response, shown: Rect) {
        let Some(at) = response.hover_pos().filter(|at| shown.contains(*at)) else {
            return;
        };
        response.ctx.set_cursor_icon(egui::CursorIcon::Crosshair);
        if !response.clicked() {
            return;
        }
        self.ui.set_colour_picking(false);
        let frame = self.ui.get_program_frame();
        let uv = pos2(
            (at.x - shown.left()) / shown.width(),
            (at.y - shown.top()) / shown.height(),
        );
        if let Some([hue, saturation, lightness]) = frame
            .pixels()
            .and_then(|image| crate::native_ui::colour_ui::key_at(image, uv))
        {
            if let Some(index) = self.ui.colour_pick_effect() {
                if let Err(error) =
                    self.runtime
                        .set_effect_key(&self.ui, index, [hue, saturation, lightness])
                {
                    self.ui.set_feedback(error.into());
                }
            } else {
                self.ui.invoke_command_invoked(
                    format!("colour.set.secondary.0={hue:.1},1={saturation:.3},2={lightness:.3}")
                        .into(),
                );
            }
        }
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
