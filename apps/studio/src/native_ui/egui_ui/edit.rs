//! The Edit workspace's layout: in Editing, a top row with the
//! Source group (Source monitor, Effect Controls, Audio Track Mixer, Scopes)
//! beside Program, a splitter, and a bottom row with the Project group,
//! Tools, the Timeline and the Audio Meters. Assembly gives the Project
//! group the full height at the left. Panels not yet ported show a
//! placeholder in their group.

use super::panels::{ScrubBar, Tab, panel_group};
use super::widgets::Action;
use super::{Studio, theme};
use crate::native_ui::toolkit::Model;
use egui::{Align2, Rect, Sense, Ui, pos2, vec2};

const GAP: f32 = 3.0;
const TOOLS: f32 = 32.0;
const METERS: f32 = 50.0;
const SPLITTER: f32 = 6.0;

/// Where each Edit panel sits.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct EditLayout {
    pub(super) source: Rect,
    pub(super) program: Rect,
    pub(super) splitter: Rect,
    pub(super) project: Rect,
    pub(super) tools: Rect,
    pub(super) timeline: Rect,
    pub(super) meters: Rect,
}

/// The layout in `rect` for the Assembly or Editing preset, with the
/// monitors `monitor_height` tall (kept between 200 points and 230 points
/// short of the workspace).
pub(super) fn edit_layout(rect: Rect, assembly: bool, monitor_height: f32) -> EditLayout {
    let (width, height) = (rect.width(), rect.height());
    let left_w = if assembly {
        (width * 0.34).clamp(320.0, 560.0)
    } else {
        (width * 0.26).clamp(260.0, 420.0)
    };
    let top_x = if assembly { left_w + GAP * 2.0 } else { GAP };
    let top_w = width - top_x - GAP;
    let top_h = monitor_height.min(height - 230.0).max(200.0);
    let bottom_y = GAP + top_h + SPLITTER;
    let tools_x = left_w + GAP * 2.0;
    let timeline_x = tools_x + TOOLS + GAP;
    let source_w = (top_w - GAP) / 2.0;
    let at =
        |x: f32, y: f32, w: f32, h: f32| Rect::from_min_size(rect.min + vec2(x, y), vec2(w, h));
    let project_y = if assembly { GAP } else { bottom_y };
    EditLayout {
        source: at(top_x, GAP, source_w, top_h),
        program: at(top_x + source_w + GAP, GAP, top_w - source_w - GAP, top_h),
        splitter: at(top_x, GAP + top_h, top_w, SPLITTER),
        project: at(GAP, project_y, left_w, height - project_y - GAP),
        tools: at(tools_x, bottom_y, TOOLS, height - bottom_y - GAP),
        timeline: at(
            timeline_x,
            bottom_y,
            width - timeline_x - METERS - GAP * 2.0,
            height - bottom_y - GAP,
        ),
        meters: at(
            width - METERS - GAP,
            bottom_y,
            METERS,
            height - bottom_y - GAP,
        ),
    }
}

/// The tools, Timeline and meters filling `full` when the Timeline is
/// maximized.
fn maximized_timeline(full: Rect) -> (Rect, Rect, Rect) {
    let tools = Rect::from_min_size(full.min, vec2(TOOLS, full.height()));
    let meters = Rect::from_min_max(pos2(full.right() - METERS, full.top()), full.max);
    let timeline = Rect::from_min_max(
        pos2(tools.right() + GAP, full.top()),
        pos2(meters.left() - GAP, full.bottom()),
    );
    (tools, timeline, meters)
}

/// Which panel the Source group shows in front.
fn upper_panel(inspector_open: bool, inspector_tab: &str) -> &str {
    if inspector_open
        && matches!(
            inspector_tab,
            "Properties"
                | "Selection Properties"
                | "Mixer"
                | "Clip Mixer"
                | "Colour"
                | "Scopes"
                | "Timecode"
                | "Sound"
                | "Reference"
                | "Shortcuts"
        )
    {
        inspector_tab
    } else {
        "Source"
    }
}

