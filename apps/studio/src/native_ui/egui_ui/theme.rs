//! Prism's palette (graphite surfaces, one violet accent) and type, and
//! installing them into egui.

use egui::{Color32, FontFamily, FontId};
use std::sync::Arc;

pub(super) const GUTTER: Color32 = Color32::from_rgb(0x17, 0x17, 0x1b);
pub(super) const WELL: Color32 = Color32::from_rgb(0x0b, 0x0b, 0x0f);
pub(super) const SUNKEN: Color32 = Color32::from_rgb(0x19, 0x19, 0x1f);
pub(super) const PANEL: Color32 = Color32::from_rgb(0x20, 0x20, 0x26);
pub(super) const HEADER: Color32 = Color32::from_rgb(0x22, 0x22, 0x27);
pub(super) const RAISED: Color32 = Color32::from_rgb(0x29, 0x29, 0x2f);
pub(super) const HOVER: Color32 = Color32::from_rgb(0x35, 0x35, 0x3d);
pub(super) const PRESSED: Color32 = Color32::from_rgb(0x38, 0x33, 0x43);
pub(super) const SELECTED: Color32 = Color32::from_rgb(0x36, 0x30, 0x47);
const DIVIDER: Color32 = Color32::from_rgb(0x37, 0x37, 0x3e);
const BORDER: Color32 = Color32::from_rgb(0x41, 0x41, 0x4c);
pub(super) const TEXT: Color32 = Color32::from_rgb(0xd8, 0xd8, 0xe0);
pub(super) const TEXT_STRONG: Color32 = Color32::from_rgb(0xee, 0xee, 0xf4);
const TEXT_DIM: Color32 = Color32::from_rgb(0x92, 0x92, 0x9f);
const TEXT_FAINT: Color32 = Color32::from_rgb(0x6e, 0x6e, 0x7d);
pub(super) const ACCENT: Color32 = Color32::from_rgb(0x92, 0x85, 0xf5);
pub(super) const ACCENT_HOVER: Color32 = Color32::from_rgb(0xa5, 0x9b, 0xff);
pub(super) const ACCENT_TEXT: Color32 = Color32::from_rgb(0xc6, 0xbd, 0xff);
pub(super) const ON_ACCENT: Color32 = Color32::from_rgb(0x17, 0x14, 0x1f);
pub(super) const ERROR: Color32 = Color32::from_rgb(0xdb, 0x9b, 0x9f);
pub(super) const SUCCESS: Color32 = Color32::from_rgb(0x8f, 0xb9, 0xa5);
pub(super) const WARNING: Color32 = Color32::from_rgb(0xd3, 0xa5, 0x77);

/// A Studio state colour as egui draws it.
pub(super) fn color(color: crate::native_ui::toolkit::Color) -> Color32 {
    let [r, g, b, a] = color.rgba;
    Color32::from_rgba_unmultiplied(r, g, b, a)
}

/// Regular Inter at `size` points.
pub(super) fn font(size: f32) -> FontId {
    FontId::new(size, FontFamily::Proportional)
}

/// Bold Inter at `size` points (for semibold and bold text).
pub(super) fn bold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("bold".into()))
}

/// Studio's own fonts (Inter, OFL-1.1); egui's bundled fonts are not built.
// High contrast (`crate::contrast`): the same hues, brighter, so secondary
// and faint text reach 4.5:1 and borders 3:1 on every surface.
const TEXT_DIM_HIGH: Color32 = Color32::from_rgb(0xbc, 0xbc, 0xc8);
const TEXT_FAINT_HIGH: Color32 = Color32::from_rgb(0xa6, 0xa6, 0xb4);
const BORDER_HIGH: Color32 = Color32::from_rgb(0x8a, 0x8a, 0x99);
const DIVIDER_HIGH: Color32 = Color32::from_rgb(0x6a, 0x6a, 0x78);

fn pick(normal: Color32, high: Color32) -> Color32 {
    if crate::contrast::high_contrast() {
        high
    } else {
        normal
    }
}

/// Secondary text: details, captions, inactive tabs.
pub(super) fn text_dim() -> Color32 {
    pick(TEXT_DIM, TEXT_DIM_HIGH)
}

/// Faint text: placeholders, shortcuts, disabled labels.
pub(super) fn text_faint() -> Color32 {
    pick(TEXT_FAINT, TEXT_FAINT_HIGH)
}

/// The outline of fields, cards and buttons.
pub(super) fn border() -> Color32 {
    pick(BORDER, BORDER_HIGH)
}

/// Lines between panels and rows.
pub(super) fn divider() -> Color32 {
    pick(DIVIDER, DIVIDER_HIGH)
}

/// Re-applies egui's own colours when High Contrast has changed since they
/// were last set, so its menus and windows follow too.
pub(super) fn refresh(ctx: &egui::Context) {
    let wanted = divider();
    if ctx
        .style_of(egui::Theme::Dark)
        .visuals
        .widgets
        .noninteractive
        .bg_stroke
        .color
        != wanted
    {
        ctx.set_visuals_of(egui::Theme::Dark, visuals());
    }
}

