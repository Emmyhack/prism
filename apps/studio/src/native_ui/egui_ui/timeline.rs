//! The Timeline panel: the playhead timecode and settings over
//! the track headers, the ruler beside them, video tracks above V1 and audio
//! below, and a scroll bar with zoom buttons. Lanes and clips are drawn and
//! edited in `timeline_lanes.rs`.

use super::meters::level_meter;
use super::panels::{Tab, panel_group};
use super::widgets::Action;
use super::{Studio, theme};
use crate::i18n::{en, tr, tr_with};
use crate::native_ui::TrackItem;
use crate::native_ui::toolkit::Model;
use egui::{Align2, Color32, Rect, Sense, Stroke, StrokeKind, Ui, pos2, vec2};

pub(super) const HEADER_W: f32 = 144.0;
pub(super) const RULER_H: f32 = 46.0;
pub(super) const ROW_H: f32 = crate::native_ui::track_heights::DEFAULT_HEIGHT;

/// Where each track row sits, top to bottom, with each track's own height
/// (#631). Positions are from the top of the first row; past the last
/// row, rows of the default height follow.
#[derive(Clone, Debug, Default)]
pub(super) struct Rows {
    heights: Vec<f32>,
}

impl Rows {
    pub(super) fn of(tracks: &[TrackItem]) -> Self {
        let mut heights = vec![ROW_H; tracks.len()];
        for track in tracks {
            if let Some(height) = usize::try_from(track.display_row)
                .ok()
                .and_then(|row| heights.get_mut(row))
            {
                *height = if track.height > 0.0 {
                    track.height
                } else {
                    ROW_H
                };
            }
        }
        Self { heights }
    }

    /// The top of display row `row`.
    #[allow(clippy::cast_precision_loss)]
    pub(super) fn top(&self, row: i32) -> f32 {
        let Ok(row) = usize::try_from(row) else {
            return row as f32 * ROW_H;
        };
        let inside = row.min(self.heights.len());
        self.heights[..inside].iter().sum::<f32>() + (row - inside) as f32 * ROW_H
    }

    /// Display row `row`'s height.
    pub(super) fn height(&self, row: i32) -> f32 {
        usize::try_from(row)
            .ok()
            .and_then(|row| self.heights.get(row))
            .copied()
            .unwrap_or(ROW_H)
    }

    /// The height of every row together.
    pub(super) fn total(&self) -> f32 {
        self.heights.iter().sum()
    }

    /// The row at `y` below the first row's top, with the fraction of the
    /// way down it: 1.5 is halfway down the second row.
    #[allow(clippy::cast_precision_loss)]
    pub(super) fn at(&self, y: f32) -> f32 {
        if y < 0.0 {
            return y / ROW_H;
        }
        let mut top = 0.0;
        for (row, height) in self.heights.iter().enumerate() {
            if y < top + height {
                return row as f32 + (y - top) / height;
            }
            top += height;
        }
        self.heights.len() as f32 + (y - top) / ROW_H
    }

    /// The row at `y`, as `at` without the fraction.
    #[allow(clippy::cast_possible_truncation)]
    pub(super) fn row_at(&self, y: f32) -> i32 {
        self.at(y).floor() as i32
    }
}
const SCROLL_H: f32 = 18.0;

/// Maps between sequence ratios (0 to 1) and x in the lanes, with zoom and
/// offset.
#[derive(Clone, Copy, Debug)]
pub(in crate::native_ui) struct View {
    pub(in crate::native_ui) left: f32,
    pub(in crate::native_ui) width: f32,
    pub(in crate::native_ui) zoom: f32,
    pub(in crate::native_ui) offset: f32,
}

impl View {
    pub(in crate::native_ui) fn x(self, ratio: f32) -> f32 {
        self.left + (ratio - self.offset) * self.zoom * self.width
    }

    pub(in crate::native_ui) fn ratio(self, x: f32) -> f32 {
        self.offset + (x - self.left) / self.width / self.zoom
    }
}

impl Studio {
    /// Where the first track starts below the lanes' top: under the ruler
    /// and, once there are captions, the caption lane.
    /// The open sequence's track rows, with each track's height.
    pub(super) fn rows(&self) -> Rows {
        Rows::of(&self.ui.get_tracks().iter().collect::<Vec<_>>())
    }

    pub(super) fn tracks_top(&self) -> f32 {
        RULER_H + self.caption_lane_height()
    }