impl Studio {
    pub(super) fn edit(&self, ui: &mut Ui) {
        let rect = ui.max_rect();
        if self.maximized(ui, rect) {
            return;
        }
        let layout = edit_layout(
            rect,
            self.ui.get_layout_preset().as_str() == "Assembly",
            self.ui.get_monitor_height(),
        );
        self.source_group(ui, layout.source);
        self.probe.borrow_mut().program = Some(layout.program);
        self.program_group(ui, layout.program);
        self.monitor_splitter(ui, layout.splitter);
        self.project_group(ui, layout.project);
        self.tools_strip(ui, layout.tools);
        self.timeline_group(ui, layout.timeline);
        self.audio_meters(ui, layout.meters);
    }

    /// Drag to resize the monitors against the timeline.
    /// Draws only the maximized panel group across the workspace
    /// (`docs/QUESTIONS.md`, "Panel focus and maximize"); the Timeline
    /// keeps its tools and meters. Returns whether a group is maximized.
    fn maximized(&self, ui: &mut Ui, rect: Rect) -> bool {
        let full = rect.shrink(GAP);
        match self.ui.get_maximized_panel().as_str() {
            "upper" => self.source_group(ui, full),
            "program" => {
                self.probe.borrow_mut().program = Some(full);
                self.program_group(ui, full);
            }
            "lower" => self.project_group(ui, full),
            "timeline" => {
                let (tools, timeline, meters) = maximized_timeline(full);
                self.tools_strip(ui, tools);
                self.timeline_group(ui, timeline);
                self.audio_meters(ui, meters);
            }
            _ => return false,
        }
        #[cfg(test)]
        {
            self.probe.borrow_mut().maximized = Some(full);
        }
        true
    }

    fn monitor_splitter(&self, ui: &mut Ui, rect: Rect) {
        let response = ui
            .interact(rect, ui.id().with("monitor-splitter"), Sense::drag())
            .on_hover_cursor(egui::CursorIcon::ResizeRow);
        if response.hovered() || response.dragged() {
            ui.painter().rect_filled(rect, 0.0, theme::ACCENT);
        }
        if response.dragged() {
            let window = ui.ctx().content_rect().height();
            let height = (self.ui.get_monitor_height() + response.drag_delta().y)
                .min(window - 360.0)
                .max(200.0);
            self.ui.set_monitor_height(height);
        }
    }

