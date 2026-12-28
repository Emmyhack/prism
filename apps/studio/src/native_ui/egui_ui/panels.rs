//! Docked panel groups (tabs across the top, the front panel below, a violet
//! outline on the focused group) and the monitors' scrub bar, `PanelTab` and `SourceRangeBar`.

use super::theme;
use super::widgets::{set_context_help, text_elided};
use crate::i18n::tr;
use egui::{Color32, Rect, Sense, Stroke, StrokeKind, Ui, pos2, vec2};

/// A tab being dragged (#662, #666): its panel and label.
#[derive(Clone, Debug)]
pub(super) struct TabDrag {
    pub(super) id: String,
    pub(super) label: String,
}

/// Where a dragged tab was let go: on another group, or along its own
/// group's tabs; for that group to act on after drawing.
#[derive(Clone, Debug)]
struct TabDrop {
    id: String,
    label: String,
    group: Rect,
    before: Option<String>,
}

/// A tab dropped on the group drawn in `group` this frame: the panel,
/// its label, and the tab it was let go before (`None` for the end).
pub(super) struct Dropped {
    pub(super) id: String,
    pub(super) label: String,
    pub(super) before: Option<String>,
}

/// The tab dropped on the group drawn in `group` this frame, if any.
pub(super) fn take_drop(ctx: &egui::Context, group: Rect) -> Option<Dropped> {
    let key = egui::Id::new("prism-tab-drop");
    let dropped = ctx.data(|data| data.get_temp::<TabDrop>(key))?;
    if dropped.group != group {
        return None;
    }
    ctx.data_mut(|data| data.remove::<TabDrop>(key));
    Some(Dropped {
        id: dropped.id,
        label: dropped.label,
        before: dropped.before,
    })
}

/// Where along a strip of `placed` tabs (the anchor first) a tab dragged
/// to `x` lands: before the first other tab whose middle is past `x`, or
/// at the end; with the x of the bar that shows it.
fn insertion(placed: &[(&str, Rect)], dragged: &str, x: f32) -> (Option<String>, f32) {
    placed
        .iter()
        .skip(1)
        .find(|(id, rect)| *id != dragged && rect.center().x > x)
        .map_or_else(
            || (None, placed.last().map_or(x, |(_, rect)| rect.right())),
            |(id, rect)| (Some((*id).to_owned()), rect.left()),
        )
}

/// While a tab is dragged: over another group, a violet outline; over a
/// tab strip, a violet bar where it would land. On release, the drop for
/// [`take_drop`].
fn drop_target(ui: &Ui, rect: Rect, strip: Rect, tabs: &[Tab<'_>], placed: &[(&str, Rect)]) {
    let Some(dragged) = egui::DragAndDrop::payload::<TabDrag>(ui.ctx()) else {
        return;
    };
    let Some(pointer) = ui.ctx().pointer_latest_pos() else {
        return;
    };
    let own = tabs.iter().any(|tab| tab.id == dragged.id);
    let on_strip = strip.contains(pointer);
    if !rect.contains(pointer) || (own && !on_strip) {
        return;
    }
    if !own {
        ui.painter().rect_stroke(
            rect.shrink(1.0),
            3.0,
            Stroke::new(2.0, theme::ACCENT),
            StrokeKind::Inside,
        );
    }
    let before = if on_strip {
        let (before, x) = insertion(placed, &dragged.id, pointer.x);
        ui.painter().vline(
            x,
            strip.y_range().shrink(4.0),
            Stroke::new(2.0, theme::ACCENT),
        );
        before
    } else {
        None
    };
    if ui.input(|input| input.pointer.any_released()) {
        ui.ctx().data_mut(|data| {
            data.insert_temp(
                egui::Id::new("prism-tab-drop"),
                TabDrop {
                    id: dragged.id.clone(),
                    label: dragged.label.clone(),
                    group: rect,
                    before,
                },
            );
        });
    }
}

/// Height of a group's tab strip.
pub(super) const TAB_STRIP: f32 = 30.0;

/// One tab: its id, the label shown and its hover hint.
pub(super) struct Tab<'a> {
    pub(super) id: &'a str,
    pub(super) label: String,
    pub(super) hint: &'a str,
}