    pub(super) fn timeline_group(&self, ui: &mut Ui, rect: Rect) {
        // One tab per sequence; the open one is in front.
        let hint = tr_with("{} clips", &self.ui.get_clip_count().to_string());
        let names: Vec<_> = self.ui.get_sequence_tab_names().iter().collect();
        let ids: Vec<String> = (0..names.len().max(1))
            .map(|index| format!("sequence.open.{index}"))
            .collect();
        let tabs: Vec<Tab> = if names.is_empty() {
            vec![Tab {
                id: &ids[0],
                label: self.ui.get_sequence_name().to_string(),
                hint: &hint,
            }]
        } else {
            names
                .iter()
                .zip(&ids)
                .map(|(name, id)| Tab {
                    id,
                    label: name.to_string(),
                    hint: &hint,
                })
                .collect()
        };
        let current = format!("sequence.open.{}", self.ui.get_sequence_tab());
        let (clicked, body) = panel_group(
            ui,
            rect,
            &tabs,
            &current,
            self.ui.get_focused_panel().as_str() == "timeline",
        );
        if let Some(clicked) = clicked {
            self.ui.set_focused_panel("timeline".into());
            if clicked != current && !names.is_empty() {
                self.ui.invoke_command_invoked(clicked.into());
            }
        }
        let scroll = Rect::from_min_max(pos2(body.left(), body.bottom() - SCROLL_H), body.max);
        let area = Rect::from_min_max(body.min, pos2(body.right(), scroll.top()));
        let tracks: Vec<TrackItem> = self.ui.get_tracks().iter().collect();
        let content = (self.tracks_top() + Rows::of(&tracks).total() + 12.0)
            .max(160.0)
            .max(area.height());
        let mut scroller = ui.new_child(egui::UiBuilder::new().max_rect(area));
        egui::ScrollArea::vertical()
            .id_salt("timeline-1")
            .auto_shrink(false)
            .show(&mut scroller, |ui| {
                let (content, _) =
                    ui.allocate_exact_size(vec2(area.width(), content), Sense::hover());
                let header = Rect::from_min_size(content.min, vec2(HEADER_W, content.height()));
                let lanes =
                    Rect::from_min_max(pos2(content.left() + HEADER_W, content.top()), content.max);
                self.track_headers(ui, header, &tracks);
                let view = View {
                    left: lanes.left(),
                    width: lanes.width(),
                    zoom: self.ui.get_timeline_zoom().max(1.0),
                    offset: self.ui.get_timeline_offset(),
                };
                self.lanes(ui, lanes, view, &tracks);
                if self.caption_lane_height() > 0.0 {
                    let top = content.top() + RULER_H;
                    self.caption_lanes(ui, header.left(), lanes, top, view);
                }
                self.ruler(
                    ui,
                    Rect::from_min_size(lanes.min, vec2(lanes.width(), RULER_H)),
                    view,
                );
                self.playhead(ui, lanes, view);
            });
        self.timeline_scroll_bar(ui, scroll);
    }