    /// The Source group's tabs; the optional ones appear while `upper` is
    /// shown.
    fn source_tabs(&self, upper: &str) -> Vec<Tab<'static>> {
        let media = self.ui.get_selected_media();
        let source_label = if media.is_empty() {
            "Source: (no clips)".to_owned()
        } else {
            format!("Source: {media}")
        };
        let mut tabs = vec![
            Tab {
                id: "Source",
                label: source_label,
                hint: "",
            },
            Tab {
                id: "Properties",
                label: "Effect Controls".into(),
                hint: "Properties of the selected clip, title or source",
            },
            Tab {
                id: "Mixer",
                label: "Audio Track Mixer".into(),
                hint: "Track gain, pan, mute, solo and levels",
            },
            Tab {
                id: "Colour",
                label: "Colour".into(),
                hint: "Basic correction, curves and colour wheels for the selected clip",
            },
            Tab {
                id: "Scopes",
                label: "Scopes".into(),
                hint: "Program brightness and colour",
            },
            Tab {
                id: "Sound",
                label: "Sound".into(),
                hint: "Audio type, rumble, clarity and levels for the selected audio clip",
            },
            Tab {
                id: "Timecode",
                label: "Timecode".into(),
                hint: "Program and Source timecodes in large type",
            },
        ];
        if upper == "Clip Mixer" {
            tabs.push(Tab {
                id: "Clip Mixer",
                label: "Audio Clip Mixer".into(),
                hint: "Clip gain at the playhead",
            });
        }
        if upper == "Selection Properties" {
            tabs.push(Tab {
                id: "Selection Properties",
                label: "Properties".into(),
                hint: "Transform, audio, and text controls for the current selection",
            });
        }
        if upper == "Reference" {
            tabs.push(Tab {
                id: "Reference",
                label: "Reference Monitor".into(),
                hint: "Hold a Program frame for comparison",
            });
        }
        if upper == "Shortcuts" {
            tabs.push(Tab {
                id: "Shortcuts",
                label: "Keyboard Shortcuts".into(),
                hint: "Keyboard preset and shortcut list",
            });
        }
        tabs
    }

    fn source_group(&self, ui: &mut Ui, rect: Rect) {
        let upper =
            upper_panel(self.ui.get_inspector_open(), &self.ui.get_inspector_tab()).to_owned();
        let tabs = self.source_tabs(&upper);
        let (clicked, body) = panel_group(
            ui,
            rect,
            &tabs,
            &upper,
            self.ui.get_focused_panel().as_str() == "upper",
        );
        if let Some(id) = clicked {
            self.ui.set_focused_panel("upper".into());
            match id.as_str() {
                "Source" => self.ui.set_inspector_open(false),
                "Scopes" => self.ui.invoke_command_invoked("view.scopes".into()),
                _ => {
                    self.ui.set_inspector_open(true);
                    self.ui.set_inspector_tab(id.into());
                }
            }
        }
        match upper.as_str() {
            "Source" => self.source_monitor(ui, body),
            "Properties" => self.effect_controls(ui, body),
            "Selection Properties" => self.properties_panel(ui, body),
            "Mixer" => self.mixer(ui, body),
            "Clip Mixer" => self.clip_mixer(ui, body),
            "Scopes" => self.scopes(ui, body),
            "Timecode" => self.timecode_panel(ui, body),
            "Reference" => self.reference_monitor(ui, body),
            "Colour" => self.colour_panel(ui, body),
            "Sound" => self.sound_panel(ui, body),
            _ => self.shortcuts(ui, body),
        }
    }

    fn source_monitor(&self, ui: &mut Ui, body: Rect) {
        let transport = Rect::from_min_max(pos2(body.left(), body.bottom() - 34.0), body.max);
        let bar = Rect::from_min_size(
            pos2(body.left(), transport.top() - 16.0),
            vec2(body.width(), 16.0),
        );
        let times = Rect::from_min_size(
            pos2(body.left(), bar.top() - 24.0),
            vec2(body.width(), 24.0),
        );
        let well = Rect::from_min_max(body.min, pos2(body.right(), times.top()));
        let painter = ui.painter().clone();
        painter.rect_filled(well, 0.0, theme::WELL);
        let well = self.source_comparison(ui, well, times);
        if !self.source_view(ui, well) {
            let galley = painter.layout(
                self.ui.get_source_detail().to_string(),
                theme::font(11.0),
                theme::text_faint(),
                well.width() - 20.0,
            );
            painter.galley(
                well.center() - galley.size() / 2.0,
                galley,
                theme::text_faint(),
            );
        }
        let source = ui.interact(well, ui.id().with("source-well"), Sense::click());
        if source.clicked() {
            self.ui.set_focused_panel("upper".into());
        }
        source.context_menu(|ui| {
            for (label, command) in [
                ("Mark In", "source.mark_in"),
                ("Mark Out", "source.mark_out"),
                ("Clear In and Out", "source.clear_marks"),
                ("Reverse Match Frame", "source.reverse_match_frame"),
                ("Play/Stop Source", "source.play_pause"),
                ("Export Source Frame", "source.export_frame"),
            ] {
                if ui
                    .add_enabled(self.ui.get_source_ready(), egui::Button::new(label))
                    .clicked()
                {
                    self.ui.invoke_command_invoked(command.into());
                    ui.close();
                }
            }
        });
        let dropped = self.ui.get_dropped_source_frames();
        if self.ui.get_source_playing() || dropped > 0 {
            painter.text(
                well.left_top() + egui::vec2(8.0, 8.0),
                Align2::LEFT_TOP,
                format!("Dropped frames: {dropped}"),
                theme::font(9.0),
                if dropped == 0 {
                    theme::text_dim()
                } else {
                    theme::ERROR
                },
            );
        }
        painter.text(
            pos2(times.left() + 10.0, times.center().y),
            Align2::LEFT_CENTER,
            self.ui.get_source_timecode().as_str(),
            egui::FontId::monospace(13.0),
            theme::ACCENT_TEXT,
        );
        let range = self.ui.get_source_range_label();
        let length = if range.as_str() == "—" {
            self.ui.get_source_duration_label()
        } else {
            range
        };
        painter.text(
            pos2(times.right() - 10.0, times.center().y),
            Align2::RIGHT_CENTER,
            length.as_str(),
            egui::FontId::monospace(13.0),
            theme::TEXT,
        );
        let markers: Vec<_> = self.ui.get_source_marker_ratios().iter().collect();
        let ready = self.ui.get_source_ready();
        let scrub = ScrubBar {
            position: self.ui.get_source_ratio(),
            range_in: self.ui.get_source_in_ratio(),
            range_out: self.ui.get_source_out_ratio(),
            available: ready,
            show_range: true,
            markers: &markers,
        };
        if let Some(ratio) = scrub.show(ui, bar, "source-scrub") {
            self.ui.set_focused_panel("upper".into());
            self.ui.invoke_source_seek(ratio);
        }
        self.source_transport(ui, transport, ready);
        self.source_frame_controls(ui, times, ready);
    }

    fn source_frame_controls(&self, ui: &mut Ui, times: Rect, ready: bool) {
        let size = vec2(28.0, 22.0);
        for (offset, label, icon, command, enabled) in [
            (
                -64.0,
                "Go to Source In",
                "previous-edit",
                "source.go_in",
                ready,
            ),
            (
                -34.0,
                "Go to Source Out",
                "next-edit",
                "source.go_out",
                ready,
            ),
            (
                -4.0,
                "Export Source Frame",
                "camera",
                "source.export_frame",
                self.ui.get_has_source_frame(),
            ),
        ] {
            let rect = Rect::from_center_size(times.center() + vec2(offset, 0.0), size);
            if Action::new(label)
                .icon_only(icon)
                .hint(label)
                .quiet()
                .enabled(enabled)
                .show_at(ui, &self.icons, rect)
                .clicked()
            {
                self.ui.invoke_command_invoked(command.into());
            }
        }
    }

    fn source_transport(&self, ui: &mut Ui, rect: Rect, ready: bool) {
        let playing = self.ui.get_source_playing();
        let buttons: [(f32, &str, &'static str, &str, &str); 9] = [
            (28.0, "Mark In", "mark-in", "Mark In · I", "source.mark_in"),
            (
                28.0,
                "Mark Out",
                "mark-out",
                "Mark Out · O",
                "source.mark_out",
            ),
            (
                28.0,
                "Clear In and Out",
                "fit",
                "Clear In and Out: use the full clip",
                "source.clear_marks",
            ),
            (
                28.0,
                "Step Source Back",
                "previous-frame",
                "Step Source Back · Left Arrow",
                "source.step_backward",
            ),
            (
                32.0,
                if playing {
                    "Stop Source"
                } else {
                    "Play Source"
                },
                if playing { "stop" } else { "play" },
                "Play/Stop the source with sound · Space while the Source monitor has focus",
                "source.play_pause",
            ),
            (
                28.0,
                "Step Source Forward",
                "next-frame",
                "Step Source Forward · Right Arrow",
                "source.step_forward",
            ),
            (
                28.0,
                "Insert",
                "insert",
                "Insert at the playhead · Comma. Right-click for video or audio only.",
                "source.insert",
            ),
            (
                28.0,
                "Overwrite",
                "overwrite",
                "Overwrite at the playhead · Period. Right-click for video or audio only.",
                "source.overwrite",
            ),
            (
                28.0,
                "Append",
                "append",
                "Append the marked range to the end of the sequence",
                "source.append",
            ),
        ];
        // Separate the marks, playback, and edit controls with two gaps.
        let total: f32 = buttons.iter().map(|button| button.0).sum::<f32>() + 2.0 * 8.0 + 20.0;
        let mut x = rect.center().x - total / 2.0;
        for (index, (width, label, icon, hint, command)) in buttons.into_iter().enumerate() {
            if index == 3 || index == 6 {
                x += 10.0;
            }
            let slot = Rect::from_min_size(pos2(x, rect.top() + 3.0), vec2(width, 28.0));
            x += width + 2.0;
            let play = command == "source.play_pause";
            let button = Action::new(label)
                .icon_only(icon)
                .hint(hint)
                .quiet()
                .active(play && playing)
                .enabled(ready)
                .show_at(ui, &self.icons, slot);
            if button.clicked() {
                if play {
                    self.ui.set_focused_panel("upper".into());
                }
                self.ui.invoke_command_invoked(command.into());
            }
            if ready && matches!(command, "source.insert" | "source.overwrite") {
                self.source_edit_menu(&button, label, command);
            }
        }
    }

    pub(super) fn source_edit_menu(&self, button: &egui::Response, label: &str, command: &str) {
        button.context_menu(|ui| {
            for (stream, suffix) in [("Video Only", "video"), ("Audio Only", "audio")] {
                if ui.button(format!("{label} {stream}")).clicked() {
                    self.ui
                        .invoke_command_invoked(format!("{command}_{suffix}").into());
                    ui.close();
                }
            }
        });
    }

    fn program_group(&self, ui: &mut Ui, rect: Rect) {
        let hint = if self.ui.get_clip_count() == 0 {
            "No sequence"
        } else if self.ui.get_playing() {
            if self.ui.get_playback_buffering() {
                "Buffering audio"
            } else {
                "Playing"
            }
        } else {
            "Paused"
        };
        let tabs = [Tab {
            id: "Program",
            label: format!("Program: {}", self.ui.get_sequence_name()),
            hint,
        }];
        let (clicked, body) = panel_group(
            ui,
            rect,
            &tabs,
            "Program",
            self.ui.get_focused_panel().as_str() == "program",
        );
        if clicked.is_some() {
            self.ui.set_focused_panel("program".into());
        }
        self.program_monitor(ui, body);
    }
}

