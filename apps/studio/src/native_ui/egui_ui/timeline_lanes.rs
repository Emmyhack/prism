//! The Timeline's lanes: track rows, clips (waveforms, clip
//! markers, names), transitions and the playhead; clicking, box selection,
//! the edit tools' drags, edge trims, the Hand tool, the clip and lane
//! right-click menus, and dropping media dragged from the Project panel.

use super::timeline::{ROW_H, RULER_H, Rows, View};
use super::{Studio, theme};
use crate::i18n::{en, tr, tr_with};
use crate::native_ui::toolkit::Model;
use crate::native_ui::{TimelineClipItem, TrackItem};
use egui::{Align2, Color32, Pos2, Rect, Response, Sense, Stroke, StrokeKind, Ui, pos2, vec2};

/// Laid over a disabled clip (#682): its colour shows through, darkened.
const DISABLED_VEIL: Color32 = Color32::from_rgba_premultiplied(0x14, 0x12, 0x18, 0xa0);
const VIDEO: [Color32; 3] = [
    Color32::from_rgb(0x4f, 0x43, 0x6a),
    Color32::from_rgb(0x75, 0x60, 0x99),
    Color32::from_rgb(0x8d, 0x73, 0xad),
];
const AUDIO: [Color32; 3] = [
    Color32::from_rgb(0x31, 0x5e, 0x53),
    Color32::from_rgb(0x47, 0x7d, 0x70),
    Color32::from_rgb(0x53, 0x9a, 0x85),
];
const CLIP_TEXT: Color32 = Color32::from_rgb(0xe8, 0xdf, 0xf3);
/// The out-of-sync badge (#646): a clear red, as editors expect.
const OUT_OF_SYNC: Color32 = Color32::from_rgb(0xd9, 0x3a, 0x3a);
const HANDLE: f32 = 7.0;

/// The `clip-adjusted` mode for a drag with `tool`, pressed in the clip's
/// first half or not.
pub(super) fn drag_mode(tool: &str, first_half: bool) -> &'static str {
    match (tool, first_half) {
        ("V" | "A", _) => "move",
        ("T", true) => "in",
        ("T", false) => "out",
        ("B", true) => "ripple_in",
        ("B", false) => "ripple_out",
        ("Y", _) => "slip",
        ("U", _) => "slide",
        ("R", true) => "roll_in",
        ("R", false) => "roll_out",
        ("X", true) => "stretch_in",
        ("X", false) => "stretch_out",
        _ => "none",
    }
}

/// The `clip-adjusted` mode for dragging a clip's In (`start`) or Out edge.
pub(super) fn edge_mode(tool: &str, start: bool) -> &'static str {
    match (tool, start) {
        ("B", true) => "ripple_in",
        ("B", false) => "ripple_out",
        ("X", true) => "stretch_in",
        ("X", false) => "stretch_out",
        (_, true) => "in",
        (_, false) => "out",
    }
}

/// Where a drag began, recorded when it starts (egui forgets the press
/// origin by the frame the button is released).
fn drag_origin(ui: &Ui, response: &Response) -> Option<Pos2> {
    let key = response.id.with("drag-origin");
    if response.drag_started() {
        let origin = ui.input(|input| input.pointer.press_origin())?;
        ui.ctx().data_mut(|data| data.insert_temp(key, origin));
    }
    let origin = ui.ctx().data(|data| data.get_temp::<Pos2>(key));
    if response.drag_stopped() {
        ui.ctx().data_mut(|data| data.remove::<Pos2>(key));
    }
    origin
}

/// How far a drag has gone from where it began, while dragging and on the
/// frame it ends; `None` otherwise.
pub(super) fn drag_delta(ui: &Ui, response: &Response) -> Option<egui::Vec2> {
    if !(response.dragged() || response.drag_stopped() || response.drag_started()) {
        return None;
    }
    let origin = drag_origin(ui, response)?;
    let now = ui.input(|input| input.pointer.latest_pos())?;
    Some(now - origin)
}

fn paint_clip_waveform(painter: &egui::Painter, rect: Rect, clip: &TimelineClipItem) {
    let wave = Rect::from_min_max(
        pos2(rect.left() + 1.0, rect.top() + 14.0),
        pos2(rect.right() - 1.0, rect.bottom() - 1.0),
    );
    let peaks: Vec<f32> = clip.waveform.iter().collect();
    #[allow(clippy::cast_precision_loss)]
    let pitch = wave.width() / peaks.len().max(1) as f32;
    for (at, peak) in peaks.iter().enumerate() {
        let height = (peak * (wave.height() - 2.0)).max(1.0);
        #[allow(clippy::cast_precision_loss)]
        let bar = Rect::from_center_size(
            pos2(
                wave.left() + at as f32 * pitch + pitch / 2.0,
                wave.center().y,
            ),
            vec2((pitch - 1.0).max(1.0), height),
        );
        painter.rect_filled(
            bar,
            0.0,
            Color32::from_rgba_unmultiplied(0x8b, 0xcb, 0xb8, 0xcc),
        );
    }
}

fn paint_audio_fades(painter: &egui::Painter, rect: Rect, ratios: [f32; 2]) {
    let top = rect.top() + 15.0;
    let bottom = rect.bottom() - 2.0;
    if top >= bottom {
        return;
    }
    for (ratio, edge, direction) in [
        (ratios[0], rect.left(), 1.0),
        (ratios[1], rect.right(), -1.0),
    ] {
        if ratio <= 0.0 {
            continue;
        }
        let outer = pos2(edge, bottom);
        let inner = pos2(edge + direction * ratio * rect.width(), top);
        painter.add(egui::Shape::convex_polygon(
            vec![outer, pos2(edge, top), inner],
            Color32::from_black_alpha(75),
            Stroke::NONE,
        ));
        painter.line_segment([outer, inner], Stroke::new(1.5, CLIP_TEXT));
    }
}

