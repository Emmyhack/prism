//! Colour mode: a screen for grading. The Clip Grid lists the sequence's
//! video clips in order with their grades; the Colour Monitor is Program
//! with comparison views and scope HUDs over the picture; the Colour
//! controls sit at the right and the timeline runs underneath.

use super::panels::{Tab, panel_group};
use super::scope_view;
use super::widgets::Action;
use super::{Studio, theme};
use crate::i18n::{en, ident, tr, tr_args, tr_with};
use crate::native_ui::toolkit::Model;
use crate::native_ui::{TimelineClipItem, selection};
use egui::{Align2, Color32, Rect, Sense, Stroke, StrokeKind, Ui, pos2, vec2};
use prism_project::VideoEffectKind;

const GAP: f32 = 3.0;
const GRID_WIDTH: f32 = 264.0;
const CONTROLS_WIDTH: f32 = 380.0;
const TOOLBAR: f32 = 30.0;
const CARD: egui::Vec2 = vec2(120.0, 104.0);

/// Scope HUD bits in the `colour_huds` property, in drawing order.
pub(super) const HUDS: [(i32, &str, i32); 4] = [
    (1, en("Waveform"), 1),
    (2, en("Parade"), 3),
    (4, en("Vectorscope"), 2),
    (8, en("Histogram"), 0),
];

/// Where Colour mode puts its panels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct ColourLayout {
    pub(super) grid: Rect,
    pub(super) monitor: Rect,
    pub(super) controls: Rect,
    pub(super) timeline: Rect,
}

/// The layout in `rect`: the timeline takes the bottom third (190 to 300
/// points), the rest is Clip Grid, monitor and controls side by side.
pub(super) fn colour_layout(rect: Rect) -> ColourLayout {
    let timeline_h = (rect.height() * 0.32).clamp(190.0, 300.0);
    let top_h = rect.height() - timeline_h - GAP * 3.0;
    let at =
        |x: f32, y: f32, w: f32, h: f32| Rect::from_min_size(rect.min + vec2(x, y), vec2(w, h));
    let monitor_x = GAP * 2.0 + GRID_WIDTH;
    let monitor_w = rect.width() - monitor_x - CONTROLS_WIDTH - GAP * 2.0;
    ColourLayout {
        grid: at(GAP, GAP, GRID_WIDTH, top_h),
        monitor: at(monitor_x, GAP, monitor_w, top_h),
        controls: at(
            rect.width() - CONTROLS_WIDTH - GAP,
            GAP,
            CONTROLS_WIDTH,
            top_h,
        ),
        timeline: at(GAP, top_h + GAP * 2.0, rect.width() - GAP * 2.0, timeline_h),
    }
}

/// Whether an effect changes colour, for the Clip Grid's grade summary.
const fn is_grade(kind: &VideoEffectKind) -> bool {
    matches!(
        kind,
        VideoEffectKind::BasicColor { .. }
            | VideoEffectKind::BlackAndWhite
            | VideoEffectKind::Vignette { .. }
            | VideoEffectKind::ShapedVignette { .. }
            | VideoEffectKind::HueSaturation { .. }
            | VideoEffectKind::HslSecondary { .. }
            | VideoEffectKind::ColourMatch { .. }
            | VideoEffectKind::ColorWheels { .. }
            | VideoEffectKind::Curves { .. }
            | VideoEffectKind::Tone { .. }
            | VideoEffectKind::Lut { .. }
            | VideoEffectKind::Tint { .. }
            | VideoEffectKind::Gamma { .. }
            | VideoEffectKind::Vibrance { .. }
    )
}

/// One Clip Grid card.
struct GridClip {
    index: i32,
    item: TimelineClipItem,
    track: String,
    grade: Vec<&'static str>,
}

impl Studio {
    /// Colour mode's screen.
    pub(super) fn colour_mode(&self, ui: &mut Ui) {
        if self.colour_maximized(ui) {
            return;
        }
        let layout = colour_layout(ui.max_rect());
        self.probe.borrow_mut().program = Some(layout.monitor);
        self.clip_grid_group(ui, layout.grid);
        self.colour_monitor_group(ui, layout.monitor);
        self.colour_controls_group(ui, layout.controls);
        self.timeline_group(ui, layout.timeline);
    }