fn visuals() -> egui::Visuals {
    let mut visuals = egui::Visuals::dark();
    visuals.panel_fill = PANEL;
    visuals.window_fill = PANEL;
    visuals.window_stroke.color = border();
    visuals.extreme_bg_color = GUTTER;
    visuals.faint_bg_color = RAISED;
    visuals.override_text_color = Some(TEXT);
    visuals.selection.bg_fill = SELECTED;
    visuals.selection.stroke.color = ACCENT;
    visuals.hyperlink_color = ACCENT_TEXT;
    visuals.widgets.noninteractive.bg_fill = PANEL;
    visuals.widgets.noninteractive.bg_stroke.color = divider();
    visuals.widgets.inactive.bg_fill = RAISED;
    visuals.widgets.inactive.weak_bg_fill = RAISED;
    visuals.widgets.hovered.bg_fill = HOVER;
    visuals.widgets.hovered.weak_bg_fill = HOVER;
    visuals.widgets.hovered.bg_stroke.color = border();
    visuals.widgets.active.bg_fill = PRESSED;
    visuals.widgets.active.weak_bg_fill = PRESSED;
    visuals
}

pub(super) fn install(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::empty();
    for (name, bytes) in [
        (
            "Inter",
            &include_bytes!("../../../../../assets/fonts/Inter-Regular.ttf")[..],
        ),
        (
            "Inter Bold",
            &include_bytes!("../../../../../assets/fonts/Inter-Bold.ttf")[..],
        ),
    ] {
        fonts.font_data.insert(
            name.to_owned(),
            Arc::new(egui::FontData::from_static(bytes)),
        );
    }
    for family in [FontFamily::Proportional, FontFamily::Monospace] {
        fonts
            .families
            .entry(family)
            .or_default()
            .push("Inter".to_owned());
    }
    fonts
        .families
        .entry(FontFamily::Name("bold".into()))
        .or_default()
        .push("Inter Bold".to_owned());
    ctx.set_fonts(fonts);

    let visuals = visuals();
    // Studio is always dark, whatever the system theme.
    ctx.set_theme(egui::Theme::Dark);
    ctx.set_visuals_of(egui::Theme::Dark, visuals);
    ctx.style_mut_of(egui::Theme::Dark, |style| {
        // Panels, menus and popups appear at once.
        style.animation_time = 0.0;
        style.text_styles.insert(egui::TextStyle::Body, font(12.0));
        style
            .text_styles
            .insert(egui::TextStyle::Button, font(12.0));
        style.text_styles.insert(egui::TextStyle::Small, font(10.0));
        style
            .text_styles
            .insert(egui::TextStyle::Heading, bold(16.0));
        style
            .text_styles
            .insert(egui::TextStyle::Monospace, font(11.0));
    });
}

#[cfg(test)]
mod tests {
    use super::{
        ACCENT, ACCENT_TEXT, ERROR, GUTTER, HEADER, HOVER, PANEL, RAISED, SELECTED, SUCCESS,
        SUNKEN, TEXT, WARNING, WELL, border, divider, text_dim, text_faint,
    };
    use egui::Color32;

    /// WCAG 2 contrast ratio of two colours.
    fn contrast(a: Color32, b: Color32) -> f64 {
        let luminance = |colour: Color32| {
            let channel = |value: u8| {
                let value = f64::from(value) / 255.0;
                if value <= 0.039_28 {
                    value / 12.92
                } else {
                    ((value + 0.055) / 1.055).powf(2.4)
                }
            };
            0.0722f64.mul_add(
                channel(colour.b()),
                0.2126f64.mul_add(channel(colour.r()), 0.7152 * channel(colour.g())),
            )
        };
        let (a, b) = (luminance(a), luminance(b));
        (a.max(b) + 0.05) / (a.min(b) + 0.05)
    }

    const SURFACES: [Color32; 8] = [GUTTER, WELL, SUNKEN, PANEL, HEADER, RAISED, HOVER, SELECTED];

    #[test]
    fn text_is_readable_on_every_surface() {
        for surface in SURFACES {
            for (name, colour) in [
                ("text", TEXT),
                ("accent text", ACCENT_TEXT),
                ("error", ERROR),
                ("success", SUCCESS),
                ("warning", WARNING),
            ] {
                let ratio = contrast(colour, surface);
                assert!(ratio >= 4.5, "{name} on {surface:?} is {ratio:.2}:1");
            }
            assert!(contrast(ACCENT, surface) >= 3.0, "accent on {surface:?}");
        }
    }

    #[test]
    fn high_contrast_meets_wcag_aa_on_every_surface() {
        crate::contrast::set_high_contrast(true);
        for surface in SURFACES {
            for (name, colour) in [("dim", text_dim()), ("faint", text_faint())] {
                let ratio = contrast(colour, surface);
                assert!(ratio >= 4.5, "{name} text on {surface:?} is {ratio:.2}:1");
            }
            let ratio = contrast(border(), surface);
            assert!(ratio >= 3.0, "border on {surface:?} is {ratio:.2}:1");
        }
        for surface in [GUTTER, PANEL, SUNKEN, WELL] {
            let ratio = contrast(divider(), surface);
            assert!(ratio >= 3.0, "divider on {surface:?} is {ratio:.2}:1");
        }
        crate::contrast::set_high_contrast(false);
        assert!(
            contrast(text_dim(), PANEL) < 6.0,
            "normal colours come back"
        );
    }
}