impl Studio {
    pub(super) fn lanes(&self, ui: &mut Ui, lanes: Rect, view: View, tracks: &[TrackItem]) {
        let painter = ui.painter().with_clip_rect(lanes);
        painter.rect_filled(lanes, 0.0, Color32::from_rgb(0x1c, 0x1c, 0x23));
        let rows = Rows::of(tracks);
        for track in tracks {
            let row = Rect::from_min_size(
                pos2(
                    lanes.left(),
                    lanes.top() + self.tracks_top() + rows.top(track.display_row),
                ),
                vec2(lanes.width(), rows.height(track.display_row) - 1.0),
            );
            painter.rect_filled(
                row,
                0.0,
                if track.audio {
                    Color32::from_rgb(0x20, 0x28, 0x27)
                } else {
                    Color32::from_rgb(0x22, 0x22, 0x2b)
                },
            );
            painter.rect_stroke(
                row,
                0.0,
                Stroke::new(1.0, Color32::from_rgb(0x2a, 0x2a, 0x33)),
                StrokeKind::Inside,
            );
        }
        let videos = self.ui.get_video_track_count();
        if videos > 0 && usize::try_from(videos).unwrap_or(0) < tracks.len() {
            let y = lanes.top() + self.tracks_top() + rows.top(videos) - 3.0;
            painter.rect_filled(
                Rect::from_min_size(pos2(lanes.left(), y), vec2(lanes.width(), 4.0)),
                0.0,
                theme::GUTTER,
            );
        }
        let area = Rect::from_min_max(
            pos2(lanes.left(), lanes.top() + self.tracks_top()),
            lanes.max,
        );
        self.probe.borrow_mut().lanes = Some((area, view));
        self.lane_background(ui, area, view);
        let clips = self.ui.get_timeline_clips();
        for (index, clip) in clips.iter().enumerate() {
            let Some(track) = usize::try_from(clip.row)
                .ok()
                .and_then(|row| tracks.get(row))
            else {
                continue;
            };
            let top = area.top() + rows.top(track.display_row) + 1.0;
            let left = view.x(clip.start_ratio);
            let width = (view.width * clip.width_ratio * view.zoom - 1.0).max(3.0);
            let rect = Rect::from_min_size(
                pos2(left, top),
                vec2(width, rows.height(track.display_row) - 3.0),
            );
            if rect.right() < lanes.left() || rect.left() > lanes.right() {
                continue;
            }
            self.probe.borrow_mut().clip(index, rect);
            self.timeline_clip(
                ui,
                lanes,
                rect,
                view,
                i32::try_from(index).unwrap_or(-1),
                &clip,
            );
        }
        self.transitions(&painter, area, view, tracks);
        if self.runtime.show_track_volume.get() && self.ui.get_active_tool() == "V" {
            self.track_volume_lanes(ui, lanes, area, view, tracks);
        }
        if self.ui.get_clip_count() == 0 {
            painter.text(
                pos2(lanes.center().x, area.top() + 36.0),
                Align2::CENTER_CENTER,
                if tracks.is_empty() {
                    tr("Import media to create a sequence")
                } else {
                    tr("Drag media here to start editing")
                },
                theme::font(12.0),
                theme::text_faint(),
            );
        }
        if self.ui.get_active_tool().as_str() == "H" {
            self.hand_layer(ui, area, view);
        }
        self.media_drop(ui, area, view, tracks);
    }

    /// Transitions (dissolves and crossfades), drawn over the clips they join.
    fn transitions(&self, painter: &egui::Painter, area: Rect, view: View, tracks: &[TrackItem]) {
        for transition in self.ui.get_timeline_transitions().iter() {
            let Some(track) = usize::try_from(transition.row)
                .ok()
                .and_then(|row| tracks.get(row))
            else {
                continue;
            };
            let width = (view.width * transition.width_ratio * view.zoom).max(14.0);
            let rect = Rect::from_min_size(
                pos2(
                    view.x(transition.ratio - transition.width_ratio / 2.0),
                    area.top() + Rows::of(tracks).top(track.display_row) + 2.0,
                ),
                vec2(width, 12.0),
            );
            painter.rect_filled(
                rect,
                1.0,
                Color32::from_rgba_unmultiplied(0xb4, 0x8b, 0x4d, 0xcc),
            );
            painter.rect_stroke(
                rect,
                1.0,
                Stroke::new(1.0, Color32::from_rgb(0xe2, 0xbd, 0x72)),
                StrokeKind::Inside,
            );
            super::widgets::text_elided(
                &painter.with_clip_rect(rect),
                rect.left() + 2.0,
                rect.center().y,
                transition.title.as_str(),
                theme::font(8.0),
                Color32::from_rgb(0x21, 0x1a, 0x12),
                rect.width() - 4.0,
            );
        }
    }