    /// Draws only Colour's maximized group across the workspace (#654).
    /// Returns whether a group is maximized.
    fn colour_maximized(&self, ui: &mut Ui) -> bool {
        let full = ui.max_rect().shrink(GAP);
        match crate::native_ui::panel_focus::maximized_in(&self.ui, "COLOUR").as_str() {
            "clip_grid" => self.clip_grid_group(ui, full),
            "program" => {
                self.probe.borrow_mut().program = Some(full);
                self.colour_monitor_group(ui, full);
            }
            "colour_controls" => self.colour_controls_group(ui, full),
            "timeline" => self.timeline_group(ui, full),
            _ => return false,
        }
        #[cfg(test)]
        {
            self.probe.borrow_mut().maximized = Some(full);
        }
        true
    }

    /// The Colour controls' group; its tab focuses it.
    fn colour_controls_group(&self, ui: &mut Ui, rect: Rect) {
        let tabs = [Tab {
            id: ident("Colour"),
            label: tr("Colour").into_owned(),
            hint: en("Grade the selected clip"),
        }];
        let (clicked, body) = panel_group(
            ui,
            rect,
            &tabs,
            "Colour",
            self.ui.get_focused_panel().as_str() == "colour_controls",
        );
        if clicked.is_some() {
            self.ui.set_focused_panel("colour_controls".into());
        }
        self.colour_panel(ui, body);
    }

    /// The sequence's video clips in time order, then by track.
    fn grid_clips(&self) -> Vec<GridClip> {
        let project = self.runtime.project.borrow();
        let tracks: Vec<_> = self.ui.get_tracks().iter().collect();
        let mut clips: Vec<GridClip> = (0..)
            .zip(self.ui.get_timeline_clips().iter())
            .filter(|(_, item)| !item.audio)
            .map(|(index, item)| {
                let grade = project
                    .as_ref()
                    .and_then(|project| {
                        let clip = selection::clip_at(project, index)?;
                        Some(
                            project
                                .clip_effects(clip.clip_id)
                                .iter()
                                .filter(|effect| effect.enabled && is_grade(&effect.kind))
                                .map(|effect| effect.kind.name())
                                .collect(),
                        )
                    })
                    .unwrap_or_default();
                // Clip rows count tracks in model order, as `tracks` does.
                let track = usize::try_from(item.row)
                    .ok()
                    .and_then(|row| tracks.get(row))
                    .map_or_else(String::new, |track| track.name.to_string());
                GridClip {
                    index,
                    item,
                    track,
                    grade,
                }
            })
            .collect();
        clips.sort_by(|a, b| {
            a.item
                .start_ratio
                .total_cmp(&b.item.start_ratio)
                .then(a.item.row.cmp(&b.item.row))
        });
        clips
    }

