//! The caption lane (`docs/QUESTIONS.md`, "Caption lane"): the active caption
//! track drawn between the ruler and the tracks once it has captions. Click
//! a caption to select it, drag it to move it, or drag an edge to change
//! where it starts or ends; each change is one undoable step. Right-click
//! for Split at Playhead, Merge with Next and Delete; double-click to edit
//! the text in place (`docs/QUESTIONS.md`, "Caption text on the lane").

use super::timeline::View;
use super::{Studio, theme};
use crate::native_ui::toolkit::Model as _;
use egui::{Align2, CursorIcon, Rect, Sense, Stroke, StrokeKind, Ui, pos2, vec2};

/// The lane's height.
pub(super) const CAPTION_LANE_H: f32 = 26.0;
/// How wide each edge's trim handle is.
const EDGE: f32 = 6.0;

/// What a drag on a caption changes.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Grab {
    Move,
    In,
    Out,
}

impl Grab {
    const fn command(self) -> &'static str {
        match self {
            Self::Move => "caption.lane_move",
            Self::In => "caption.lane_in",
            Self::Out => "caption.lane_out",
        }
    }
}

impl Studio {
    /// The lane's height: none until the active track has captions.
    pub(super) fn caption_lane_height(&self) -> f32 {
        if self.ui.get_captions().row_count() > 0 {
            CAPTION_LANE_H
        } else {
            0.0
        }
    }

    /// The lane's label in the track header column.
    pub(super) fn caption_lane_header(&self, ui: &Ui, rect: Rect) {
        let (names, active) = self.ui.caption_tracks();
        let painter = ui.painter();
        painter.rect_filled(rect, 0.0, theme::SUNKEN);
        painter.text(
            rect.left_center() + vec2(8.0, 0.0),
            Align2::LEFT_CENTER,
            names.get(active).map_or("Captions", String::as_str),
            theme::font(11.0),
            theme::TEXT_DIM,
        );
    }

    /// The captions as blocks across the lane.
    pub(super) fn caption_lane(&self, ui: &mut Ui, rect: Rect, view: View) {
        let painter = ui.painter().with_clip_rect(rect);
        painter.rect_filled(rect, 0.0, theme::SUNKEN);
        let selected = self.ui.get_selected_caption();
        #[cfg(test)]
        self.probe.borrow_mut().caption_lane_blocks.clear();
        let per_point = 1.0 / (view.width * view.zoom).max(1.0);
        for (index, caption) in self.ui.get_captions().iter().enumerate() {
            let index = i32::try_from(index).unwrap_or(-1);
            let left = view.x(caption.ratio);
            let width = (caption.width_ratio * view.zoom * view.width).max(4.0);
            let block = Rect::from_min_size(
                pos2(left, rect.top() + 3.0),
                vec2(width, rect.height() - 6.0),
            );
            #[cfg(test)]
            self.probe.borrow_mut().caption_lane_blocks.push(block);
            let id = ui.id().with(("caption-lane", index));
            let body = ui.interact(block, id, Sense::click_and_drag());
            let edge = |x: f32, salt: &str| {
                let handle = Rect::from_min_max(
                    pos2(x - EDGE * 0.5, block.top()),
                    pos2(x + EDGE * 0.5, block.bottom()),
                );
                ui.interact(handle, id.with(salt), Sense::drag())
                    .on_hover_cursor(CursorIcon::ResizeHorizontal)
            };
            let trims = (width >= 3.0 * EDGE).then(|| {
                (
                    edge(block.left() + EDGE * 0.5, "in"),
                    edge(block.right() - EDGE * 0.5, "out"),
                )
            });
            let grab = match &trims {
                Some((trim_in, _)) if trim_in.dragged() || trim_in.drag_stopped() => {
                    Some((Grab::In, trim_in.clone()))
                }
                Some((_, trim_out)) if trim_out.dragged() || trim_out.drag_stopped() => {
                    Some((Grab::Out, trim_out.clone()))
                }
                _ if body.dragged() || body.drag_stopped() => Some((Grab::Move, body.clone())),
                _ => None,
            };
            let mut shown = block;
            if let Some((grab, response)) = grab {
                // The press origin is gone on the release frame, so the
                // distance is kept from the frames before.
                let live = ui.input(|input| {
                    input
                        .pointer
                        .press_origin()
                        .zip(input.pointer.latest_pos())
                        .map(|(from, to)| to.x - from.x)
                });
                let dx = match live {
                    Some(dx) if !response.drag_stopped() => {
                        ui.data_mut(|data| data.insert_temp(id, dx));
                        dx
                    }
                    _ => ui
                        .data_mut(|data| data.remove_temp::<f32>(id))
                        .unwrap_or_default(),
                };
                shown = match grab {
                    Grab::Move => block.translate(vec2(dx, 0.0)),
                    Grab::In => Rect::from_min_max(
                        pos2((block.left() + dx).min(block.right() - 2.0), block.top()),
                        block.max,
                    ),
                    Grab::Out => Rect::from_min_max(
                        block.min,
                        pos2((block.right() + dx).max(block.left() + 2.0), block.bottom()),
                    ),
                };
                if response.drag_stopped() && dx.abs() >= 1.0 {
                    let ratio = match grab {
                        Grab::Move | Grab::In => caption.ratio + dx * per_point,
                        Grab::Out => caption.ratio + caption.width_ratio + dx * per_point,
                    };
                    self.ui.set_focused_panel("timeline".into());
                    let lane_px = view.width * view.zoom;
                    self.ui.invoke_command_invoked(
                        format!("{} {index} {ratio} {lane_px}", grab.command()).into(),
                    );
                }
            } else if body.clicked() {
                self.ui.set_focused_panel("timeline".into());
                self.select_caption_row(index, &caption);
            }
            // A click to select just before counts toward a triple click.
            let open = body.double_clicked() || body.triple_clicked();
            if self.caption_lane_editor(ui, block, index, &caption, open) {
                continue;
            }
            paint_block(&painter, shown, index == selected, caption.text.as_str());
            let last = self.ui.get_captions().row_count().saturating_sub(1);
            body.context_menu(|ui| self.caption_lane_menu(ui, index, last));
            if body.hovered() {
                body.on_hover_text(caption.text.as_str());
            }
        }
    }
}