    /// The playhead line across the lanes and its head on the ruler, drawn
    /// last so it stays on top.
    pub(super) fn playhead(&self, ui: &Ui, lanes: Rect, view: View) {
        let painter = ui.painter().with_clip_rect(lanes);
        let x = view.x(self.ui.get_playhead_ratio());
        painter.vline(x, lanes.y_range(), Stroke::new(1.0, theme::ACCENT));
        painter.rect_filled(
            Rect::from_min_size(
                pos2(x - 5.0, lanes.top() + RULER_H - 14.0),
                vec2(11.0, 12.0),
            ),
            2.0,
            theme::ACCENT,
        );
    }

    /// The name of media being dragged from the Project panel, beside the
    /// pointer.
    pub(super) fn drag_label(&self, ctx: &egui::Context) {
        if self.ui.get_dragging_media() < 0 {
            return;
        }
        let Some(pos) = ctx.input(|input| input.pointer.latest_pos()) else {
            return;
        };
        let painter = ctx.layer_painter(egui::LayerId::new(
            egui::Order::Tooltip,
            egui::Id::new("media-drag"),
        ));
        let label = self.ui.get_drag_label();
        let width = (painter
            .layout_no_wrap(label.to_string(), theme::font(11.0), CLIP_TEXT)
            .size()
            .x
            + 20.0)
            .min(220.0);
        let rect = Rect::from_min_size(pos + vec2(10.0, 6.0), vec2(width, 24.0));
        painter.rect_filled(rect, 3.0, VIDEO[1]);
        painter.rect_stroke(
            rect,
            3.0,
            Stroke::new(1.0, theme::ACCENT_TEXT),
            StrokeKind::Inside,
        );
        super::widgets::text_elided(
            &painter,
            rect.left() + 10.0,
            rect.center().y,
            &label,
            theme::font(11.0),
            CLIP_TEXT,
            width - 20.0,
        );
    }

    /// The Hand tool: a layer over the lanes, clips included, that pans the
    /// zoomed view.
    fn hand_layer(&self, ui: &Ui, area: Rect, view: View) {
        let response = ui
            .interact(area, ui.id().with("hand"), Sense::drag())
            .on_hover_cursor(egui::CursorIcon::Grab);
        let key = ui.id().with("hand-origin");
        if response.drag_started() {
            self.ui.set_focused_panel("timeline".into());
            ui.ctx().data_mut(|data| data.insert_temp(key, view.offset));
        }
        let Some(delta) = drag_delta(ui, &response) else {
            return;
        };
        if view.zoom > 1.0 && (response.dragged() || response.drag_stopped()) {
            let start = ui
                .ctx()
                .data(|data| data.get_temp::<f32>(key))
                .unwrap_or(view.offset);
            let offset =
                (start - delta.x / view.width / view.zoom).clamp(0.0, 1.0 - 1.0 / view.zoom);
            self.ui.set_timeline_offset(offset);
            self.ui.invoke_view_changed();
        }
    }

    /// Empty lane space: a click seeks, and with the Selection tool also
    /// selects the gap under it (`docs/QUESTIONS.md`, "Ripple deleting
    /// gaps"); with the Selection tool a drag draws a box that selects every
    /// clip it touches; other tools scrub; the Hand tool pans. Right-click
    /// selects the gap there and offers Ripple Delete, and adds tracks.
    fn lane_background(&self, ui: &mut Ui, area: Rect, view: View) {
        let response = ui.interact(area, ui.id().with("lanes"), Sense::click_and_drag());
        super::widgets::describe(&response, egui::WidgetType::Other, "Timeline tracks");
        let tool = self.ui.get_active_tool();
        if response.clicked() {
            self.ui.set_focused_panel("timeline".into());
            if let Some(pos) = response.interact_pointer_pos() {
                if tool.as_str() == "Z" {
                    zoom_at(&self.ui, view, pos.x);
                    return;
                }
                self.ui.invoke_seek(view.ratio(pos.x));
                if tool.as_str() == "V" {
                    self.ui.invoke_timeline_gap_clicked(
                        view.ratio(pos.x),
                        lane_row(&self.rows(), area, pos),
                    );
                }
            }
        }
        if response.secondary_clicked()
            && let Some(pos) = response.interact_pointer_pos()
        {
            self.ui
                .invoke_timeline_gap_clicked(view.ratio(pos.x), lane_row(&self.rows(), area, pos));
        }
        self.selected_gap(ui, area, view);
        let origin = if response.dragged() || response.drag_stopped() || response.drag_started() {
            drag_origin(ui, &response)
        } else {
            None
        };
        if response.drag_started() {
            self.ui.set_focused_panel("timeline".into());
        }
        if let (Some(origin), Some(pos)) = (origin, ui.input(|input| input.pointer.latest_pos()))
            && (response.dragged() || response.drag_stopped())
        {
            match tool.as_str() {
                "V" => {
                    let boxed = Rect::from_two_pos(origin, pos);
                    if response.drag_stopped() {
                        let extend = ui.input(|input| {
                            input.modifiers.shift || input.modifiers.command || input.modifiers.ctrl
                        });
                        let rows = self.rows();
                        let (top, bottom) =
                            (rows.at(origin.y - area.top()), rows.at(pos.y - area.top()));
                        self.ui.invoke_timeline_marquee(
                            view.ratio(origin.x),
                            view.ratio(pos.x),
                            top,
                            bottom,
                            extend,
                        );
                    } else {
                        let painter = ui.painter().with_clip_rect(area);
                        painter.rect_filled(
                            boxed,
                            0.0,
                            Color32::from_rgba_unmultiplied(0x92, 0x85, 0xf5, 0x26),
                        );
                        painter.rect_stroke(
                            boxed,
                            0.0,
                            Stroke::new(1.0, theme::ACCENT),
                            StrokeKind::Inside,
                        );
                    }
                }
                "H" => {}
                _ => {
                    let ratio = view.offset
                        + ((pos.x - view.left) / view.width).clamp(0.0, 1.0) / view.zoom;
                    self.ui.invoke_seek(ratio);
                }
            }
        }
        let has_project = self.ui.get_has_project();
        response.context_menu(|ui| {
            if self.ui.get_selected_gap_row() >= 0 {
                if ui.button(tr("Ripple Delete")).clicked() {
                    self.ui
                        .invoke_command_invoked("timeline.ripple_delete".into());
                    ui.close();
                }
                ui.separator();
            }
            for (label, command) in [
                (en("Add Video Track"), "timeline.add_video_track"),
                (en("Add Audio Track"), "timeline.add_audio_track"),
            ] {
                if ui
                    .add_enabled(has_project, egui::Button::new(tr(label)))
                    .clicked()
                {
                    self.ui.invoke_command_invoked(command.into());
                    ui.close();
                }
            }
        });
    }

