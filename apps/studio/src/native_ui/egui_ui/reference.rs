use super::{Studio, theme};
use crate::i18n::tr;
use crate::native_ui::toolkit::Image;
use egui::{Align2, Id, Rect, Ui, pos2};
use prism_core::ProjectId;

#[derive(Clone)]
struct ReferenceFrame {
    project: ProjectId,
    image: Image,
}

impl Studio {
    fn reference_project(&self) -> Option<ProjectId> {
        self.runtime
            .project
            .borrow()
            .as_ref()
            .map(|project| project.id)
    }

    pub(super) fn can_capture_reference(&self) -> bool {
        self.ui.get_has_program_frame() && self.reference_project().is_some()
    }

    pub(super) fn capture_reference(&self, ui: &Ui) -> bool {
        if !self.can_capture_reference() {
            return false;
        }
        let Some(project) = self.reference_project() else {
            return false;
        };
        let image = self.ui.get_program_frame();
        ui.data_mut(|data| {
            data.insert_temp(
                Id::new("reference-frame"),
                ReferenceFrame { project, image },
            );
        });
        true
    }

    /// Holds `image` as the reference frame (#729), as Hold does with the
    /// Program frame.
    pub(super) fn hold_reference(&self, ui: &Ui, image: Image) -> bool {
        let Some(project) = self.reference_project() else {
            return false;
        };
        ui.data_mut(|data| {
            data.insert_temp(
                Id::new("reference-frame"),
                ReferenceFrame { project, image },
            );
        });
        true
    }

    pub(super) fn reference_frame(&self, ui: &Ui) -> Option<Image> {
        let project = self.reference_project();
        let id = Id::new("reference-frame");
        ui.data_mut(|data| {
            let reference = data.get_temp::<ReferenceFrame>(id)?;
            if Some(reference.project) == project {
                Some(reference.image)
            } else {
                data.remove::<ReferenceFrame>(id);
                None
            }
        })
    }

    pub(super) fn reference_monitor(&self, ui: &mut Ui, body: Rect) {
        let reference = self.reference_frame(ui);
        let footer_top = (body.bottom() - 32.0).max(body.top());
        let well = Rect::from_min_max(body.min, pos2(body.right(), footer_top));
        ui.painter().rect_filled(well, 0.0, theme::WELL);
        if !reference
            .as_ref()
            .is_some_and(|frame| self.textures.contain(ui, frame, well))
        {
            ui.painter().text(
                well.center(),
                Align2::CENTER_CENTER,
                tr("Capture a Program frame to hold it here"),
                theme::font(11.0),
                theme::text_dim(),
            );
        }
        let footer = Rect::from_min_max(pos2(body.left(), footer_top), body.max);
        ui.scope_builder(egui::UiBuilder::new().max_rect(footer.shrink(4.0)), |ui| {
            ui.horizontal(|ui| {
                if ui
                    .add_enabled(
                        self.can_capture_reference(),
                        egui::Button::new(tr("Capture Program Frame")),
                    )
                    .clicked()
                {
                    self.capture_reference(ui);
                }
                if ui
                    .add_enabled(reference.is_some(), egui::Button::new(tr("Clear")))
                    .clicked()
                {
                    ui.data_mut(|data| data.remove::<ReferenceFrame>(Id::new("reference-frame")));
                }
            });
        });
    }
}