/// Which of tabs `widths` wide are drawn in `room`: all, except that when
/// the front tab (`active`) would fall past the end, the earliest tabs
/// after the first (the group's anchor) give way until it fits. Without
/// this, a panel brought forward at the end of a crowded group (the Media
/// Browser, Graphics, or a panel moved in, #662) was not drawn.
fn shown_tabs(widths: &[f32], active: Option<usize>, room: f32) -> Vec<bool> {
    let mut shown = vec![true; widths.len()];
    let Some(active) = active else {
        return shown;
    };
    let end = |shown: &[bool]| -> f32 {
        widths
            .iter()
            .zip(shown)
            .take(active + 1)
            .filter(|(_, shown)| **shown)
            .map(|(width, _)| width)
            .sum()
    };
    let mut next = 1;
    while next < active && end(&shown) > room {
        shown[next] = false;
        next += 1;
    }
    shown
}

/// Draws a panel group in `rect` with `tabs`, `current` in front. Returns the
/// id of a tab clicked this frame and the body below the tabs.
pub(super) fn panel_group(
    ui: &mut Ui,
    rect: Rect,
    tabs: &[Tab<'_>],
    current: &str,
    focused: bool,
) -> (Option<String>, Rect) {
    let painter = ui.painter().clone();
    painter.rect_filled(rect, 3.0, theme::PANEL);
    let strip = Rect::from_min_size(rect.min, vec2(rect.width(), TAB_STRIP));
    painter.rect_filled(
        strip,
        egui::CornerRadius {
            nw: 3,
            ne: 3,
            sw: 0,
            se: 0,
        },
        theme::HEADER,
    );
    painter.hline(
        strip.x_range(),
        strip.bottom() - 0.5,
        Stroke::new(1.0, theme::divider()),
    );
    let mut clicked = None;
    let mut x = strip.left() + 4.0;
    // Tabs keep their natural width up to 150 points; behind tabs shrink to
    // 58 points when the group is too narrow for all of them.
    let natural: Vec<f32> = tabs
        .iter()
        .map(|tab| {
            let width = painter
                .layout_no_wrap(tab.label.clone(), theme::bold(12.0), Color32::WHITE)
                .size()
                .x;
            (width + 20.0).min(150.0)
        })
        .collect();
    let total: f32 = natural.iter().sum();
    let room = strip.width() - 8.0;
    let widths: Vec<f32> = tabs
        .iter()
        .zip(&natural)
        .map(|(tab, natural)| {
            if total > room && tab.id != current {
                natural.min(58.0)
            } else {
                *natural
            }
        })
        .collect();
    let shown = shown_tabs(&widths, tabs.iter().position(|tab| tab.id == current), room);
    let mut placed: Vec<(&str, Rect)> = Vec::with_capacity(tabs.len());
    for ((tab, width), shown) in tabs.iter().zip(widths).zip(shown) {
        if !shown {
            continue;
        }
        let active = tab.id == current;
        let tab_rect = Rect::from_min_size(pos2(x, strip.top()), vec2(width, TAB_STRIP));
        x += width;
        // Tabs that do not fit are clipped, and cannot be clicked.
        if tab_rect.left() >= strip.right() {
            continue;
        }
        let tab_rect = tab_rect.intersect(strip);
        placed.push((tab.id, tab_rect));
        if draw_tab(
            ui,
            &painter.with_clip_rect(strip),
            tab,
            tab_rect,
            active,
            focused,
        ) {
            clicked = Some(tab.id.to_owned());
        }
    }
    if focused {
        painter.rect_stroke(
            rect,
            3.0,
            Stroke::new(1.0, theme::ACCENT),
            StrokeKind::Inside,
        );
    }
    drop_target(ui, rect, strip, tabs, &placed);
    let body = Rect::from_min_max(pos2(rect.left(), strip.bottom()), rect.max);
    (clicked, body)
}

/// Starts a tab's drag, and while it lasts draws its name at the pointer.
fn drag_tab(ui: &Ui, response: &egui::Response, tab: &Tab<'_>) {
    if response.drag_started() {
        egui::DragAndDrop::set_payload(
            ui.ctx(),
            TabDrag {
                id: tab.id.to_owned(),
                label: tab.label.clone(),
            },
        );
    }
    if !response.dragged() {
        return;
    }
    let Some(at) = ui.ctx().pointer_latest_pos() else {
        return;
    };
    let painter = ui.ctx().layer_painter(egui::LayerId::new(
        egui::Order::Tooltip,
        egui::Id::new("prism-tab-ghost"),
    ));
    let galley = painter.layout_no_wrap(tab.label.clone(), theme::bold(12.0), theme::TEXT_STRONG);
    let ghost = Rect::from_min_size(at + vec2(12.0, 8.0), galley.size() + vec2(20.0, 10.0));
    painter.rect_filled(ghost, 3.0, theme::HEADER);
    painter.rect_stroke(
        ghost,
        3.0,
        Stroke::new(1.0, theme::ACCENT),
        StrokeKind::Inside,
    );
    painter.galley(ghost.min + vec2(10.0, 5.0), galley, theme::TEXT_STRONG);
}

/// One tab of a group, centred or elided to fit; true when clicked.
pub(super) fn draw_tab(
    ui: &mut Ui,
    painter: &egui::Painter,
    tab: &Tab<'_>,
    tab_rect: Rect,
    active: bool,
    focused: bool,
) -> bool {
    let width = tab_rect.width();
    // Movable panels' tabs drag to the other group (#662).
    let movable = crate::native_ui::panel_groups::movable(tab.id);
    let response = ui.interact(
        tab_rect,
        ui.id().with(("tab", tab.id, tab_rect.min.x.to_bits())),
        if movable {
            Sense::click_and_drag()
        } else {
            Sense::click()
        },
    );
    if movable {
        drag_tab(ui, &response, tab);
    }
    // Screen readers name each tab and say which is in front.
    response.widget_info(|| {
        egui::WidgetInfo::selected(egui::WidgetType::SelectableLabel, true, active, &tab.label)
    });
    if crate::native_ui::floating_panels::floatable(tab.id) {
        response.context_menu(|ui| {
            if ui.button(tr("Undock Panel")).clicked() {
                super::floating::request_undock(ui.ctx(), tab.id);
                ui.close();
            }
        });
    }
    let colour = if active {
        if focused {
            theme::ACCENT_TEXT
        } else {
            theme::TEXT_STRONG
        }
    } else if response.hovered() {
        theme::TEXT
    } else {
        theme::text_dim()
    };
    let font = if active {
        theme::bold(12.0)
    } else {
        theme::font(12.0)
    };
    let galley = painter.layout_no_wrap(tab.label.clone(), font.clone(), colour);
    if galley.size().x <= width - 20.0 {
        painter.galley(
            pos2(
                tab_rect.center().x - galley.size().x / 2.0,
                tab_rect.center().y - galley.size().y / 2.0,
            ),
            galley,
            colour,
        );
    } else {
        text_elided(
            painter,
            tab_rect.left() + 10.0,
            tab_rect.center().y,
            &tab.label,
            font,
            colour,
            width - 20.0,
        );
    }
    response.widget_info(|| {
        egui::WidgetInfo::selected(
            egui::WidgetType::SelectableLabel,
            true,
            active,
            tab.label.as_str(),
        )
    });
    if response.hovered() && !tab.hint.is_empty() {
        set_context_help(ui.ctx(), tab.hint);
    }
    let response = if tab.hint.is_empty() {
        response
    } else {
        response.on_hover_text(crate::i18n::tr(tab.hint))
    };
    response.clicked()
}

/// The scrub bar under a monitor (16 points): the In/Out range shaded, clip
/// markers, and a violet playhead. Returns the ratio clicked or dragged to.
pub(super) struct ScrubBar<'a> {
    pub(super) position: f32,
    pub(super) range_in: f32,
    pub(super) range_out: f32,
    pub(super) available: bool,
    pub(super) show_range: bool,
    pub(super) markers: &'a [crate::native_ui::MarkerFlag],
}