    /// The selected gap, outlined on its track.
    fn selected_gap(&self, ui: &Ui, area: Rect, view: View) {
        let Ok(row) = u16::try_from(self.ui.get_selected_gap_row()) else {
            return;
        };
        let (left, right) = (
            view.x(self.ui.get_selected_gap_start()),
            view.x(self.ui.get_selected_gap_end()),
        );
        let rows = self.rows();
        let row = i32::from(row);
        let rect = Rect::from_min_max(
            pos2(left, area.top() + rows.top(row) + 1.0),
            pos2(right, area.top() + rows.top(row) + rows.height(row) - 2.0),
        );
        #[cfg(test)]
        {
            self.probe.borrow_mut().selected_gap = Some(rect);
        }
        let painter = ui.painter().with_clip_rect(area);
        painter.rect_filled(
            rect,
            2.0,
            Color32::from_rgba_unmultiplied(0x92, 0x85, 0xf5, 0x30),
        );
        painter.rect_stroke(
            rect,
            2.0,
            Stroke::new(1.5, theme::ACCENT),
            StrokeKind::Inside,
        );
    }

    fn timeline_clip(
        &self,
        ui: &mut Ui,
        lanes: Rect,
        rect: Rect,
        view: View,
        index: i32,
        clip: &TimelineClipItem,
    ) {
        let chosen = self.ui.get_selected_clip_index() == index
            || self.ui.get_selected_companion_index() == index
            || clip.selected;
        let colours = if clip.audio { AUDIO } else { VIDEO };
        let painter = ui.painter().with_clip_rect(lanes.intersect(rect));
        painter.rect_filled(rect, 2.0, if chosen { colours[1] } else { colours[0] });
        painter.rect_stroke(
            rect,
            2.0,
            Stroke::new(
                1.0,
                if chosen {
                    Color32::from_rgb(0xde, 0xce, 0xf6)
                } else {
                    colours[2]
                },
            ),
            StrokeKind::Inside,
        );
        if clip.audio {
            paint_clip_waveform(&painter, rect, clip);
            paint_audio_fades(&painter, rect, clip.fade_ratios);
        }
        for flag in clip.markers.iter() {
            if flag.range > 0.0 {
                painter.line_segment(
                    [
                        pos2(rect.left() + flag.at * rect.width(), rect.top() + 5.0),
                        pos2(
                            rect.left() + (flag.at + flag.range).min(1.0) * rect.width(),
                            rect.top() + 5.0,
                        ),
                    ],
                    Stroke::new(2.0, theme::color(flag.color)),
                );
            }
            painter.rect_filled(
                Rect::from_min_size(
                    pos2(rect.left() + flag.at * rect.width() - 3.0, rect.top()),
                    vec2(6.0, 6.0),
                ),
                1.0,
                theme::color(flag.color),
            );
        }
        self.paint_clip_label(ui, &painter, rect, clip);
        let body = Rect::from_min_max(
            pos2(rect.left() + HANDLE, rect.top()),
            pos2(
                (rect.right() - HANDLE).max(rect.left() + HANDLE),
                rect.bottom(),
            ),
        );
        let response = ui.interact(body, ui.id().with(("clip", index)), Sense::click_and_drag());
        super::widgets::describe_as(&response, egui::WidgetType::Button, &clip.name);
        let response = if clip.linked {
            response.on_hover_text(tr_with("{} · Linked clip", &clip.name))
        } else {
            response
        };
        self.clip_body(ui, &response, (body, rect), view, index, clip);
        self.effect_drop(ui, lanes.intersect(rect), index, clip);

        for start in [true, false] {
            let edge = if start {
                Rect::from_min_size(rect.min, vec2(HANDLE, rect.height()))
            } else {
                Rect::from_min_size(
                    pos2(rect.right() - HANDLE, rect.top()),
                    vec2(HANDLE, rect.height()),
                )
            };
            let handle = ui
                .interact(edge, ui.id().with(("edge", index, start)), Sense::drag())
                .on_hover_cursor(egui::CursorIcon::ResizeHorizontal);
            // Called every frame so the drag's start is recorded.
            let delta = drag_delta(ui, &handle);
            if handle.drag_stopped()
                && let Some(delta) = delta
                && delta.x.abs() > 2.0
            {
                let mode = edge_mode(&self.ui.get_active_tool(), start);
                self.ui.invoke_clip_adjusted(
                    index,
                    delta.x / rect.width() * clip.width_ratio,
                    mode.into(),
                    rect.width() / clip.width_ratio,
                );
            }
        }
        if self.ui.get_selected_clip_index() == index && self.ui.get_active_tool() == "V" {
            self.timeline_keyframes(ui, lanes, rect, index, clip);
        }
        if clip.audio && self.ui.get_active_tool().as_str() == "V" {
            self.audio_fade_handles(ui, lanes, rect, index, clip.fade_ratios);
        }
        response.context_menu(|ui| self.clip_menu(ui, index, clip));
    }

