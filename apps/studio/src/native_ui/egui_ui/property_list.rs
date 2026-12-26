//! Property-list controls for Effect Controls, in Studio's style:
//! twirl-down sections with an fx badge and reset, indented label/value
//! rows, violet value fields that apply on Return or when they lose focus
//! after an edit, frame-nudge buttons, group labels and small notes.

use super::icons::Icons;
use super::theme;
use super::widgets::Action;
use egui::{Align2, Color32, CornerRadius, Rect, Sense, Stroke, StrokeKind, Ui, pos2, vec2};

/// Row height of a property and the indent under a section header.
pub(super) const ROW: f32 = 26.0;
pub(super) const INDENT: f32 = 38.0;
const LABEL: f32 = 100.0;

/// Where a section's open state lives: in egui's memory (`Local`, opening
/// by default or not) or in a Studio property.
pub(super) enum Open<'a> {
    Local(bool),
    Bound(bool, &'a dyn Fn(bool)),
}

/// A twirl-down section header; returns (open, reset clicked).
#[allow(clippy::fn_params_excessive_bools)]
pub(super) fn section(
    ui: &mut Ui,
    icons: &Icons,
    title: &str,
    open: &Open<'_>,
    badge: bool,
    reset: Option<bool>,
) -> (bool, bool) {
    let id = ui.id().with(("section", title));
    let title = &*crate::i18n::tr(title);
    let is_open = match open {
        Open::Local(default) => ui
            .ctx()
            .data(|data| data.get_temp::<bool>(id))
            .unwrap_or(*default),
        Open::Bound(value, _) => *value,
    };
    let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), 24.0), Sense::click());
    super::widgets::describe(&response, egui::WidgetType::CollapsingHeader, title);
    let painter = ui.painter().clone();
    if response.hovered() {
        painter.rect_filled(rect, 0.0, theme::RAISED);
    }
    let chevron = if is_open {
        "chevron-down"
    } else {
        "chevron-right"
    };
    if let Some(texture) = icons.get(ui.ctx(), chevron, 12.0) {
        painter.image(
            texture.id(),
            Rect::from_min_size(
                pos2(rect.left() + 4.0, rect.center().y - 6.0),
                vec2(12.0, 12.0),
            ),
            Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
            theme::text_dim(),
        );
    }
    if badge {
        painter.text(
            pos2(rect.left() + 20.0, rect.center().y),
            Align2::LEFT_CENTER,
            "fx",
            egui::FontId::proportional(11.0),
            theme::text_dim(),
        );
    }
    let x = if badge { 38.0 } else { 20.0 };
    painter.text(
        pos2(rect.left() + x, rect.center().y),
        Align2::LEFT_CENTER,
        title,
        theme::font(12.0),
        theme::TEXT,
    );
    response
        .widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::CollapsingHeader, true, title));
    let mut reset_clicked = false;
    if let Some(enabled) = reset {
        let button = Rect::from_min_size(
            pos2(rect.right() - 26.0, rect.top() + 1.0),
            vec2(22.0, 22.0),
        );
        reset_clicked = Action::new("Reset")
            .icon_only("retry")
            .hint(crate::i18n::tr_with("Reset {}", title))
            .quiet()
            .enabled(enabled)
            .show_at(ui, icons, button)
            .clicked();
    }
    if response.clicked() && !reset_clicked {
        match open {
            Open::Local(_) => ui.ctx().data_mut(|data| {
                data.insert_temp(id, !is_open);
            }),
            Open::Bound(_, set) => set(!is_open),
        }
        return (!is_open, false);
    }
    (is_open, reset_clicked)
}

/// An indented row: `label` in a 100-point column, then `contents`.
pub(super) fn row<R>(ui: &mut Ui, label: &str, contents: impl FnOnce(&mut Ui) -> R) -> R {
    ui.allocate_ui_with_layout(
        vec2(ui.available_width(), ROW),
        egui::Layout::left_to_right(egui::Align::Center),
        |ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            ui.add_space(INDENT);
            let (rect, _) = ui.allocate_exact_size(vec2(LABEL, ROW), Sense::hover());
            super::widgets::text_elided(
                ui.painter(),
                rect.left(),
                rect.center().y,
                &crate::i18n::tr(label),
                theme::font(12.0),
                theme::TEXT,
                LABEL,
            );
            contents(ui)
        },
    )
    .inner
}

/// What a value field did this frame.
#[derive(Default)]
pub(super) struct FieldEdit {
    /// The text after typing, when it changed or was accepted.
    pub(super) text: Option<String>,
    /// Return was pressed, or the field lost focus after an edit.
    pub(super) accepted: bool,
}

/// A violet number field (48 to 96 points): no box until hovered or
/// focused; applies on Return or when it loses focus after an edit.
pub(super) fn value_field(ui: &mut Ui, salt: &str, text: &str, enabled: bool) -> FieldEdit {
    text_field(ui, salt, text, enabled, true, 96.0, "")
}

/// A plain text field `width` points wide with a placeholder.
pub(super) fn plain_field(
    ui: &mut Ui,
    salt: &str,
    text: &str,
    width: f32,
    placeholder: &str,
) -> FieldEdit {
    text_field(ui, salt, text, true, false, width, placeholder)
}

