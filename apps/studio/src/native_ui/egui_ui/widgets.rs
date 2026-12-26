//! Studio's shared controls, in Studio's style: the `Action` button, the text `field` and the `empty_state`.

use super::icons::Icons;
use super::theme;
use egui::{Align2, Color32, CornerRadius, Rect, Response, Sense, Stroke, StrokeKind, Ui, vec2};

/// A button: a pill with text, optionally with an icon before or after it,
/// or a square icon-only tool button. Space and Return activate it when it
/// has focus; icon buttons, and text buttons with a hint, show a tooltip.
#[allow(clippy::struct_excessive_bools)]
pub(super) struct Action<'a> {
    /// The label in the interface language.
    label: std::borrow::Cow<'a, str>,
    icon: Option<&'static str>,
    icon_only: bool,
    trailing_icon: bool,
    hint: Option<String>,
    quiet: bool,
    primary: bool,
    enabled: bool,
    active: bool,
    #[allow(dead_code)]
    size: Option<egui::Vec2>,
    height: f32,
}

// Some builder options are first used by screens still being ported.
#[allow(dead_code)]
impl<'a> Action<'a> {
    pub(super) fn new(label: &'a str) -> Self {
        Self {
            label: crate::i18n::tr(label),
            icon: None,
            icon_only: false,
            trailing_icon: false,
            hint: None,
            quiet: false,
            primary: false,
            enabled: true,
            active: false,
            size: None,
            height: 28.0,
        }
    }

    /// An icon before the label.
    pub(super) fn icon(mut self, icon: &'static str) -> Self {
        self.icon = Some(icon);
        self
    }

    /// Only the icon; the label is its tooltip and accessible name.
    pub(super) fn icon_only(mut self, icon: &'static str) -> Self {
        self.icon = Some(icon);
        self.icon_only = true;
        self
    }

    /// The icon after the label.
    pub(super) fn trailing(mut self) -> Self {
        self.trailing_icon = true;
        self
    }

    pub(super) fn hint(mut self, hint: impl Into<String>) -> Self {
        let hint = hint.into();
        self.hint = Some(crate::i18n::tr(&hint).into_owned());
        self
    }

    pub(super) fn quiet(mut self) -> Self {
        self.quiet = true;
        self
    }

    pub(super) fn primary(mut self) -> Self {
        self.primary = true;
        self
    }