    fn audio_fade_handles(
        &self,
        ui: &mut Ui,
        lanes: Rect,
        rect: Rect,
        index: i32,
        ratios: [f32; 2],
    ) {
        if rect.width() < 32.0 {
            return;
        }
        let painter = ui.painter().with_clip_rect(lanes.intersect(rect));
        for (out, ratio, edge, sign) in [
            (false, ratios[0], rect.left(), 1.0),
            (true, ratios[1], rect.right(), -1.0),
        ] {
            let empty = ratio <= 0.0;
            if empty && self.ui.get_selected_clip_index() != index {
                continue;
            }
            let x = (edge + sign * ratio * rect.width())
                .clamp(rect.left() + HANDLE + 5.0, rect.right() - HANDLE - 5.0);
            let y = rect.top() + if out { 22.0 } else { 15.0 };
            let center = pos2(x, y);
            let hit = Rect::from_center_size(center, vec2(10.0, 7.0)).intersect(lanes);
            if !hit.is_positive() {
                continue;
            }
            #[cfg(test)]
            if empty && !out {
                self.probe.borrow_mut().empty_fade_in_handle = Some(hit);
            }
            let response = ui
                .interact(hit, ui.id().with(("fade", index, out)), Sense::drag())
                .on_hover_cursor(egui::CursorIcon::ResizeHorizontal)
                .on_hover_text(match (empty, out) {
                    (true, false) => tr("Drag right to create Fade In"),
                    (true, true) => tr("Drag left to create Fade Out"),
                    (false, false) => tr("Drag Fade In"),
                    (false, true) => tr("Drag Fade Out"),
                });
            if empty && !response.hovered() && !response.dragged() {
                painter.circle_stroke(center, 3.0, Stroke::new(1.0, CLIP_TEXT));
            } else {
                painter.circle_filled(center, 2.5, CLIP_TEXT);
            }
            if let Some(delta) = drag_delta(ui, &response) {
                let resized = (ratio + sign * delta.x / rect.width())
                    .clamp(0.0, 1.0 - ratios[usize::from(!out)]);
                painter.circle_filled(
                    pos2(edge + sign * resized * rect.width(), y),
                    3.0,
                    theme::ACCENT_TEXT,
                );
                if response.drag_stopped()
                    && delta.x.abs() > 2.0
                    && let Err(error) = self.runtime.change_audio_transition(
                        &self.ui,
                        index,
                        out,
                        crate::native_ui::mixer::FadeEdit::Resize(resized),
                    )
                {
                    self.ui.set_feedback(error.into());
                }
            }
        }
    }

    fn paint_clip_label(
        &self,
        ui: &Ui,
        painter: &egui::Painter,
        rect: Rect,
        clip: &TimelineClipItem,
    ) {
        let mut reserved = 0.0;
        if clip.linked
            && rect.width() >= 24.0
            && let Some(icon) = self.icons.get(ui.ctx(), "link", 12.0)
        {
            let badge = Rect::from_min_size(
                pos2(rect.right() - 16.0, rect.top() + 2.0),
                vec2(12.0, 12.0),
            );
            painter.image(
                icon.id(),
                badge,
                Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
                CLIP_TEXT,
            );
            reserved = 14.0;
        }
        // Grouped (#708): the group icon, left of the link badge.
        if clip.grouped
            && rect.width() >= 24.0 + reserved
            && let Some(icon) = self.icons.get(ui.ctx(), "group", 12.0)
        {
            let badge = Rect::from_min_size(
                pos2(rect.right() - 16.0 - reserved, rect.top() + 2.0),
                vec2(12.0, 12.0),
            );
            painter.image(
                icon.id(),
                badge,
                Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
                CLIP_TEXT,
            );
            ui.interact(
                badge,
                ui.id()
                    .with(("group-badge", rect.min.x.to_bits(), rect.min.y.to_bits())),
                Sense::hover(),
            )
            .on_hover_text(tr(
                "Grouped · a click selects the group, Alt-click one clip, Ctrl/⌘+Shift+G ungroups",
            ));
            reserved += 14.0;
        }
        // Out of step with its linked partner (#646): a red box with the
        // difference in frames, left of the link badge.
        if !clip.out_of_sync.is_empty() && rect.width() >= 40.0 {
            let galley = painter.layout_no_wrap(
                clip.out_of_sync.to_string(),
                egui::FontId::monospace(9.0),
                Color32::WHITE,
            );
            let size = vec2(galley.size().x + 6.0, 12.0);
            let badge = Rect::from_min_size(
                pos2(rect.right() - 4.0 - reserved - size.x, rect.top() + 2.0),
                size,
            );
            painter.rect_filled(badge, 2.0, OUT_OF_SYNC);
            painter.galley(
                pos2(badge.left() + 3.0, badge.center().y - galley.size().y / 2.0),
                galley,
                Color32::WHITE,
            );
            reserved += size.x + 4.0;
        }
        super::widgets::text_elided(
            painter,
            rect.left() + 5.0,
            rect.top() + 7.5,
            &clip.name,
            theme::font(10.0),
            CLIP_TEXT,
            rect.width() - 10.0 - reserved,
        );
        // A disabled clip (#682) is veiled, its name struck through.
        if clip.disabled {
            painter.rect_filled(rect, 2.0, DISABLED_VEIL);
            let width = painter
                .layout_no_wrap(clip.name.to_string(), theme::font(10.0), CLIP_TEXT)
                .size()
                .x
                .min(rect.width() - 10.0 - reserved)
                .max(0.0);
            painter.line_segment(
                [
                    pos2(rect.left() + 5.0, rect.top() + 7.5),
                    pos2(rect.left() + 5.0 + width, rect.top() + 7.5),
                ],
                Stroke::new(1.0, CLIP_TEXT),
            );
        }
    }