fn text_field(
    ui: &mut Ui,
    salt: &str,
    text: &str,
    enabled: bool,
    value: bool,
    width: f32,
    placeholder: &str,
) -> FieldEdit {
    let (rect, _) = ui.allocate_exact_size(vec2(width, 24.0), Sense::hover());
    let painter = ui.painter().clone();
    let background = painter.add(egui::Shape::Noop);
    let id = ui.id().with(("field", salt));
    let was_focused = ui.memory(|memory| memory.has_focus(id));
    // While focused the field keeps what is typed; otherwise it shows `text`.
    let buffer_id = id.with("buffer");
    let mut buffer = if was_focused {
        ui.ctx()
            .data(|data| data.get_temp::<String>(buffer_id))
            .unwrap_or_else(|| text.to_owned())
    } else {
        text.to_owned()
    };
    let colour = if !enabled {
        theme::text_faint()
    } else if value && !was_focused {
        theme::ACCENT_TEXT
    } else {
        theme::TEXT
    };
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(rect.shrink2(vec2(7.0, 2.0))));
    let response = child.add_enabled_ui(enabled, |ui| {
        let edit = egui::TextEdit::singleline(&mut buffer)
            .id(id)
            .frame(egui::Frame::NONE)
            .font(theme::font(12.0))
            .text_color(colour)
            .hint_text(egui::RichText::new(crate::i18n::tr(placeholder)).color(theme::text_faint()))
            .vertical_align(egui::Align::Center)
            .desired_width(rect.width() - 14.0);
        ui.add(edit)
    });
    let (focused, hovered, changed, lost) = (
        response.inner.has_focus(),
        response.inner.hovered(),
        response.inner.changed(),
        response.inner.lost_focus(),
    );
    if focused {
        ui.ctx()
            .data_mut(|data| data.insert_temp(buffer_id, buffer.clone()));
    } else {
        ui.ctx().data_mut(|data| data.remove::<String>(buffer_id));
    }
    let dirty_id = id.with("dirty");
    if changed {
        ui.ctx().data_mut(|data| data.insert_temp(dirty_id, true));
    }
    let enter = (focused || lost) && ui.input(|input| input.key_pressed(egui::Key::Enter));
    let dirty = ui
        .ctx()
        .data(|data| data.get_temp::<bool>(dirty_id))
        .unwrap_or(false);
    let accepted = enter || (lost && dirty);
    if accepted {
        ui.ctx().data_mut(|data| data.remove::<bool>(dirty_id));
    }
    let fill = if !value || focused || hovered {
        theme::SUNKEN
    } else {
        Color32::TRANSPARENT
    };
    painter.set(
        background,
        egui::Shape::rect_filled(rect, CornerRadius::same(3), fill),
    );
    let border = if focused {
        theme::ACCENT
    } else if value {
        Color32::TRANSPARENT
    } else {
        theme::border()
    };
    painter.rect_stroke(rect, 3.0, Stroke::new(1.0, border), StrokeKind::Inside);
    FieldEdit {
        text: (changed || accepted).then_some(buffer),
        accepted,
    }
}

/// One-frame-earlier and one-frame-later buttons; returns (back, forward).
pub(super) fn nudge(ui: &mut Ui, icons: &Icons, enabled: bool) -> (bool, bool) {
    let back = Action::new("One frame earlier")
        .icon_only("previous-frame")
        .quiet()
        .enabled(enabled)
        .size(24.0, 24.0)
        .show(ui, icons)
        .clicked();
    let forward = Action::new("One frame later")
        .icon_only("next-frame")
        .quiet()
        .enabled(enabled)
        .size(24.0, 24.0)
        .show(ui, icons)
        .clicked();
    (back, forward)
}

/// A bold subheading ("Video", "Audio").
pub(super) fn group_label(ui: &mut Ui, text: &str) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 24.0), Sense::hover());
    ui.painter().text(
        rect.left_center(),
        Align2::LEFT_CENTER,
        crate::i18n::tr(text),
        theme::bold(12.0),
        theme::TEXT_STRONG,
    );
}

/// Wrapped small text in `colour`.
pub(super) fn note(ui: &mut Ui, text: &str, size: f32, colour: Color32) {
    ui.add(
        egui::Label::new(
            egui::RichText::new(crate::i18n::tr(text))
                .font(theme::font(size))
                .color(colour),
        )
        .wrap(),
    );
}

/// A row of buttons at their natural width; returns the index clicked.
pub(super) fn buttons(
    ui: &mut Ui,
    icons: &Icons,
    height: f32,
    items: &[(&str, &str, bool, bool)],
) -> Option<usize> {
    let mut clicked = None;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        for (index, (label, hint, enabled, active)) in items.iter().enumerate() {
            let mut action = Action::new(label)
                .enabled(*enabled)
                .active(*active)
                .height(height);
            if !hint.is_empty() {
                action = action.hint(*hint);
            }
            if action.show(ui, icons).clicked() {
                clicked = Some(index);
            }
        }
    });
    clicked
}

/// A value field bound to a Studio property: typing writes the property and
/// Return (or leaving the field after an edit) runs `$command`.
macro_rules! bind {
    ($studio:expr, $ui:expr, $get:ident, $set:ident, $enabled:expr, $command:expr) => {{
        let edit = $crate::native_ui::egui_ui::property_list::value_field(
            $ui,
            stringify!($get),
            &$studio.ui.$get(),
            $enabled,
        );
        if let Some(text) = edit.text {
            $studio.ui.$set(text.into());
        }
        let command: &str = $command;
        if edit.accepted && !command.is_empty() {
            $studio.ui.invoke_command_invoked(command.into());
        }
    }};
}
pub(super) use bind;