/// Where the lane keeps the caption being edited and its draft text.
fn editor_id() -> egui::Id {
    egui::Id::new("caption-lane-editor")
}

impl Studio {
    /// The text field over caption `index` while it is edited: Enter or a
    /// click elsewhere saves through the Captions panel's Apply, Escape
    /// cancels. Lines show as `one / two`. Returns whether it is shown.
    fn caption_lane_editor(
        &self,
        ui: &mut Ui,
        block: Rect,
        index: i32,
        caption: &crate::native_ui::CaptionItem,
        open: bool,
    ) -> bool {
        if open {
            self.select_caption_row(index, caption);
            let draft = caption.editor_text.replace('\n', " / ");
            ui.data_mut(|data| data.insert_temp(editor_id(), (index, draft)));
        }
        let Some((editing, mut draft)) =
            ui.data(|data| data.get_temp::<(i32, String)>(editor_id()))
        else {
            return false;
        };
        if editing != index {
            return false;
        }
        let area = Rect::from_min_size(block.min, vec2(block.width().max(200.0), block.height()));
        let field = ui.put(
            area,
            // A fixed ID keeps the focus from frame to frame.
            egui::TextEdit::singleline(&mut draft)
                .id(editor_id().with(index))
                .font(theme::font(11.0))
                .margin(vec2(4.0, 1.0)),
        );
        #[cfg(test)]
        {
            self.probe.borrow_mut().caption_lane_editor = Some(field.rect);
        }
        if !field.has_focus() && !field.lost_focus() {
            field.request_focus();
        }
        let cancelled = ui.input(|input| input.key_pressed(egui::Key::Escape));
        if field.lost_focus() || cancelled {
            ui.data_mut(|data| data.remove::<(i32, String)>(editor_id()));
            let text = draft
                .split(" / ")
                .map(str::trim)
                .collect::<Vec<_>>()
                .join("\n");
            if !cancelled && !text.trim().is_empty() {
                self.ui.set_caption_text(text.into());
                self.ui.invoke_command_invoked("caption.apply".into());
            }
        } else {
            ui.data_mut(|data| data.insert_temp(editor_id(), (index, draft)));
        }
        true
    }

    /// A lane caption's right-click menu; acting on it selects it first.
    fn caption_lane_menu(&self, ui: &mut Ui, index: i32, last: usize) {
        let has_next = usize::try_from(index).is_ok_and(|index| index < last);
        let split = ui.button("Split at Playhead");
        let merge = ui.add_enabled(has_next, egui::Button::new("Merge with Next"));
        let delete = ui.button("Delete");
        #[cfg(test)]
        {
            self.probe.borrow_mut().caption_lane_menu = vec![split.rect, merge.rect, delete.rect];
        }
        let action = if split.clicked() {
            Some(self.runtime.split_caption_at_playhead(&self.ui, index))
        } else if merge.clicked() {
            Some(self.runtime.merge_caption_with_next(&self.ui, index))
        } else if delete.clicked() {
            self.ui.set_selected_caption(index);
            self.ui.invoke_command_invoked("caption.delete".into());
            Some(Ok(()))
        } else {
            None
        };
        if let Some(result) = action {
            if let Err(error) = result {
                self.ui.set_feedback(error.into());
            }
            ui.close();
        }
    }
}

/// One caption's block: filled when selected, with its text clipped inside.
fn paint_block(painter: &egui::Painter, block: Rect, chosen: bool, text: &str) {
    let fill = if chosen {
        theme::ACCENT
    } else {
        theme::SELECTED
    };
    painter.rect_filled(block, 3.0, fill);
    painter.rect_stroke(
        block,
        3.0,
        Stroke::new(1.0, theme::ACCENT_TEXT),
        StrokeKind::Inside,
    );
    let colour = if chosen {
        theme::ON_ACCENT
    } else {
        theme::TEXT
    };
    painter.with_clip_rect(block.shrink(3.0)).text(
        block.left_center() + vec2(5.0, 0.0),
        Align2::LEFT_CENTER,
        text,
        theme::font(11.0),
        colour,
    );
}
