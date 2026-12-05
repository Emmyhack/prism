//! Side-by-side comparison between two frames of the selected Source media.

use super::{Studio, program_comparison::comparison_panes, widgets::Action};
use crate::native_ui::toolkit::Image;
use egui::{Id, Rect, Ui, vec2};
use prism_core::{MediaAssetId, ProjectId};

#[derive(Clone)]
struct SourceReference {
    source: (ProjectId, MediaAssetId),
    image: Image,
}

impl Studio {
    fn source_reference_key(&self) -> Option<(ProjectId, MediaAssetId)> {
        let media = self.runtime.selected_media_id(&self.ui).ok()?;
        let project = self.runtime.project.borrow().as_ref()?.id;
        Some((project, media))
    }

    pub(super) fn source_comparison(&self, ui: &mut Ui, well: Rect, times: Rect) -> Rect {
        let key = self.source_reference_key();
        let id = Id::new("source-comparison");
        let reference = ui.data_mut(|data| {
            let reference = data.get_temp::<SourceReference>(id)?;
            if Some(reference.source) == key {
                Some(reference)
            } else {
                data.remove::<SourceReference>(id);
                None
            }
        });
        let captured = key.filter(|_| self.ui.get_has_source_frame());
        let store = |ui: &Ui, source| {
            let image = self.ui.get_source_frame();
            ui.data_mut(|data| {
                data.insert_temp(id, SourceReference { source, image });
            });
        };
        let button = Action::new("Compare")
            .hint("Compare two frames of the selected Source clip")
            .quiet()
            .active(reference.is_some())
            .enabled(reference.is_some() || captured.is_some())
            .show_at(
                ui,
                &self.icons,
                Rect::from_center_size(times.center() + vec2(42.0, 0.0), vec2(62.0, 22.0)),
            );
        self.probe.borrow_mut().source_compare = Some(button.rect);
        if button.clicked() {
            self.ui.set_focused_panel("upper".into());
            if reference.is_some() {
                ui.data_mut(|data| data.remove::<SourceReference>(id));
            } else if let Some(source) = captured {
                store(ui, source);
            }
        }
        let live = if let Some(reference) = reference {
            let (left, right) = comparison_panes(ui, well, "Source");
            if self.set_reference_button(
                ui,
                left,
                "Hold the current Source frame",
                captured.is_some(),
            ) && let Some(source) = captured
            {
                store(ui, source);
            }
            self.textures.contain(ui, &reference.image, left);
            right
        } else {
            well
        };
        self.probe.borrow_mut().source_picture = Some(live);
        live
    }
}