    pub(super) fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }

    pub(super) fn active(mut self, active: bool) -> Self {
        self.active = active;
        self
    }

    /// The height when the width fits the label (28 points by default).
    pub(super) fn height(mut self, height: f32) -> Self {
        self.height = height;
        self
    }

    /// A fixed size; otherwise it fits its label (28 points high).
    pub(super) fn size(mut self, width: f32, height: f32) -> Self {
        self.size = Some(vec2(width, height));
        self
    }

    /// The size the label and icon need, before any fixed `size`.
    pub(super) fn natural_size(&self, ui: &Ui) -> egui::Vec2 {
        if self.icon_only {
            return vec2(self.height, self.height);
        }
        let font = if self.primary {
            theme::bold(12.0)
        } else {
            theme::font(12.0)
        };
        let text = ui.fonts_mut(|fonts| {
            fonts
                .layout_no_wrap(self.label.to_string(), font, Color32::WHITE)
                .size()
                .x
        });
        let padding = if self.icon.is_some() { 44.0 } else { 24.0 };
        vec2((text + padding).max(28.0), self.height)
    }

    /// Draws the button at the cursor.
    pub(super) fn show(self, ui: &mut Ui, icons: &Icons) -> Response {
        let size = self.size.unwrap_or_else(|| self.natural_size(ui));
        let (rect, response) = ui.allocate_exact_size(size, self.sense());
        self.paint(ui, icons, rect, response)
    }

    /// Draws the button in `rect`, without moving the layout cursor.
    pub(super) fn show_at(self, ui: &mut Ui, icons: &Icons, rect: Rect) -> Response {
        let id = ui.id().with((
            "action",
            &self.label,
            rect.min.x.to_bits(),
            rect.min.y.to_bits(),
        ));
        let response = ui.interact(rect, id, self.sense());
        self.paint(ui, icons, rect, response)
    }

    fn sense(&self) -> Sense {
        if self.enabled {
            Sense::click()
        } else {
            Sense::hover()
        }
    }

    fn background(&self, hovered: bool) -> Color32 {
        if !self.enabled {
            if self.primary {
                Color32::from_rgb(0x3a, 0x35, 0x50)
            } else {
                Color32::TRANSPARENT
            }
        } else if self.primary {
            if hovered {
                theme::ACCENT_HOVER
            } else {
                theme::ACCENT
            }
        } else if self.active {
            theme::PRESSED
        } else if hovered {
            theme::HOVER
        } else {
            Color32::TRANSPARENT
        }
    }

    fn foreground(&self) -> Color32 {
        if !self.enabled {
            Color32::from_rgb(0x65, 0x65, 0x70)
        } else if self.primary {
            theme::ON_ACCENT
        } else if self.active {
            theme::ACCENT_TEXT
        } else {
            theme::TEXT
        }
    }

    fn paint(self, ui: &Ui, icons: &Icons, rect: Rect, response: Response) -> Response {
        let hovered = self.enabled && response.hovered();
        let label = self.hint.clone().unwrap_or_else(|| self.label.to_string());
        let enabled = self.enabled;
        response.widget_info(|| {
            egui::WidgetInfo::labeled(egui::WidgetType::Button, enabled, label.clone())
        });
        let radius = if self.icon_only {
            CornerRadius::same(3)
        } else {
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
            CornerRadius::same((rect.height() / 2.0) as u8)
        };
        let background = self.background(hovered);
        let painter = ui.painter();
        painter.rect_filled(rect, radius, background);
        if !(self.icon_only || self.quiet || self.primary) {
            let border = if !self.enabled {
                Color32::from_rgb(0x2e, 0x2e, 0x35)
            } else if hovered {
                Color32::from_rgb(0x5a, 0x5a, 0x66)
            } else {
                Color32::from_rgb(0x3b, 0x3b, 0x43)
            };
            painter.rect_stroke(rect, radius, Stroke::new(1.0, border), StrokeKind::Inside);
        }
        let foreground = self.foreground();
        if let Some(icon) = self.icon {
            let x = if self.icon_only {
                rect.center().x - 8.0
            } else if self.trailing_icon {
                rect.right() - 26.0
            } else {
                rect.left() + 10.0
            };
            let icon_rect =
                Rect::from_min_size(egui::pos2(x, rect.center().y - 8.0), vec2(16.0, 16.0));
            let tint = if !self.enabled || self.primary || self.active {
                foreground
            } else if hovered {
                theme::TEXT_STRONG
            } else {
                Color32::from_rgb(0xc4, 0xc4, 0xc4)
            };
            if let Some(texture) = icons.get(ui.ctx(), icon, 16.0) {
                painter.image(
                    texture.id(),
                    icon_rect,
                    Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
                    tint,
                );
            }
        }
        if !self.icon_only {
            let font = if self.primary {
                theme::bold(12.0)
            } else {
                theme::font(12.0)
            };
            let (anchor, x) = match (self.icon.is_some(), self.trailing_icon) {
                (true, false) => (Align2::LEFT_CENTER, rect.left() + 32.0),
                (true, true) => (Align2::LEFT_CENTER, rect.left() + 12.0),
                _ => (Align2::CENTER_CENTER, rect.center().x),
            };
            painter.text(
                egui::pos2(x, rect.center().y),
                anchor,
                &self.label,
                font,
                foreground,
            );
        }
        if hovered && let Some(hint) = &self.hint {
            set_context_help(ui.ctx(), hint);
        }
        let tooltip = self
            .hint
            .or_else(|| self.icon_only.then(|| self.label.to_string()));
        match tooltip {
            Some(text) if self.enabled => response.on_hover_text(text),
            _ => response,
        }
    }
}

/// A one-line text field bound to `text`, with placeholder `placeholder`;
/// `search` adds a magnifier. Returns the field's response.
pub(super) fn field(
    ui: &mut Ui,
    icons: &Icons,
    text: &mut String,
    placeholder: &str,
    search: bool,
    width: f32,
) -> Response {
    field_with(ui, icons, text, placeholder, search, width, false)
}

/// A field that keeps focus when Tab is pressed (Commands' search).
pub(super) fn field_locked(
    ui: &mut Ui,
    icons: &Icons,
    text: &mut String,
    placeholder: &str,
    search: bool,
    width: f32,
) -> Response {
    field_with(ui, icons, text, placeholder, search, width, true)
}

