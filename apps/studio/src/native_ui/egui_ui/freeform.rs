//! Session-local thumbnail arrangements for each project's bins.

use super::Studio;
use crate::native_ui::toolkit::Model;
use egui::{Rect, ScrollArea, Sense, Ui, Vec2, vec2};

const CARD: Vec2 = vec2(156.0, 156.0);
const PADDING: f32 = 8.0;

impl Studio {
    pub(super) fn freeform_media(&self, ui: &mut Ui) {
        let cards = self.ui.get_media_cards();
        let project = self
            .runtime
            .project
            .borrow()
            .as_ref()
            .map(|project| project.id);
        let bin = self.runtime.active_media_bin.borrow().clone();
        let layout = ui.id().with(("freeform", project, bin));
        let min_height = ui.available_height();
        ScrollArea::vertical()
            .id_salt(layout)
            .auto_shrink(false)
            .show(ui, |ui| {
                let width = ui.available_width();
                let max_x = (width - CARD.x - PADDING).max(PADDING);
                let columns = if width >= 2.0 * CARD.x + 3.0 * PADDING {
                    2
                } else {
                    1
                };
                let mut height = min_height;
                let origin = ui.cursor().min;
                let viewport = ui.clip_rect();
                for (slot, card) in cards.iter().enumerate() {
                    let id =
                        layout.with((card.asset_id, card.asset_id.is_none().then_some(card.index)));
                    #[allow(clippy::cast_precision_loss)]
                    let initial = vec2(
                        PADDING + (slot % columns) as f32 * (CARD.x + PADDING),
                        PADDING + (slot / columns) as f32 * (CARD.y + PADDING),
                    );
                    let mut offset = ui.data(|data| data.get_temp::<Vec2>(id)).unwrap_or(initial);
                    offset.x = offset.x.clamp(PADDING, max_x);
                    let rect = Rect::from_min_size(origin + offset, CARD);
                    let response = ui.interact(rect, id, Sense::click_and_drag());
                    self.media_card(ui, rect, &card, &response, true);
                    let anchor_id = id.with("drag-anchor");
                    if response.drag_started()
                        && let Some(press) = ui.input(|input| input.pointer.press_origin())
                    {
                        ui.data_mut(|data| data.insert_temp(anchor_id, press));
                    }
                    if response.drag_stopped() {
                        let start = ui.data_mut(|data| data.remove_temp::<egui::Pos2>(anchor_id));
                        if let Some(start) = start
                            && let Some(pointer) = ui.input(|input| input.pointer.latest_pos())
                            && viewport.contains(pointer)
                        {
                            let next = offset + (pointer - start);
                            offset = vec2(next.x.clamp(PADDING, max_x), next.y.max(PADDING));
                            ui.data_mut(|data| data.insert_temp(id, offset));
                            self.ui.set_dragging_media(-1);
                        }
                    }
                    height = height.max(offset.y + CARD.y + PADDING);
                }
                ui.allocate_space(vec2(width, height));
            });
    }
}