#[cfg(test)]
mod tests {
    use super::{edit_layout, upper_panel};
    use egui::{Rect, pos2};

    #[test]
    #[allow(clippy::float_cmp)] // Sums of whole points are exact.
    fn editing_and_assembly_place_panels_as_designed() {
        let rect = Rect::from_min_max(pos2(0.0, 0.0), pos2(1440.0, 806.0));
        let editing = edit_layout(rect, false, 330.0);
        assert!((editing.project.width() - 374.4).abs() < 0.01);
        assert_eq!(editing.source.top(), 3.0);
        assert_eq!(editing.source.height(), 330.0);
        assert_eq!(editing.timeline.top(), 339.0);
        assert_eq!(editing.meters.right(), 1437.0);
        assert_eq!(editing.program.right(), 1437.0);
        assert!((editing.source.width() - editing.program.width()).abs() < 0.01);
        let assembly = edit_layout(rect, true, 330.0);
        assert_eq!(
            assembly.project.top(),
            3.0,
            "the Project group is full height"
        );
        assert_eq!(assembly.source.left(), assembly.project.right() + 3.0);
        // The monitors stay between 200 points and 230 short of the space.
        assert_eq!(edit_layout(rect, false, 50.0).source.height(), 200.0);
        assert_eq!(edit_layout(rect, false, 2000.0).source.height(), 576.0);
    }

    #[test]
    fn the_source_group_shows_the_open_inspector_tab() {
        assert_eq!(upper_panel(true, "Mixer"), "Mixer");
        assert_eq!(upper_panel(false, "Mixer"), "Source");
        assert_eq!(upper_panel(true, "History"), "Source");
        assert_eq!(upper_panel(true, "Timecode"), "Timecode");
    }
}