#[allow(clippy::fn_params_excessive_bools)]
fn field_with(
    ui: &mut Ui,
    icons: &Icons,
    text: &mut String,
    placeholder: &str,
    search: bool,
    width: f32,
    lock_focus: bool,
) -> Response {
    let (rect, _) = ui.allocate_exact_size(vec2(width, 28.0), Sense::hover());
    let painter = ui.painter().clone();
    let background = painter.add(egui::Shape::Noop);
    let inner_left = if search { 26.0 } else { 7.0 };
    let edit_rect = Rect::from_min_max(
        egui::pos2(rect.left() + inner_left, rect.top() + 2.0),
        egui::pos2(rect.right() - 6.0, rect.bottom() - 2.0),
    );
    let placeholder = crate::i18n::tr(placeholder);
    let response = ui.put(
        edit_rect,
        egui::TextEdit::singleline(text)
            .lock_focus(lock_focus)
            .hint_text(egui::RichText::new(placeholder.as_ref()).color(theme::text_faint()))
            .frame(egui::Frame::NONE)
            .font(theme::font(12.0))
            .vertical_align(egui::Align::Center)
            .desired_width(edit_rect.width()),
    );
    // The placeholder names the field for a screen reader too.
    describe(&response, egui::WidgetType::TextEdit, &placeholder);
    let border = if response.has_focus() {
        theme::ACCENT
    } else {
        theme::border()
    };
    painter.set(
        background,
        egui::Shape::rect_filled(rect, CornerRadius::same(3), theme::SUNKEN),
    );
    painter.rect_stroke(
        rect,
        CornerRadius::same(3),
        Stroke::new(1.0, border),
        StrokeKind::Inside,
    );
    if search && let Some(texture) = icons.get(ui.ctx(), "search", 14.0) {
        painter.image(
            texture.id(),
            Rect::from_min_size(
                egui::pos2(rect.left() + 7.0, rect.center().y - 7.0),
                vec2(14.0, 14.0),
            ),
            Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
            theme::text_dim(),
        );
    }
    response
}

/// Rings whichever control holds the keyboard focus, on top of everything,
/// so every control reached with Tab shows where the focus is. Text fields
/// show focus with their own accent border instead.
pub(super) fn focus_ring(ctx: &egui::Context) {
    let Some(id) = ctx.memory(egui::Memory::focused) else {
        return;
    };
    if egui::TextEdit::load_state(ctx, id).is_some() {
        return;
    }
    let Some(response) = ctx.read_response(id) else {
        return;
    };
    let painter = ctx.layer_painter(egui::LayerId::new(
        egui::Order::Foreground,
        egui::Id::new("focus-ring"),
    ));
    painter.rect_stroke(
        response.rect,
        CornerRadius::same(3),
        Stroke::new(2.0, theme::ACCENT_TEXT),
        StrokeKind::Inside,
    );
}

/// Names a hand-drawn control for screen readers, in the interface
/// language, so it is announced as `kind` called `label`.
pub(super) fn describe(response: &Response, kind: egui::WidgetType, label: &str) {
    describe_as(response, kind, &crate::i18n::tr(label));
}

/// Names a hand-drawn control for screen readers with `label` as it is: a
/// clip, track or word, which is data and so never translated.
pub(super) fn describe_as(response: &Response, kind: egui::WidgetType, label: &str) {
    let enabled = response.enabled();
    response.widget_info(|| egui::WidgetInfo::labeled(kind, enabled, label));
}

/// Names a list row for screen readers as `label`, selected or not. The
/// label is data (a file, marker or caption), so it is not translated.
pub(super) fn describe_row(response: &Response, selected: bool, label: &str) {
    let enabled = response.enabled();
    response.widget_info(|| {
        egui::WidgetInfo::selected(egui::WidgetType::SelectableLabel, enabled, selected, label)
    });
}

/// A centred heading and detail for an empty list, in `rect`.
pub(super) fn empty_state(ui: &Ui, rect: Rect, heading: &str, detail: &str) {
    let painter = ui.painter();
    let (heading, detail) = (crate::i18n::tr(heading), crate::i18n::tr(detail));
    let centre = rect.center();
    painter.text(
        centre - vec2(0.0, 10.0),
        Align2::CENTER_CENTER,
        &heading,
        theme::font(13.0),
        theme::text_dim(),
    );
    // The detail wraps to the panel, so a longer translation stays inside.
    let galley = painter.layout(
        detail.into_owned(),
        theme::font(11.0),
        theme::text_faint(),
        (rect.width() - 24.0).max(40.0),
    );
    let mut origin = centre + vec2(-galley.size().x / 2.0, 3.0);
    origin.x = origin.x.max(rect.left() + 12.0);
    painter.galley(origin, galley, theme::text_faint());
}

/// One line of `text` with its left edge at `left` and vertically centred on
/// `centre_y`, cut with "…" to fit `max_width`.
pub(super) fn text_elided(
    painter: &egui::Painter,
    left: f32,
    centre_y: f32,
    text: &str,
    font: egui::FontId,
    colour: Color32,
    max_width: f32,
) {
    let mut job = egui::text::LayoutJob::simple_singleline(text.to_owned(), font, colour);
    job.wrap = egui::text::TextWrapping {
        max_width: max_width.max(0.0),
        max_rows: 1,
        break_anywhere: true,
        overflow_character: Some('…'),
    };
    let galley = painter.layout_job(job);
    let top = centre_y - galley.size().y / 2.0;
    painter.galley(egui::pos2(left, top), galley, colour);
}

