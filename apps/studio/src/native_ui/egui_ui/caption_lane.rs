//! The caption lanes (`docs/QUESTIONS.md`, "Caption lane"): the active caption
//! track drawn between the ruler and the tracks once it has captions, with
//! a lane for each other track that has captions (`docs/QUESTIONS.md`,
//! "Caption lanes for every track"). Clicking a caption on another track's
//! lane makes that track active. On the active lane, click
//! a caption to select it, drag it to move it, or drag an edge to change
//! where it starts or ends; each change is one undoable step. Right-click
//! for Split at Playhead, Merge with Next and Delete; double-click to edit
//! the text in place (`docs/QUESTIONS.md`, "Caption text on the lane").

use super::timeline::View;
use super::{Studio, theme};
use crate::i18n::tr;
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
    /// The lanes' height together: none until a track has captions, then
    /// one lane for the active track and one for each other track with
    /// captions.
    pub(super) fn caption_lane_height(&self) -> f32 {
        let others = self.ui.caption_lanes().len();
        if others == 0 && self.ui.get_captions().row_count() == 0 {
            return 0.0;
        }
        #[allow(clippy::cast_precision_loss)]
        let lanes = (others + 1) as f32;
        CAPTION_LANE_H * lanes
    }

    /// Every caption lane in track order from `top`: each label in the
    /// header column at `header_left`, each lane across `lanes`.
    pub(super) fn caption_lanes(
        &self,
        ui: &mut Ui,
        header_left: f32,
        lanes: Rect,
        top: f32,
        view: View,
    ) {
        let (names, active) = self.ui.caption_tracks();
        let mut rows: Vec<(usize, Option<Vec<crate::native_ui::CaptionItem>>)> = self
            .ui
            .caption_lanes()
            .into_iter()
            .map(|(track, captions)| (track, Some(captions)))
            .collect();
        rows.push((active, None));
        rows.sort_by_key(|(track, _)| *track);
        #[cfg(test)]
        {
            let mut probe = self.probe.borrow_mut();
            probe.caption_other_blocks.clear();
            probe.caption_lanes.clear();
        }
        let mut y = top;
        for (track, captions) in rows {
            let name = names.get(track).map_or_else(
                || tr("Captions"),
                |name| std::borrow::Cow::Borrowed(name.as_str()),
            );
            let header = Rect::from_min_size(
                pos2(header_left, y),
                vec2(super::timeline::HEADER_W, CAPTION_LANE_H - 1.0),
            );
            let lane = Rect::from_min_size(
                pos2(lanes.left(), y),
                vec2(lanes.width(), CAPTION_LANE_H - 1.0),
            );
            #[cfg(test)]
            self.probe.borrow_mut().caption_lanes.push(lane);
            lane_header(ui, header, &name, captions.is_none());
            match captions {
                None => self.caption_lane(ui, lane, view),
                Some(captions) => self.other_caption_lane(ui, lane, view, track, &captions),
            }
            y += CAPTION_LANE_H;
        }
    }

    /// Another track's lane: its captions faded; clicking one makes the
    /// track active and selects that caption.
    fn other_caption_lane(
        &self,
        ui: &mut Ui,
        rect: Rect,
        view: View,
        track: usize,
        captions: &[crate::native_ui::CaptionItem],
    ) {
        let painter = ui.painter().with_clip_rect(rect);
        painter.rect_filled(rect, 0.0, theme::SUNKEN);
        for (index, caption) in captions.iter().enumerate() {
            let block = block_rect(rect, view, caption);
            #[cfg(test)]
            self.probe.borrow_mut().caption_other_blocks.push(block);
            let id = ui.id().with(("caption-lane-other", track, index));
            paint_block(&painter, block, Look::Other, caption);
            let response = ui
                .interact(block, id, Sense::click())
                .on_hover_text(caption.text.as_str());
            if response.clicked() {
                self.ui.set_focused_panel("timeline".into());
                self.ui
                    .invoke_command_invoked(format!("caption.track_select_{track}").into());
                let row = self.ui.get_captions().row_data(index);
                if let (Ok(index), Some(row)) = (i32::try_from(index), row) {
                    self.select_caption_row(index, &row);
                }
            }
        }
    }

    /// The captions as blocks across the lane.
    fn caption_lane(&self, ui: &mut Ui, rect: Rect, view: View) {
        let painter = ui.painter().with_clip_rect(rect);
        painter.rect_filled(rect, 0.0, theme::SUNKEN);
        let selected = self.ui.get_selected_caption();
        #[cfg(test)]
        self.probe.borrow_mut().caption_lane_blocks.clear();
        let per_point = 1.0 / (view.width * view.zoom).max(1.0);
        for (index, caption) in self.ui.get_captions().iter().enumerate() {
            let index = i32::try_from(index).unwrap_or(-1);
            let block = block_rect(rect, view, &caption);
            let width = block.width();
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
            let look = if index == selected {
                Look::Chosen
            } else {
                Look::Plain
            };
            paint_block(&painter, shown, look, &caption);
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
        let split = ui.button(tr("Split at Playhead"));
        let merge = ui.add_enabled(has_next, egui::Button::new(tr("Merge with Next")));
        let delete = ui.button(tr("Delete"));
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

/// A lane's label in the track header column; the active track's is
/// brighter.
fn lane_header(ui: &Ui, rect: Rect, name: &str, active: bool) {
    let painter = ui.painter();
    painter.rect_filled(rect, 0.0, theme::SUNKEN);
    painter.text(
        rect.left_center() + vec2(8.0, 0.0),
        Align2::LEFT_CENTER,
        name,
        theme::font(11.0),
        if active {
            theme::TEXT
        } else {
            theme::text_dim()
        },
    );
}

/// Where a caption's block sits on a lane.
fn block_rect(lane: Rect, view: View, caption: &crate::native_ui::CaptionItem) -> Rect {
    let width = (caption.width_ratio * view.zoom * view.width).max(4.0);
    Rect::from_min_size(
        pos2(view.x(caption.ratio), lane.top() + 3.0),
        vec2(width, lane.height() - 6.0),
    )
}

/// How a caption's block is drawn.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Look {
    /// The active track's selected caption.
    Chosen,
    /// Another caption of the active track.
    Plain,
    /// A caption of another track.
    Other,
}

/// One caption's block: filled when selected, faded on another track's
/// lane, with its text clipped inside and a dot in the corner when the
/// caption has a style of its own (`docs/QUESTIONS.md`, "Caption styles
/// for one caption").
fn paint_block(
    painter: &egui::Painter,
    block: Rect,
    look: Look,
    caption: &crate::native_ui::CaptionItem,
) {
    let (fill, stroke, colour) = match look {
        Look::Chosen => (theme::ACCENT, theme::ACCENT_TEXT, theme::ON_ACCENT),
        Look::Plain => (theme::SELECTED, theme::ACCENT_TEXT, theme::TEXT),
        Look::Other => (
            theme::SELECTED.gamma_multiply(0.5),
            theme::ACCENT_TEXT.gamma_multiply(0.4),
            theme::text_dim(),
        ),
    };
    painter.rect_filled(block, 3.0, fill);
    painter.rect_stroke(block, 3.0, Stroke::new(1.0, stroke), StrokeKind::Inside);
    let dot = caption.own_style && block.width() >= 12.0;
    let right = if dot { 10.0 } else { 3.0 };
    let text_clip = Rect::from_min_max(block.min + vec2(3.0, 3.0), block.max - vec2(right, 3.0));
    painter.with_clip_rect(text_clip).text(
        block.left_center() + vec2(5.0, 0.0),
        Align2::LEFT_CENTER,
        caption.text.as_str(),
        theme::font(11.0),
        colour,
    );
    if dot {
        painter.circle_filled(block.right_top() + vec2(-5.0, 5.0), 2.5, colour);
    }
}