    fn timeline_keyframes(
        &self,
        ui: &mut Ui,
        lanes: Rect,
        clip_rect: Rect,
        index: i32,
        clip: &TimelineClipItem,
    ) {
        let property = self.ui.get_keyframe_property();
        // The property chosen in Effect Controls or Show Keyframes is a
        // rubber band (#698, #716); Volume steps aside while track volume
        // lanes are shown (#700).
        if let Some(band) = crate::native_ui::timeline_keyframes::parse_property_id(&property)
            .filter(|property| {
                *property != prism_project::AnimatedProperty::AudioGain
                    || !self.runtime.show_track_volume.get()
            })
        {
            self.rubber_band(
                ui,
                lanes,
                super::rubber_band_ui::BandPlace::clip(clip_rect),
                crate::native_ui::rubber_band::BandTarget::Clip(index),
                band,
            );
            return;
        }
        let painter = ui.painter().with_clip_rect(lanes.intersect(clip_rect));
        let y = clip_rect.bottom() - 6.0;
        let keys: Vec<_> = clip
            .keyframes
            .iter()
            .filter(|item| {
                crate::native_ui::timeline_keyframes::property_id(item.keyframe.property)
                    == property.as_str()
            })
            .collect();
        if keys.is_empty() {
            return;
        }
        painter.hline(clip_rect.x_range(), y, Stroke::new(1.0, theme::divider()));
        for (offset, item) in keys.iter().enumerate() {
            let center = pos2(clip_rect.left() + item.ratio * clip_rect.width(), y);
            let hit = Rect::from_center_size(center, vec2(12.0, 12.0)).intersect(lanes);
            if !hit.is_positive() {
                continue;
            }
            let response = ui
                .interact(
                    hit,
                    ui.id().with(("timeline-key", index, offset)),
                    Sense::click_and_drag(),
                )
                .on_hover_text(tr_with(
                    "Keyframe · {}\nDrag to move",
                    &item.keyframe.value.to_string(),
                ));
            let radius = 4.0;
            let delta = drag_delta(ui, &response);
            let x = delta.map_or(center.x, |delta| {
                (center.x + delta.x).clamp(clip_rect.left(), clip_rect.right())
            });
            let fill = if response.hovered() || response.dragged() {
                theme::TEXT_STRONG
            } else {
                theme::ACCENT_TEXT
            };
            painter.add(egui::Shape::convex_polygon(
                vec![
                    pos2(x, y - radius),
                    pos2(x + radius, y),
                    pos2(x, y + radius),
                    pos2(x - radius, y),
                ],
                fill,
                Stroke::new(1.0, theme::WELL),
            ));
            if response.clicked() || response.drag_stopped() {
                let movement = response
                    .drag_stopped()
                    .then(|| (x - clip_rect.left()) / clip_rect.width());
                if let Err(error) =
                    self.runtime
                        .use_timeline_keyframe(&self.ui, index, item.keyframe, movement)
                {
                    self.ui.set_feedback(error.into());
                }
            }
        }
    }

    fn effect_drop(&self, ui: &mut Ui, rect: Rect, index: i32, clip: &TimelineClipItem) {
        let Some(effect) =
            egui::DragAndDrop::payload::<super::project_panel_more::EffectDrag>(ui.ctx())
        else {
            return;
        };
        if clip.audio != effect.is_audio() {
            return;
        }
        let response = ui.interact(rect, ui.id().with(("effect-drop", index)), Sense::hover());
        if response
            .dnd_hover_payload::<super::project_panel_more::EffectDrag>()
            .is_some()
        {
            ui.painter().rect_stroke(
                rect,
                2.0,
                Stroke::new(2.0, theme::ACCENT_TEXT),
                StrokeKind::Inside,
            );
        }
        if let Some(effect) =
            response.dnd_release_payload::<super::project_panel_more::EffectDrag>()
        {
            self.ui
                .invoke_command_invoked(effect.drop_command(index).into());
        }
    }