impl ScrubBar<'_> {
    pub(super) fn show(&self, ui: &mut Ui, rect: Rect, id: &str) -> Option<f32> {
        let sense = if self.available {
            Sense::click_and_drag()
        } else {
            Sense::hover()
        };
        let response = ui.interact(rect, ui.id().with(id), sense);
        let enabled = self.available;
        let position = f64::from(self.position);
        let label = crate::i18n::tr(if id.contains("program") {
            "Program position"
        } else {
            "Source position"
        })
        .into_owned();
        response.widget_info(|| egui::WidgetInfo::slider(enabled, position, &label));
        let painter = ui.painter();
        painter.rect_filled(rect, 0.0, theme::PANEL);
        painter.rect_filled(
            Rect::from_min_size(rect.min + vec2(0.0, 7.0), vec2(rect.width(), 2.0)),
            0.0,
            theme::RAISED,
        );
        let at = |ratio: f32| rect.left() + rect.width() * ratio;
        for marker in self.markers {
            if marker.range > 0.0 {
                painter.line_segment(
                    [
                        pos2(at(marker.at), rect.top() + 8.0),
                        pos2(at((marker.at + marker.range).min(1.0)), rect.top() + 8.0),
                    ],
                    Stroke::new(2.0, theme::color(marker.color)),
                );
            }
            painter.rect_filled(
                Rect::from_min_size(pos2(at(marker.at) - 3.0, rect.top() + 4.0), vec2(6.0, 8.0)),
                1.0,
                theme::color(marker.color),
            );
        }
        if self.show_range && self.available {
            let width = rect.width() * (self.range_out - self.range_in).max(0.0);
            painter.rect_filled(
                Rect::from_min_size(pos2(at(self.range_in), rect.top() + 3.0), vec2(width, 10.0)),
                0.0,
                Color32::from_white_alpha(0x26),
            );
            for edge in [
                at(self.range_in).min(rect.right() - 1.0),
                (at(self.range_out) - 1.0).max(rect.left()),
            ] {
                painter.rect_filled(
                    Rect::from_min_size(pos2(edge, rect.top() + 2.0), vec2(1.0, 12.0)),
                    0.0,
                    theme::text_dim(),
                );
            }
        }
        if self.available {
            let x = at(self.position).clamp(rect.left(), rect.right() - 2.0);
            painter.rect_filled(
                Rect::from_min_size(pos2(x, rect.top()), vec2(2.0, rect.height())),
                0.0,
                theme::ACCENT,
            );
            painter.rect_filled(
                Rect::from_min_size(pos2(x - 4.0, rect.top()), vec2(10.0, 5.0)),
                1.0,
                theme::ACCENT,
            );
        }
        if response.clicked() || response.dragged() {
            let pos = response.interact_pointer_pos()?;
            return Some(((pos.x - rect.left()) / rect.width()).clamp(0.0, 1.0));
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::shown_tabs;

    #[test]
    fn the_front_tab_is_always_drawn() {
        // Fits: everything shows.
        assert_eq!(shown_tabs(&[50.0, 50.0, 50.0], Some(2), 200.0), [true; 3]);
        // The front tab at the end of a crowded strip pushes out the
        // earliest tabs after the anchor, never the anchor.
        assert_eq!(
            shown_tabs(&[80.0, 58.0, 58.0, 58.0, 120.0], Some(4), 280.0),
            [true, false, false, true, true]
        );
        assert_eq!(shown_tabs(&[80.0, 58.0, 58.0], None, 100.0), [true; 3]);
    }
}
