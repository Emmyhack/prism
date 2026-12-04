use super::{Studio, theme};
use crate::native_ui::toolkit::Image;
use egui::{Align2, Id, Rect, Ui, pos2};
use prism_core::ProjectId;

#[derive(Clone)]
struct ReferenceFrame {
    project: ProjectId,
    image: Image,
}

impl Studio {
    pub(super) fn reference_monitor(&self, ui: &mut Ui, body: Rect) {
        let project = self
            .runtime
            .project
            .borrow()
            .as_ref()
            .map(|project| project.id);
        let id = Id::new("reference-frame");
        let reference = ui.data_mut(|data| {
            let reference = data.get_temp::<ReferenceFrame>(id)?;
            if Some(reference.project) == project {
                Some(reference)
            } else {
                data.remove::<ReferenceFrame>(id);
                None
            }
        });
        let footer_top = (body.bottom() - 32.0).max(body.top());
        let well = Rect::from_min_max(body.min, pos2(body.right(), footer_top));
        ui.painter().rect_filled(well, 0.0, theme::WELL);
        if !reference
            .as_ref()
            .is_some_and(|frame| self.textures.contain(ui, &frame.image, well))
        {
            ui.painter().text(
                well.center(),
                Align2::CENTER_CENTER,
                "Capture a Program frame to hold it here",
                theme::font(11.0),
                theme::TEXT_DIM,
            );
        }
        let footer = Rect::from_min_max(pos2(body.left(), footer_top), body.max);
        ui.scope_builder(egui::UiBuilder::new().max_rect(footer.shrink(4.0)), |ui| {
            ui.horizontal(|ui| {
                let capture = ui.add_enabled(
                    project.is_some() && self.ui.get_has_program_frame(),
                    egui::Button::new("Capture Program Frame"),
                );
                if capture.clicked()
                    && let Some(project) = project
                {
                    let image = self.ui.get_program_frame();
                    ui.data_mut(|data| data.insert_temp(id, ReferenceFrame { project, image }));
                }
                if ui
                    .add_enabled(reference.is_some(), egui::Button::new("Clear"))
                    .clicked()
                {
                    ui.data_mut(|data| data.remove::<ReferenceFrame>(id));
                }
            });
        });
    }
}