    /// The buttons under the timecode: Snap, Linked Selection, Add Marker,
    /// Zoom to Sequence, Insert and Overwrite.
    fn timeline_header_tools(&self, ui: &mut Ui, rect: Rect) {
        let standard = self.ui.get_keyboard_preset().as_str() == "Premiere";
        let slot = |x: f32| Rect::from_min_size(rect.min + vec2(x, 24.0), vec2(21.0, 20.0));
        if Action::new("Snap in Timeline")
            .icon_only("magnet")
            .hint("Snap in Timeline · S")
            .quiet()
            .active(self.ui.get_snap_enabled())
            .show_at(ui, &self.icons, slot(6.0))
            .clicked()
        {
            self.ui
                .invoke_command_invoked("timeline.toggle_snap".into());
        }
        if Action::new("Linked Selection")
            .icon_only("link")
            .hint("Linked Selection: off edits one side of linked clips; Alt-click for one click")
            .quiet()
            .active(self.ui.get_linked_selection())
            .show_at(ui, &self.icons, slot(29.0))
            .clicked()
        {
            self.ui
                .invoke_command_invoked("timeline.toggle_linked_selection".into());
        }
        if Action::new("Add Marker")
            .icon_only("marker")
            .hint("Add Marker · M")
            .quiet()
            .enabled(self.ui.get_clip_count() > 0)
            .show_at(ui, &self.icons, slot(52.0))
            .clicked()
        {
            self.ui.invoke_command_invoked("timeline.add_marker".into());
        }
        let fit_hint = if standard {
            en("Zoom to Sequence · Backslash")
        } else {
            en("Zoom to Sequence · F")
        };
        if Action::new("Zoom to Sequence")
            .icon_only("fit")
            .hint(fit_hint)
            .quiet()
            .enabled(self.ui.get_timeline_zoom() > 1.0)
            .show_at(ui, &self.icons, slot(75.0))
            .clicked()
        {
            self.ui.invoke_command_invoked("timeline.fit".into());
        }
        let source_ready = self.ui.get_has_project() && self.ui.get_source_ready();
        for (x, label, hint, icon, command) in [
            (
                98.0,
                en("Insert"),
                en("Insert marked source at the playhead. Right-click for video or audio only."),
                "insert",
                "source.insert",
            ),
            (
                121.0,
                en("Overwrite"),
                en("Overwrite marked source at the playhead. Right-click for video or audio only."),
                "overwrite",
                "source.overwrite",
            ),
        ] {
            let button = Action::new(label)
                .icon_only(icon)
                .hint(hint)
                .quiet()
                .enabled(source_ready)
                .show_at(ui, &self.icons, slot(x));
            #[cfg(test)]
            self.probe
                .borrow_mut()
                .timeline_source_edits
                .push(button.rect);
            if button.clicked() {
                self.ui.set_focused_panel("timeline".into());
                self.ui.invoke_command_invoked(command.into());
            }
            if source_ready {
                self.source_edit_menu(&button, command);
            }
        }
    }

    fn track_headers(&self, ui: &mut Ui, rect: Rect, tracks: &[TrackItem]) {
        let painter = ui.painter().clone();
        painter.rect_filled(rect, 0.0, theme::PANEL);
        painter.text(
            rect.min + vec2(8.0, 14.0),
            Align2::LEFT_CENTER,
            self.ui.get_timecode().as_str(),
            egui::FontId::monospace(18.0),
            theme::ACCENT_TEXT,
        );
        self.timeline_header_tools(ui, rect);
        self.header_rows(ui, &painter, rect, tracks);
    }

    /// Each track's header at its own height, and the gutter between the
    /// video and audio tracks.
    fn header_rows(&self, ui: &mut Ui, painter: &egui::Painter, rect: Rect, tracks: &[TrackItem]) {
        let rows = Rows::of(tracks);
        for (index, track) in tracks.iter().enumerate() {
            let top = rect.top() + self.tracks_top() + rows.top(track.display_row);
            let row = Rect::from_min_size(
                pos2(rect.left(), top),
                vec2(rect.width(), rows.height(track.display_row) - 1.0),
            );
            self.probe.borrow_mut().track_header(index, row);
            self.track_header(ui, row, i32::try_from(index).unwrap_or(-1), track);
        }
        let videos = self.ui.get_video_track_count();
        if videos > 0 && usize::try_from(videos).unwrap_or(0) < tracks.len() {
            let y = rect.top() + self.tracks_top() + rows.top(videos) - 3.0;
            painter.rect_filled(
                Rect::from_min_size(pos2(rect.left(), y), vec2(rect.width(), 4.0)),
                0.0,
                theme::GUTTER,
            );
        }
    }