/// A 30-point panel title bar: bold title at the left, `detail` at the
/// right, a divider below, as the old `PanelBar`.
pub(super) fn panel_bar(ui: &Ui, rect: Rect, title: &str, detail: &str) {
    let painter = ui.painter();
    let (title, detail) = (crate::i18n::tr(title), crate::i18n::tr(detail));
    painter.hline(
        rect.x_range(),
        rect.bottom() - 0.5,
        Stroke::new(1.0, theme::divider()),
    );
    let detail_width = painter
        .layout_no_wrap(
            detail.clone().into_owned(),
            theme::font(11.0),
            theme::text_dim(),
        )
        .size()
        .x;
    painter.text(
        egui::pos2(rect.right() - 10.0, rect.center().y),
        Align2::RIGHT_CENTER,
        &detail,
        theme::font(11.0),
        theme::text_dim(),
    );
    text_elided(
        painter,
        rect.left() + 10.0,
        rect.center().y,
        &title,
        theme::bold(12.0),
        theme::TEXT_STRONG,
        rect.width() - 20.0 - detail_width,
    );
}

/// Records `text` as the hover help the status line shows next frame.
pub(super) fn set_context_help(ctx: &egui::Context, text: &str) {
    let text = crate::i18n::tr(text).into_owned();
    ctx.data_mut(|data| data.insert_temp(egui::Id::new(CONTEXT_HELP_NEXT), text));
}

const CONTEXT_HELP_NEXT: &str = "prism-context-help-next";

/// The hover help recorded during the last frame, clearing it for this one.
pub(super) fn take_context_help(ctx: &egui::Context) -> String {
    ctx.data_mut(|data| {
        data.remove_temp::<String>(egui::Id::new(CONTEXT_HELP_NEXT))
            .unwrap_or_default()
    })
}

/// Where `nudge` notes the control that last took arrow keys.
const ADJUSTING: &str = "adjusting-control";

/// Whether the focused control changes a value with the arrows and Home
/// (see `nudge`), so Studio leaves Home to it.
pub(super) fn focus_adjusts(ctx: &egui::Context) -> bool {
    let adjusting = ctx.data(|data| data.get_temp::<egui::Id>(egui::Id::new(ADJUSTING)));
    ctx.memory(egui::Memory::focused)
        .is_some_and(|id| Some(id) == adjusting)
}

/// Arrow keys pressed on a hand-drawn control that has the keyboard focus:
/// right and up count as positive steps, Shift makes each press ten steps,
/// and Home asks for the control's neutral value, as a double-click does.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct Nudge {
    pub(super) x: f32,
    pub(super) y: f32,
    pub(super) reset: bool,
}

/// This frame's arrow-key steps for `response`, when it has the keyboard
/// focus. While it does, the arrows change its value instead of moving the
/// focus to the next control; Tab and Escape still leave it.
pub(super) fn nudge(ui: &Ui, response: &Response) -> Option<Nudge> {
    if !response.has_focus() {
        return None;
    }
    ui.data_mut(|data| data.insert_temp(egui::Id::new(ADJUSTING), response.id));
    ui.memory_mut(|memory| {
        memory.set_focus_lock_filter(
            response.id,
            egui::EventFilter {
                horizontal_arrows: true,
                vertical_arrows: true,
                ..Default::default()
            },
        );
    });
    let nudge = ui.input(|input| {
        let step = if input.modifiers.shift { 10.0 } else { 1.0 };
        let pressed = |key| f32::from(u8::from(input.key_pressed(key)));
        Nudge {
            x: step * (pressed(egui::Key::ArrowRight) - pressed(egui::Key::ArrowLeft)),
            y: step * (pressed(egui::Key::ArrowUp) - pressed(egui::Key::ArrowDown)),
            reset: input.key_pressed(egui::Key::Home),
        }
    });
    (nudge != Nudge::default()).then_some(nudge)
}

/// The index `steps` away from `index`, kept within `0..=last`: arrow keys
/// choosing a point on a curve.
pub(super) fn step_index(index: usize, steps: f32, last: usize) -> usize {
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let count = steps.abs().round() as usize;
    if steps < 0.0 {
        index.saturating_sub(count)
    } else {
        index.saturating_add(count).min(last)
    }
}