    fn clip_body(
        &self,
        ui: &Ui,
        response: &Response,
        (body, rect): (Rect, Rect),
        view: View,
        index: i32,
        clip: &TimelineClipItem,
    ) {
        let tool = self.ui.get_active_tool();
        let modifiers = ui.input(|input| input.modifiers);
        if response.hovered() && ui.input(|input| input.pointer.primary_pressed()) {
            self.ui
                .set_extend_selection(modifiers.shift || modifiers.command || modifiers.ctrl);
            self.ui.set_select_single_clip(modifiers.alt);
            if tool.as_str() == "A" {
                self.ui.invoke_clip_select_forward(index);
            }
        }
        if response.clicked() {
            self.ui.set_focused_panel("timeline".into());
            if tool.as_str() == "Z"
                && let Some(pos) = response.interact_pointer_pos()
            {
                zoom_at(&self.ui, view, pos.x);
                return;
            }
            if tool.as_str() == "A" {
                return;
            }
            if self.ui.get_extend_selection() {
                self.ui.invoke_clip_extend_selected(index);
                return;
            }
            self.ui.set_selected_clip_index(index);
            self.ui.invoke_clip_selected(index);
            if let Some(pos) = response.interact_pointer_pos() {
                let along = ((pos.x - body.left()) / body.width()).clamp(0.0, 1.0);
                self.ui
                    .invoke_seek(clip.start_ratio + along * clip.width_ratio);
            }
            if tool.as_str() == "C" {
                self.ui.invoke_command_invoked("timeline.split".into());
            }
        }
        let Some(delta) = drag_delta(ui, response) else {
            return;
        };
        let moving = matches!(tool.as_str(), "V" | "A");
        // Rows have their own heights: the move is to the row the clip's
        // middle is dragged into.
        let layout = self.rows();
        let from = usize::try_from(clip.row)
            .ok()
            .and_then(|row| self.ui.get_tracks().row_data(row))
            .map_or(0, |track| track.display_row);
        let to = layout.row_at(layout.top(from) + rect.height() / 2.0 + delta.y);
        #[allow(clippy::cast_precision_loss)]
        let rows = if tool.as_str() == "V" && delta.y.abs() > ROW_H / 2.0 {
            (to - from) as f32
        } else {
            0.0
        };
        if response.dragged() && moving && (delta.x != 0.0 || rows != 0.0) {
            let lift = if rows == 0.0 {
                0.0
            } else {
                layout.top(to) - layout.top(from)
            };
            let ghost = rect.translate(vec2(delta.x, lift));
            ui.painter().rect_filled(
                ghost,
                2.0,
                Color32::from_rgba_unmultiplied(0xc6, 0xbd, 0xff, 0x22),
            );
            ui.painter().rect_stroke(
                ghost,
                2.0,
                Stroke::new(2.0, theme::ACCENT_TEXT),
                StrokeKind::Inside,
            );
        }
        if !response.drag_stopped() {
            return;
        }
        let pixels_per_ratio = rect.width() / clip.width_ratio;
        let ratio = delta.x / body.width() * clip.width_ratio;
        if rows != 0.0 {
            #[allow(clippy::cast_possible_truncation)]
            self.ui
                .invoke_clip_moved_to_row(index, ratio, rows as i32, pixels_per_ratio);
        } else if tool.as_str() != "C" && delta.x.abs() > 3.0 {
            let origin = ui
                .input(|input| input.pointer.press_origin())
                .unwrap_or(Pos2::ZERO);
            let first_half = origin.x - body.left() < body.width() / 2.0;
            self.ui.invoke_clip_adjusted(
                index,
                ratio,
                drag_mode(&tool, first_half).into(),
                pixels_per_ratio,
            );
        }
    }

    /// Selects the clip unless it is already in the selection, then runs
    /// `command`, as the old `clip-command`.
    fn clip_command(&self, index: i32, in_selection: bool, command: &str) {
        if !in_selection && self.ui.get_selected_clip_index() != index {
            self.ui.set_selected_clip_index(index);
            self.ui.invoke_clip_selected(index);
        }
        if !command.is_empty() {
            self.ui.invoke_command_invoked(command.into());
        }
    }

    fn clip_menu(&self, ui: &mut Ui, index: i32, clip: &TimelineClipItem) {
        let item = |ui: &mut Ui, label: &str, command: &str| {
            if ui.button(tr(label)).clicked() {
                self.clip_command(index, clip.selected, command);
                ui.close();
            }
        };
        // Enable (#682), ticked while the clip is shown and heard.
        let enable = if clip.disabled {
            format!("   {}", tr("Enable"))
        } else {
            format!("✓ {}", tr("Enable"))
        };
        if ui
            .add(egui::Button::new(enable).shortcut_text(tr("Shift E")))
            .clicked()
        {
            self.clip_command(index, clip.selected, "clip.enable");
            ui.close();
        }
        // The command items, shared with the command palette (#690).
        for group in super::context_menus::clip_items(clip, self.runtime.scene_cuts_running()) {
            ui.separator();
            for (label, _, command) in group {
                item(ui, label, command);
            }
        }
        ui.separator();
        self.show_keyframes_menu(ui, index, clip);
        if ui.button(tr("Effect Controls")).clicked() {
            self.clip_command(index, clip.selected, "");
            self.ui.set_active_workspace("EDIT".into());
            self.ui.set_inspector_tab("Properties".into());
            self.ui.set_inspector_open(true);
            self.ui.set_inspector_section("Clip".into());
            ui.close();
        }
    }

    /// Show Keyframes (#716): which property the clip's rubber band
    /// shows, ticked as Effect Controls has it.
    fn show_keyframes_menu(&self, ui: &mut Ui, index: i32, clip: &TimelineClipItem) {
        let choices = self.runtime.band_choices(index);
        if choices.is_empty() {
            return;
        }
        ui.menu_button(tr("Show Keyframes"), |ui| {
            let current = self.ui.get_keyframe_property();
            for (id, name) in &choices {
                let tick = if current.as_str() == id { "✓" } else { "   " };
                if ui.button(format!("{tick} {}", tr(name))).clicked() {
                    self.clip_command(index, clip.selected, "");
                    self.ui.set_keyframe_property(id.as_str().into());
                    ui.close();
                }
            }
        });
    }