    fn track_header(&self, ui: &mut Ui, row: Rect, index: i32, track: &TrackItem) {
        let painter = ui.painter().clone();
        // Registered first so the header's buttons, added after, take their
        // own clicks; the row keeps the right-click menu.
        let response = ui.interact(row, ui.id().with(("track-header", index)), Sense::click());
        let described = if track.title.is_empty() {
            track.name.to_string()
        } else {
            format!("{} {}", track.name, track.title)
        };
        super::widgets::describe_as(&response, egui::WidgetType::Button, &described);
        painter.rect_filled(row, 0.0, Color32::from_rgb(0x27, 0x27, 0x2f));
        if !track.title.is_empty() {
            // The name along the bottom edge, below the buttons.
            painter.with_clip_rect(row.shrink2(vec2(4.0, 0.0))).text(
                pos2(row.left() + 6.0, row.bottom() - 1.0),
                Align2::LEFT_BOTTOM,
                track.title.as_str(),
                theme::font(9.0),
                theme::text_dim(),
            );
        }
        painter.hline(
            row.x_range(),
            row.bottom() + 0.5,
            Stroke::new(1.0, theme::GUTTER),
        );
        let action = |name: &str| self.ui.invoke_track_action(index, name.into());
        let at = |x: f32, h: f32| {
            Rect::from_min_size(
                pos2(row.left() + x, row.center().y - h / 2.0),
                vec2(22.0, h),
            )
        };
        let (lock_icon, lock_hint) = if track.locked {
            ("lock", en("Unlock track"))
        } else {
            ("unlock", en("Lock track"))
        };
        if Action::new("Toggle Track Lock")
            .icon_only(lock_icon)
            .hint(lock_hint)
            .quiet()
            .active(track.locked)
            .show_at(ui, &self.icons, at(4.0, 22.0))
            .clicked()
        {
            action("lock");
        }
        self.track_target(
            ui,
            Rect::from_min_size(
                pos2(row.left() + 30.0, row.center().y - 11.0),
                vec2(30.0, 22.0),
            ),
            track,
            index,
        );
        self.track_output(ui, row, index, track);
        let sync_hint = if track.sync_locked {
            en(
                "Sync lock on: this track stays in sync when other tracks ripple. Click to turn it off",
            )
        } else {
            en("Sync lock off: this track stays put when other tracks ripple. Click to turn it on")
        };
        let sync_x = if track.audio { 118.0 } else { 92.0 };
        if Action::new("Toggle Sync Lock")
            .icon_only("sync-lock")
            .hint(sync_hint)
            .quiet()
            .active(track.sync_locked)
            .show_at(ui, &self.icons, at(sync_x, 22.0))
            .clicked()
        {
            action("sync");
        }
        if track.source_patched {
            painter.circle_filled(
                pos2(row.left() + 62.0, row.top() + 5.0),
                2.0,
                theme::ACCENT_TEXT,
            );
        }
        response.context_menu(|ui| self.track_menu(ui, index, track));
        self.track_height_grip(ui, row, index, track);
    }

