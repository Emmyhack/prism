//! The Tools strip and the Audio Meters panel either side of the Timeline,
//!.

use super::meters::vertical_meter;
use super::widgets::Action;
use super::{Studio, theme};
use egui::{Align2, Color32, Rect, Sense, Ui, pos2, vec2};

/// Tool id, label, icon, and hints for the standard and Prism layouts.
const TOOLS: [(&str, &str, &str, &str, &str); 13] = [
    (
        "V",
        "Selection Tool",
        "selection",
        "Selection Tool · V: click a clip, or drag a box from empty space to select several",
        "",
    ),
    (
        "A",
        "Track Select Forward Tool",
        "track-select",
        "Track Select Forward Tool · A: select a clip and everything after it on every track, then drag to move them",
        "",
    ),
    (
        "T",
        "Trim Tool",
        "trim",
        "Trim Tool: drag the nearest edge",
        "Trim Tool · T: drag the nearest edge",
    ),
    (
        "B",
        "Ripple Edit Tool",
        "ripple",
        "Ripple Edit Tool · B: drag an edit to trim and shift everything after it",
        "",
    ),
    (
        "R",
        "Rolling Edit Tool",
        "rolling",
        "Rolling Edit Tool · N",
        "Rolling Edit Tool · R",
    ),
    (
        "X",
        "Rate Stretch Tool",
        "rate-stretch",
        "Rate Stretch Tool · R: drag a clip's start or end to change its speed so the same footage fills the new length",
        "Rate Stretch Tool: drag a clip's start or end to change its speed so the same footage fills the new length",
    ),
    ("C", "Razor Tool", "razor", "Razor Tool · C", ""),
    ("Y", "Slip Tool", "slip", "Slip Tool · Y", ""),
    ("U", "Slide Tool", "slide", "Slide Tool · U", ""),
    (
        "H",
        "Hand Tool",
        "hand",
        "Hand Tool · H: drag the timeline to pan it",
        "",
    ),
    (
        "P",
        "Pen Tool",
        "pen",
        "Pen Tool · draw an editable path mask on the selected clip in Program",
        "",
    ),
    (
        "Text",
        "Text Tool",
        "text",
        "Text Tool · add a title at the playhead",
        "",
    ),
    (
        "Z",
        "Zoom Tool",
        "zoom-in",
        "Zoom Tool · click a timeline clip or empty lane to zoom in at that point",
        "",
    ),
];

/// dB labels beside the meters and where they sit, 0 to 1.
const SCALE: [i16; 11] = [0, -6, -12, -18, -24, -30, -36, -42, -48, -54, -60];

impl Studio {
    pub(super) fn tools_strip(&self, ui: &mut Ui, rect: Rect) {
        ui.painter().rect_filled(rect, 3.0, theme::PANEL);
        let standard = self.ui.get_keyboard_preset().as_str() == "Premiere";
        let active = self.ui.get_active_tool();
        #[allow(clippy::cast_precision_loss)]
        for (index, (id, label, icon, hint, prism_hint)) in TOOLS.into_iter().enumerate() {
            let slot = Rect::from_min_size(
                pos2(rect.left() + 3.0, rect.top() + 6.0 + index as f32 * 27.0),
                vec2(26.0, 26.0),
            );
            let hint = if standard || prism_hint.is_empty() {
                hint
            } else {
                prism_hint
            };
            if Action::new(label)
                .icon_only(icon)
                .hint(hint)
                .quiet()
                .active(active.as_str() == id)
                .show_at(ui, &self.icons, slot)
                .clicked()
            {
                if id == "Text" {
                    self.ui.set_focused_panel("program".into());
                    self.ui.invoke_command_invoked("timeline.add_title".into());
                } else {
                    self.ui.set_active_tool(id.into());
                }
                if id == "P" {
                    self.ui.set_focused_panel("program".into());
                }
            }
        }
    }

    /// Master stereo levels in dBFS. Click a clip light to reset its channel.
    pub(super) fn audio_meters(&self, ui: &mut Ui, rect: Rect) {
        let painter = ui.painter().clone();
        painter.rect_filled(rect, 3.0, theme::PANEL);
        let response = ui
            .interact(rect, ui.id().with("audio-meters"), Sense::click())
            .on_hover_text(
                "Left and right levels of the mix. Click to open the Audio Track Mixer.",
            );
        super::widgets::describe(&response, egui::WidgetType::Button, "Audio meters");
        let clipped = self.ui.master_clipped_channels();
        let height = rect.height() - 44.0;
        let left = Rect::from_min_size(rect.min + vec2(6.0, 20.0), vec2(7.0, height));
        let right = Rect::from_min_size(rect.min + vec2(15.0, 20.0), vec2(7.0, height));
        vertical_meter(
            &painter,
            left,
            self.ui.get_master_level_left(),
            self.ui.get_master_hold_left(),
            clipped[0],
        );
        vertical_meter(
            &painter,
            right,
            self.ui.get_master_level_right(),
            self.ui.get_master_hold_right(),
            clipped[1],
        );
        for (label, x) in [("L", left.center().x), ("R", right.center().x)] {
            painter.text(
                pos2(x, rect.bottom() - 34.0),
                Align2::CENTER_TOP,
                label,
                theme::font(8.0),
                theme::text_faint(),
            );
        }
        self.meter_clip_lights(ui, rect, clipped);
        for (index, db) in SCALE.into_iter().enumerate() {
            if height > 160.0 || index % 2 == 0 {
                let at = crate::native_ui::mixer::meter_db_position(f32::from(db));
                painter.text(
                    pos2(rect.left() + 23.0, left.top() + height * (1.0 - at)),
                    Align2::LEFT_CENTER,
                    db.to_string(),
                    theme::font(9.0),
                    theme::text_dim(),
                );
            }
        }
        painter.text(
            pos2(rect.center().x, rect.bottom() - 12.0),
            Align2::CENTER_CENTER,
            "dBFS",
            theme::font(9.0),
            theme::text_dim(),
        );
        if response.clicked() {
            self.ui.set_active_workspace("EDIT".into());
            self.ui.set_inspector_tab("Mixer".into());
            self.ui.set_inspector_open(true);
        }
    }

    fn meter_clip_lights(&self, ui: &Ui, rect: Rect, mut clipped: [bool; 2]) {
        for (channel, (label, x)) in [("Left", 6.0), ("Right", 15.0)].into_iter().enumerate() {
            let lamp = Rect::from_min_size(rect.min + vec2(x, 10.0), vec2(7.0, 6.0));
            #[cfg(test)]
            {
                self.probe.borrow_mut().master_clip_lamps[channel] = Some(lamp);
            }
            let response = ui
                .interact(
                    lamp.expand2(vec2(1.0, 4.0)),
                    ui.id().with(("meter-clip", channel)),
                    Sense::click(),
                )
                .on_hover_text(format!("{label} clipping indicator · Click to reset"));
            super::widgets::describe(
                &response,
                egui::WidgetType::Button,
                if channel == 0 {
                    "Left clipping indicator"
                } else {
                    "Right clipping indicator"
                },
            );
            ui.painter().rect_filled(
                lamp,
                0.0,
                if clipped[channel] {
                    Color32::from_rgb(0xff, 0x6b, 0x5a)
                } else {
                    theme::SUNKEN
                },
            );
            if response.clicked() {
                clipped[channel] = false;
                self.ui.set_master_clipped_channels(clipped);
            }
        }
    }
}