    /// While media is dragged from the Project panel: highlight the track
    /// and time it would land at; on release over a track, drop it there.
    fn media_drop(&self, ui: &Ui, area: Rect, view: View, tracks: &[TrackItem]) {
        let track_count = tracks.len();
        let dragging = self.ui.get_dragging_media();
        if dragging < 0 {
            return;
        }
        let Some(pos) = ui.input(|input| input.pointer.latest_pos()) else {
            return;
        };
        let over = area.contains(pos);
        let rows = self.rows();
        let row = rows.row_at(pos.y - area.top());
        let on_track = over && row >= 0 && usize::try_from(row).is_ok_and(|row| row < track_count);
        if on_track {
            let band = Rect::from_min_size(
                pos2(area.left(), area.top() + rows.top(row)),
                vec2(area.width(), rows.height(row) - 1.0),
            );
            let painter = ui.painter().with_clip_rect(area);
            painter.rect_filled(
                band,
                0.0,
                Color32::from_rgba_unmultiplied(0x92, 0x85, 0xf5, 0x2e),
            );
            painter.rect_stroke(
                band,
                0.0,
                Stroke::new(1.0, theme::ACCENT),
                StrokeKind::Inside,
            );
            painter.vline(pos.x, band.y_range(), Stroke::new(2.0, theme::ACCENT_TEXT));
        }
        if ui.input(|input| input.pointer.primary_released()) {
            // Alt/Option over a clip replaces it (#696).
            let over_clip = (on_track && ui.input(|input| input.modifiers.alt))
                .then(|| clip_under(&self.ui, tracks, view.ratio(pos.x), row))
                .flatten();
            if let Some(clip) = over_clip {
                self.ui.set_selected_clip_index(clip);
                self.ui.invoke_clip_selected(clip);
                self.ui.set_selected_media_index(dragging);
                self.ui
                    .invoke_command_invoked("clip.replace_dropped".into());
            } else if on_track {
                self.ui
                    .invoke_media_dropped(dragging, view.ratio(pos.x), row);
            }
            self.ui.set_dragging_media(-1);
        }
    }
}

/// The timeline clip on display row `row` at sequence position `ratio`, by
/// index.
fn clip_under(
    ui: &crate::native_ui::PrismStudio,
    tracks: &[TrackItem],
    ratio: f32,
    row: i32,
) -> Option<i32> {
    let row = i32::try_from(tracks.iter().position(|track| track.display_row == row)?).ok()?;
    ui.get_timeline_clips()
        .iter()
        .position(|clip| {
            clip.row == row
                && clip.start_ratio <= ratio
                && ratio < clip.start_ratio + clip.width_ratio
        })
        .and_then(|index| i32::try_from(index).ok())
}

fn zoom_at(ui: &crate::native_ui::PrismStudio, view: View, x: f32) {
    let zoom = (view.zoom * 2.0).min(8.0);
    let local = ((x - view.left) / view.width).clamp(0.0, 1.0);
    let offset = (view.ratio(x) - local / zoom).clamp(0.0, 1.0 - 1.0 / zoom);
    ui.set_timeline_zoom(zoom);
    ui.set_timeline_offset(offset);
    ui.invoke_view_changed();
}

/// The track row under `pos` in the lanes `area`.
fn lane_row(rows: &Rows, area: Rect, pos: egui::Pos2) -> i32 {
    rows.row_at(pos.y - area.top())
}

#[cfg(test)]
mod tests {
    use super::{drag_mode, edge_mode};

    #[test]
    fn each_tool_drags_with_its_mode() {
        assert_eq!(drag_mode("V", true), "move");
        assert_eq!(drag_mode("B", false), "ripple_out");
        assert_eq!(drag_mode("R", true), "roll_in");
        assert_eq!(drag_mode("X", false), "stretch_out");
        assert_eq!(drag_mode("C", true), "none");
        assert_eq!(edge_mode("V", true), "in");
        assert_eq!(edge_mode("B", false), "ripple_out");
        assert_eq!(edge_mode("X", true), "stretch_in");
    }
}

#[cfg(test)]
mod clip_under_tests {
    use super::clip_under;
    use crate::native_ui::{PrismStudio, TimelineClipItem, TrackItem, toolkit};

    #[test]
    fn finds_the_clip_under_a_drop_by_display_row() -> Result<(), Box<dyn std::error::Error>> {
        let ui = PrismStudio::new()?;
        // V1 is model row 0 shown on display row 1; A1 the reverse.
        let tracks = [
            TrackItem {
                display_row: 1,
                ..Default::default()
            },
            TrackItem {
                display_row: 0,
                audio: true,
                ..Default::default()
            },
        ];
        ui.set_timeline_clips(toolkit::list(vec![
            TimelineClipItem {
                row: 0,
                start_ratio: 0.2,
                width_ratio: 0.3,
                ..Default::default()
            },
            TimelineClipItem {
                row: 1,
                start_ratio: 0.2,
                width_ratio: 0.3,
                ..Default::default()
            },
        ]));
        assert_eq!(clip_under(&ui, &tracks, 0.3, 1), Some(0));
        assert_eq!(clip_under(&ui, &tracks, 0.3, 0), Some(1));
        assert_eq!(clip_under(&ui, &tracks, 0.6, 1), None, "past its end");
        assert_eq!(clip_under(&ui, &tracks, 0.3, 5), None, "no such row");
        Ok(())
    }
}