    /// The header's bottom edge: drag it to change the track's height
    /// (#631).
    fn track_height_grip(&self, ui: &mut Ui, row: Rect, index: i32, track: &TrackItem) {
        let edge = Rect::from_min_max(
            pos2(row.left(), row.bottom() - 3.0),
            pos2(row.right(), row.bottom() + 2.0),
        );
        let grip = ui.interact(edge, ui.id().with(("track-height", index)), Sense::drag());
        super::widgets::describe_as(
            &grip,
            egui::WidgetType::Other,
            &tr_with("Height of {}", &track.name),
        );
        #[cfg(test)]
        {
            let mut probe = self.probe.borrow_mut();
            let at = usize::try_from(index).unwrap_or(usize::MAX);
            if probe.track_height_grips.len() <= at {
                probe.track_height_grips.resize(at + 1, None);
            }
            probe.track_height_grips[at] = Some(edge);
        }
        if grip.hovered() || grip.dragged() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeVertical);
        }
        let moved = grip.drag_delta().y;
        if grip.dragged() && moved != 0.0 {
            let height = if track.height > 0.0 {
                track.height
            } else {
                ROW_H
            };
            if let Ok(index) = usize::try_from(index) {
                self.runtime
                    .set_track_height(&self.ui, index, height + moved);
            }
        }
    }

    /// Mute, solo and the level meter of an audio track, or a video track's
    /// output toggle.
    fn track_output(&self, ui: &mut Ui, row: Rect, index: i32, track: &TrackItem) {
        let painter = ui.painter().clone();
        let action = |name: &str| self.ui.invoke_track_action(index, name.into());
        let at = |x: f32, h: f32| {
            Rect::from_min_size(
                pos2(row.left() + x, row.center().y - h / 2.0),
                vec2(22.0, h),
            )
        };
        if track.audio {
            for (x, label, on, hint, name) in [
                (
                    66.0,
                    "M",
                    track.muted,
                    if track.muted {
                        en("Unmute track")
                    } else {
                        en("Mute track")
                    },
                    "mute",
                ),
                (
                    92.0,
                    "S",
                    track.solo,
                    if track.solo {
                        en("Stop soloing this track")
                    } else {
                        en("Solo this track")
                    },
                    "solo",
                ),
            ] {
                if Self::track_toggle(
                    ui,
                    Rect::from_min_size(
                        pos2(row.left() + x, row.center().y - 10.0),
                        vec2(22.0, 20.0),
                    ),
                    label,
                    on,
                    hint,
                ) {
                    action(name);
                }
            }
            level_meter(
                &painter,
                Rect::from_min_size(
                    pos2(row.left() + 4.0, row.bottom() - 4.0),
                    vec2(row.width() - 8.0, 3.0),
                ),
                track.level,
                track.hold,
                false,
            );
        } else {
            let (icon, hint) = if track.visible {
                ("eye", en("Hide this track in the output"))
            } else {
                ("eye-off", en("Show this track in the output"))
            };
            if Action::new("Toggle Track Output")
                .icon_only(icon)
                .hint(hint)
                .quiet()
                .active(!track.visible)
                .show_at(ui, &self.icons, at(66.0, 22.0))
                .clicked()
            {
                action("visible");
            }
        }
    }

    /// The track name, which doubles as the targeting control.
    fn track_target(&self, ui: &mut Ui, rect: Rect, track: &TrackItem, index: i32) {
        let sense = if track.locked {
            Sense::hover()
        } else {
            Sense::click()
        };
        let hint = if track.locked {
            en("Unlock the track to target it")
        } else if track.targeted {
            en("Stop targeting this track")
        } else {
            en("Target this track for Insert, Overwrite and Paste")
        };
        let response = ui
            .interact(rect, ui.id().with(("target", index)), sense)
            .on_hover_text(tr(hint));
        let (fill, border, text) = match (track.targeted, track.audio) {
            (true, true) => (
                Color32::from_rgb(0x2e, 0x6a, 0x5c),
                Color32::from_rgb(0x6f, 0xc4, 0xad),
                Color32::WHITE,
            ),
            (true, false) => (
                Color32::from_rgb(0x5a, 0x4a, 0x8c),
                Color32::from_rgb(0xb4, 0xa0, 0xf2),
                Color32::WHITE,
            ),
            (false, audio) => (
                if response.hovered() && !track.locked {
                    theme::HOVER
                } else {
                    theme::RAISED
                },
                Color32::from_rgb(0x3d, 0x3d, 0x48),
                if audio {
                    Color32::from_rgb(0x81, 0xbd, 0xac)
                } else {
                    Color32::from_rgb(0xb6, 0xa9, 0xe5)
                },
            ),
        };
        let painter = ui.painter();
        painter.rect_filled(rect, 3.0, fill);
        painter.rect_stroke(rect, 3.0, Stroke::new(1.0, border), StrokeKind::Inside);
        painter.text(
            rect.center(),
            Align2::CENTER_CENTER,
            track.name.as_str(),
            theme::bold(11.0),
            text,
        );
        response.widget_info(|| {
            egui::WidgetInfo::labeled(
                egui::WidgetType::Button,
                !track.locked,
                tr_with("Target {}", &track.name),
            )
        });
        if response.clicked() {
            self.ui.invoke_track_action(index, "target".into());
        }
    }

    /// A small square on/off button (mute, solo); true when clicked.
    fn track_toggle(ui: &mut Ui, rect: Rect, label: &str, on: bool, hint: &str) -> bool {
        let hint = &*tr(hint);
        let response = ui
            .interact(
                rect,
                ui.id().with(("toggle", label, rect.min.y.to_bits())),
                Sense::click(),
            )
            .on_hover_text(hint);
        let fill = if on {
            theme::ACCENT
        } else if response.hovered() {
            theme::HOVER
        } else {
            theme::RAISED
        };
        ui.painter().rect_filled(rect, 3.0, fill);
        ui.painter().text(
            rect.center(),
            Align2::CENTER_CENTER,
            label,
            theme::bold(11.0),
            if on { theme::ON_ACCENT } else { theme::TEXT },
        );
        response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, hint));
        response.clicked()
    }

    fn track_menu(&self, ui: &mut Ui, index: i32, track: &TrackItem) {
        let item = |ui: &mut Ui, label: &str, enabled: bool, action: &str| {
            if ui
                .add_enabled(enabled, egui::Button::new(tr(label)))
                .clicked()
            {
                self.ui.invoke_track_action(index, action.into());
                ui.close();
            }
        };
        item(
            ui,
            if track.locked {
                "Unlock Track"
            } else {
                "Lock Track"
            },
            true,
            "lock",
        );
        item(
            ui,
            if track.targeted {
                "Stop Targeting"
            } else {
                "Target Track"
            },
            !track.locked,
            "target",
        );
        item(
            ui,
            if track.source_patched {
                "Use Automatic Source Routing"
            } else if track.audio {
                "Patch Source Audio Here"
            } else {
                "Patch Source Video Here"
            },
            track.source_patched || !track.locked,
            "source-patch",
        );
        item(
            ui,
            if track.sync_locked {
                "Turn Off Sync Lock"
            } else {
                "Turn On Sync Lock"
            },
            true,
            "sync",
        );
        if track.audio {
            item(
                ui,
                if track.muted {
                    "Unmute Track"
                } else {
                    "Mute Track"
                },
                true,
                "mute",
            );
            item(
                ui,
                if track.solo {
                    "Unsolo Track"
                } else {
                    "Solo Track"
                },
                true,
                "solo",
            );
        } else {
            item(
                ui,
                if track.visible {
                    "Hide Track Output"
                } else {
                    "Show Track Output"
                },
                true,
                "visible",
            );
        }
        ui.separator();
        item(ui, "Move Track Up", true, "raise");
        item(ui, "Move Track Down", true, "lower");
        ui.separator();
        item(ui, "Add Video Track", true, "add-video");
        item(ui, "Add Audio Track", true, "add-audio");
        item(ui, "Delete Track", !track.locked, "delete");
        item(ui, "Rename Track…", true, "rename");
    }

    /// Timecodes, the marked range, ticks, captions, markers; click or drag
    /// to move the playhead.
    fn ruler(&self, ui: &mut Ui, rect: Rect, view: View) {
        let response = ui.interact(rect, ui.id().with("ruler"), Sense::click_and_drag());
        #[cfg(test)]
        {
            self.probe.borrow_mut().ruler = Some(rect);
        }
        super::widgets::describe(&response, egui::WidgetType::Slider, "Timeline ruler");
        let painter = ui.painter().with_clip_rect(rect);
        painter.rect_filled(rect, 0.0, theme::PANEL);
        self.render_bar(&painter, rect, view);
        let width = rect.width();
        for (index, label) in self.ui.get_ruler_labels().iter().enumerate() {
            let shown =
                matches!(index, 0 | 2 | 5) || (width >= 700.0 && index != 4) || width >= 1000.0;
            if shown {
                #[allow(clippy::cast_precision_loss)]
                let x = (index as f32 * width / 5.0 + 4.0).min(width - 70.0);
                painter.text(
                    pos2(rect.left() + x, rect.top() + 29.0),
                    Align2::LEFT_CENTER,
                    label.as_str(),
                    egui::FontId::monospace(10.0),
                    theme::text_dim(),
                );
            }
        }
        for tick in 0..=20_u8 {
            let x = rect.left() + f32::from(tick) * (width - 1.0) / 20.0;
            let height = if tick % 4 == 0 { 12.0 } else { 6.0 };
            painter.vline(
                x,
                (rect.bottom() - height)..=rect.bottom(),
                Stroke::new(1.0, theme::text_faint()),
            );
        }
        if self.ui.show_work_area() {
            self.work_area(ui, &painter, rect, view);
        }
        response.context_menu(|ui| {
            let mut visible = self.ui.show_work_area();
            if ui.checkbox(&mut visible, tr("Show Work Area")).changed() {
                self.ui
                    .invoke_command_invoked("timeline.toggle_work_area".into());
                ui.close();
            }
        });
        if self.ruler_markers(ui, &painter, rect, view) {
            return;
        }

        if let Some(pos) = response.interact_pointer_pos()
            && (response.clicked() || response.dragged())
        {
            self.ui.set_focused_panel("timeline".into());
            let ratio = if response.dragged() {
                view.offset + ((pos.x - rect.left()) / width).clamp(0.0, 1.0) / view.zoom
            } else {
                view.ratio(pos.x)
            };
            self.ui.invoke_scrub(ratio);
        }
    }

    /// The render bar along the top of the ruler (`docs/QUESTIONS.md`,
    /// "Preview render cache"): green over rendered frames, red over
    /// frames whose effects need a render.
    fn render_bar(&self, painter: &egui::Painter, rect: Rect, view: View) {
        use crate::native_ui::render_bar::FrameRender;
        for (from, to, status) in self.runtime.render_bar_runs() {
            let colour = match status {
                FrameRender::Rendered => theme::SUCCESS,
                FrameRender::Needed => theme::ERROR,
                FrameRender::Nothing => continue,
            };
            let (left, right) = (view.x(from), view.x(to).max(view.x(from) + 1.0));
            painter.rect_filled(
                Rect::from_min_max(pos2(left, rect.top() + 1.0), pos2(right, rect.top() + 4.0)),
                0.0,
                colour,
            );
        }
    }

    fn work_area(&self, ui: &mut Ui, painter: &egui::Painter, rect: Rect, view: View) {
        let (marked_in, marked_out) = (
            self.ui.get_sequence_in_ratio(),
            self.ui.get_sequence_out_ratio(),
        );
        if marked_in < 0.0 && marked_out < 0.0 {
            return;
        }
        let from = view.x(marked_in.max(0.0));
        let to = view.x(if marked_out >= 0.0 { marked_out } else { 1.0 });
        let range = Rect::from_min_max(pos2(from, rect.bottom() - 10.0), pos2(to, rect.bottom()));
        painter.rect_filled(
            range,
            0.0,
            Color32::from_rgba_unmultiplied(0xc6, 0xbd, 0xff, 0x40),
        );
        painter.rect_stroke(
            range,
            0.0,
            Stroke::new(1.0, theme::ACCENT_TEXT),
            StrokeKind::Inside,
        );
        for (out, ratio, hint) in [
            (false, marked_in, en("Drag sequence In")),
            (true, marked_out, en("Drag sequence Out")),
        ] {
            if ratio < 0.0 {
                continue;
            }
            let x = view.x(ratio);
            let handle = Rect::from_min_size(pos2(x - 5.0, rect.bottom() - 12.0), vec2(10.0, 12.0))
                .intersect(rect);
            if !handle.is_positive() {
                continue;
            }
            #[cfg(test)]
            if !out {
                self.probe.borrow_mut().sequence_in_handle = Some(handle);
            }
            let response = ui
                .interact(handle, ui.id().with(("work-area", out)), Sense::drag())
                .on_hover_cursor(egui::CursorIcon::ResizeHorizontal)
                .on_hover_text(tr(hint));
            let grip = Rect::from_center_size(pos2(x, handle.center().y), vec2(3.0, 10.0));
            painter.rect_filled(
                grip,
                1.0,
                if response.hovered() || response.dragged() {
                    theme::TEXT_STRONG
                } else {
                    theme::ACCENT_TEXT
                },
            );
            if (response.dragged() || response.drag_stopped())
                && let Some(pointer) = response.interact_pointer_pos()
            {
                self.runtime.drag_sequence_mark(
                    &self.ui,
                    out,
                    view.ratio(pointer.x.clamp(rect.left(), rect.right())),
                );
            }
        }
    }

    /// Marker flags on the ruler; true when one was clicked or dragged.
    fn ruler_markers(&self, ui: &mut Ui, painter: &egui::Painter, rect: Rect, view: View) -> bool {
        let selected = self.ui.get_selected_marker_index();
        let mut marker_clicked = false;
        for (index, marker) in self.ui.get_timeline_markers().iter().enumerate() {
            if marker.range > 0.0 {
                let from = view.x(marker.ratio).max(rect.left());
                let to = view
                    .x((marker.ratio + marker.range).min(1.0))
                    .min(rect.right());
                if to > from {
                    painter.line_segment(
                        [pos2(from, rect.top() + 14.0), pos2(to, rect.top() + 14.0)],
                        Stroke::new(3.0, theme::color(marker.color)),
                    );
                }
            }
            if marker.ratio < view.offset || marker.ratio > view.offset + 1.0 / view.zoom {
                continue;
            }
            let index = i32::try_from(index).unwrap_or(-1);
            let flag = Rect::from_min_size(
                pos2(view.x(marker.ratio) - 5.0, rect.top() + 6.0),
                vec2(11.0, 9.0),
            );
            painter.rect_filled(flag, 1.0, theme::color(marker.color));
            if selected == index {
                // The selected flag keeps its colour and gains a white outline.
                painter.rect_stroke(
                    flag,
                    1.0,
                    Stroke::new(1.5, Color32::WHITE),
                    StrokeKind::Outside,
                );
            }
            #[cfg(test)]
            if index == 0 {
                self.probe.borrow_mut().first_marker_flag = Some(flag);
            }
            let response = ui
                .interact(
                    flag.expand2(vec2(0.0, 1.5)),
                    ui.id().with(("marker-flag", index)),
                    Sense::click_and_drag(),
                )
                .on_hover_cursor(egui::CursorIcon::Grab);
            if response.clicked() || response.drag_started() {
                marker_clicked = true;
                self.ui.set_selected_clip_marker_index(-1);
                self.ui.set_selected_marker_index(index);
                self.ui.set_marker_label(marker.label.clone());
            }
            if response.clicked() {
                self.ui.invoke_seek(marker.ratio);
            }
            // Dragging a flag shows where it will land; letting go moves the
            // marker there as one undoable step.
            let Some(grab) = response.interact_pointer_pos() else {
                continue;
            };
            let x = grab.x.clamp(rect.left(), rect.right());
            if response.dragged() {
                marker_clicked = true;
                painter.vline(x, rect.y_range(), Stroke::new(1.5, theme::ACCENT_TEXT));
            }
            if response.drag_stopped() {
                marker_clicked = true;
                if let Err(error) = self.runtime.drag_marker(&self.ui, index, view.ratio(x)) {
                    self.ui.set_feedback(error.into());
                }
            }
        }
        marker_clicked
    }

    /// Zoom out, the scroll thumb, zoom in.
    fn timeline_scroll_bar(&self, ui: &mut Ui, rect: Rect) {
        let zoom = self.ui.get_timeline_zoom().max(1.0);
        let out = Rect::from_min_size(
            pos2(rect.left() + HEADER_W - 24.0, rect.top()),
            vec2(20.0, SCROLL_H),
        );
        if Action::new("Zoom Out")
            .icon_only("zoom-out")
            .hint("Zoom Out · Minus")
            .quiet()
            .enabled(zoom > 1.0)
            .show_at(ui, &self.icons, out)
            .clicked()
        {
            let zoom = (zoom / 2.0).max(1.0);
            self.ui.set_timeline_zoom(zoom);
            self.ui
                .set_timeline_offset(self.ui.get_timeline_offset().min(1.0 - 1.0 / zoom));
            self.ui.invoke_view_changed();
        }
        let track = Rect::from_min_max(
            pos2(rect.left() + HEADER_W, rect.top()),
            pos2(rect.right() - 26.0, rect.bottom()),
        );
        let response = ui.interact(
            track,
            ui.id().with("timeline-scroll"),
            Sense::click_and_drag(),
        );
        super::widgets::describe(&response, egui::WidgetType::ScrollBar, "Timeline scroll");
        let thumb = Rect::from_min_size(
            pos2(
                track.left() + track.width() * self.ui.get_timeline_offset(),
                track.top() + 5.0,
            ),
            vec2((track.width() / zoom).max(16.0), 8.0),
        );
        let colour = if response.hovered() {
            Color32::from_rgb(0x77, 0x6f, 0x8c)
        } else {
            Color32::from_rgb(0x59, 0x53, 0x68)
        };
        ui.painter().rect_filled(thumb, 4.0, colour);
        if let Some(pos) = response.interact_pointer_pos()
            && (response.clicked() || response.dragged())
        {
            let offset = ((pos.x - track.left()) / track.width() - 0.5 / zoom)
                .clamp(0.0, (1.0 - 1.0 / zoom).max(0.0));
            self.ui.set_timeline_offset(offset);
            self.ui.invoke_view_changed();
        }
        let zoom_in =
            Rect::from_min_size(pos2(rect.right() - 22.0, rect.top()), vec2(20.0, SCROLL_H));
        if Action::new("Zoom In")
            .icon_only("zoom-in")
            .hint("Zoom In · Equals")
            .quiet()
            .enabled(zoom < 8.0)
            .show_at(ui, &self.icons, zoom_in)
            .clicked()
        {
            self.ui.set_timeline_zoom((zoom * 2.0).min(8.0));
            self.ui.invoke_view_changed();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::View;

    #[test]
    fn the_view_maps_ratios_through_zoom_and_offset() {
        let view = View {
            left: 100.0,
            width: 800.0,
            zoom: 2.0,
            offset: 0.25,
        };
        assert!((view.x(0.25) - 100.0).abs() < 1e-4);
        assert!((view.x(0.75) - 900.0).abs() < 1e-4);
        assert!((view.ratio(500.0) - 0.5).abs() < 1e-6);
    }
}