    fn clip_grid_group(&self, ui: &mut Ui, rect: Rect) {
        let clips = self.grid_clips();
        let tabs = [Tab {
            id: ident("Clip Grid"),
            label: tr_with("Clip Grid ({})", &clips.len().to_string()),
            hint: en("The sequence's video clips in order"),
        }];
        let (clicked, body) = panel_group(
            ui,
            rect,
            &tabs,
            "Clip Grid",
            self.ui.get_focused_panel().as_str() == "clip_grid",
        );
        if clicked.is_some() {
            self.ui.set_focused_panel("clip_grid".into());
        }
        if clips.is_empty() {
            ui.painter().text(
                body.center(),
                Align2::CENTER_CENTER,
                tr("No video clips in the sequence"),
                theme::font(11.0),
                theme::text_faint(),
            );
            return;
        }
        let playhead = self.ui.get_playhead_ratio();
        let cards: Vec<_> = self.ui.get_media_cards().iter().collect();
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(body.shrink(6.0)));
        egui::ScrollArea::vertical()
            .id_salt("clip-grid")
            .auto_shrink(false)
            .show(&mut child, |ui| {
                ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
                ui.horizontal_wrapped(|ui| {
                    for clip in &clips {
                        let thumbnail = cards
                            .iter()
                            .find(|card| {
                                card.source_path == clip.item.source_path && card.has_frame
                            })
                            .map(|card| card.frame.clone());
                        let item = &clip.item;
                        let current = playhead >= item.start_ratio
                            && playhead < item.start_ratio + item.width_ratio;
                        if self.grid_card(ui, clip, thumbnail.as_ref(), current) {
                            self.ui.invoke_clip_selected(clip.index);
                            self.ui
                                .invoke_seek(item.start_ratio + item.width_ratio / 2.0);
                        }
                    }
                });
            });
    }

    /// Draws a card; true when clicked.
    fn grid_card(
        &self,
        ui: &mut Ui,
        clip: &GridClip,
        thumbnail: Option<&crate::native_ui::toolkit::Image>,
        current: bool,
    ) -> bool {
        let (rect, response) = ui.allocate_exact_size(CARD, Sense::click());
        super::widgets::describe_row(&response, clip.item.selected, &clip.item.name);
        let painter = ui.painter();
        let fill = if clip.item.selected {
            theme::SELECTED
        } else if response.hovered() {
            theme::HOVER
        } else {
            theme::RAISED
        };
        painter.rect_filled(rect, 3.0, fill);
        let picture = Rect::from_min_size(rect.min + vec2(4.0, 4.0), vec2(CARD.x - 8.0, 63.0));
        painter.rect_filled(picture, 0.0, theme::WELL);
        if !thumbnail.is_some_and(|image| self.textures.contain(ui, image, picture)) {
            painter.text(
                picture.center(),
                Align2::CENTER_CENTER,
                tr("No preview"),
                theme::font(9.0),
                theme::text_faint(),
            );
        }
        let painter = ui.painter().with_clip_rect(rect.shrink(2.0));
        painter.text(
            pos2(rect.left() + 5.0, picture.bottom() + 4.0),
            Align2::LEFT_TOP,
            clip.item.name.as_str(),
            theme::font(10.0),
            theme::TEXT,
        );
        let graded = !clip.grade.is_empty();
        let detail = if graded {
            let count = clip.grade.len();
            if count == 1 {
                tr_with("{} · 1 colour effect", &clip.track)
            } else {
                tr_args("{} · {} colour effects", &[&clip.track, &count.to_string()])
            }
        } else {
            tr_with("{} · no grade", &clip.track)
        };
        painter.text(
            pos2(rect.left() + 5.0, picture.bottom() + 19.0),
            Align2::LEFT_TOP,
            detail,
            theme::font(9.0),
            if graded {
                theme::ACCENT_TEXT
            } else {
                theme::text_faint()
            },
        );
        if current {
            ui.painter().rect_stroke(
                rect,
                3.0,
                Stroke::new(1.5, theme::ACCENT),
                StrokeKind::Inside,
            );
        }
        let hint = if graded {
            let grade: Vec<_> = clip.grade.iter().map(|name| tr(name)).collect();
            tr_args(
                "{} on {}: {}",
                &[&clip.item.name, &clip.track, &grade.join(", ")],
            )
        } else {
            tr_args(
                "{} on {}: no colour effects",
                &[&clip.item.name, &clip.track],
            )
        };
        response.on_hover_text(hint).clicked()
    }

    fn colour_monitor_group(&self, ui: &mut Ui, rect: Rect) {
        let tabs = [Tab {
            id: ident("Colour Monitor"),
            label: tr_with("Colour Monitor: {}", &self.ui.get_sequence_name()),
            hint: en("Program, with comparison views and scope HUDs"),
        }];
        let (clicked, body) = panel_group(
            ui,
            rect,
            &tabs,
            "Colour Monitor",
            self.ui.get_focused_panel().as_str() == "program",
        );
        if clicked.is_some() {
            self.ui.set_focused_panel("program".into());
        }
        let toolbar = Rect::from_min_size(body.min, vec2(body.width(), TOOLBAR));
        self.colour_toolbar(ui, toolbar);
        let monitor = Rect::from_min_max(pos2(body.left(), toolbar.bottom()), body.max);
        let well = self.program_monitor(ui, monitor);
        self.scope_huds(ui, well);
    }

    /// Compare (off, side by side, split) and the scope HUD toggles.
    fn colour_toolbar(&self, ui: &mut Ui, rect: Rect) {
        let x = std::cell::Cell::new(rect.left() + 4.0);
        let button =
            |ui: &mut Ui, label: &str, hint: &str, width: f32, active: bool, enabled: bool| {
                let slot = Rect::from_min_size(pos2(x.get(), rect.top() + 3.0), vec2(width, 24.0));
                x.set(x.get() + width + 2.0);
                Action::new(label)
                    .hint(hint)
                    .quiet()
                    .active(active)
                    .enabled(enabled)
                    .show_at(ui, &self.icons, slot)
                    .clicked()
            };
        let mode = Self::comparison_mode(ui);
        let can = self.reference_frame(ui).is_some() || self.can_capture_reference();
        for (value, label, hint, width) in [
            (0, en("Single"), en("Show only the Program picture"), 56.0),
            (
                1,
                en("Side by Side"),
                en("The held reference beside Program"),
                90.0,
            ),
            (
                2,
                en("Split"),
                en("Wipe between the held reference and Program; drag the divider"),
                46.0,
            ),
        ] {
            if button(ui, label, hint, width, mode == value, value == 0 || can) {
                self.choose_comparison(ui, value);
            }
        }
        if button(
            ui,
            &tr("Hold Frame"),
            &tr("Hold the current Program frame as the reference"),
            84.0,
            false,
            self.can_capture_reference(),
        ) {
            self.capture_reference(ui);
        }
        x.set(x.get() + 12.0);
        let huds = self.ui.get_colour_huds();
        for (bit, label, _) in HUDS {
            let on = huds & bit != 0;
            if button(
                ui,
                label,
                &tr_with("Show the {} over the picture", &tr(label)),
                82.0,
                on,
                true,
            ) {
                self.ui.set_colour_huds(huds ^ bit);
            }
        }
    }

    /// The chosen scopes as translucent HUDs along the bottom of the picture.
    fn scope_huds(&self, ui: &Ui, well: Rect) {
        let huds = self.ui.get_colour_huds();
        let shown: Vec<_> = HUDS.iter().filter(|(bit, _, _)| huds & bit != 0).collect();
        if shown.is_empty() || well.width() < 120.0 {
            return;
        }
        let Some(measured) = self.program_scopes(ui.ctx()) else {
            return;
        };
        let height = (well.height() * 0.36).clamp(70.0, 150.0);
        #[allow(clippy::cast_precision_loss)]
        let width = ((well.width() - 8.0) / shown.len() as f32 - 6.0).min(240.0);
        let units = self.ui.get_scope_units();
        let mut left = well.left() + 6.0;
        for (_, name, mode) in shown {
            let hud = Rect::from_min_size(
                pos2(left, well.bottom() - height - 6.0),
                vec2(width, height),
            );
            left += width + 6.0;
            let painter = ui.painter();
            painter.rect_filled(hud, 3.0, Color32::from_black_alpha(0x90));
            let plot = Rect::from_min_max(hud.min + vec2(4.0, 14.0), hud.max - vec2(4.0, 4.0));
            scope_view::draw(
                painter,
                plot,
                *mode,
                &measured,
                units,
                false,
                Color32::TRANSPARENT,
            );
            painter.text(
                hud.min + vec2(5.0, 2.0),
                Align2::LEFT_TOP,
                *name,
                theme::font(9.0),
                theme::text_dim(),
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{CONTROLS_WIDTH, GRID_WIDTH, colour_layout};
    use egui::{Rect, pos2};

    #[test]
    fn colour_mode_places_grid_monitor_controls_and_timeline() {
        let layout = colour_layout(Rect::from_min_max(pos2(0.0, 0.0), pos2(1440.0, 800.0)));
        assert!((layout.grid.width() - GRID_WIDTH).abs() < 0.01);
        assert!((layout.controls.width() - CONTROLS_WIDTH).abs() < 0.01);
        assert!(layout.grid.right() < layout.monitor.left());
        assert!(layout.monitor.right() < layout.controls.left());
        assert!((layout.controls.right() - 1437.0).abs() < 0.01);
        assert!(layout.timeline.top() > layout.monitor.bottom());
        assert!((layout.timeline.height() - 256.0).abs() < 0.01);
    }
}
