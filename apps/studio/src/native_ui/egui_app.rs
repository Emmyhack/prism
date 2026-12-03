//! The egui front end (`docs/decisions/ADR-015-egui.md`), built with
//! `--no-default-features --features egui-ui`. It draws `PrismStudio`'s state
//! and calls its callbacks, as the Slint component did; the runtime polls
//! background work once per frame. Screens are ported one at a time; until
//! a screen is ported it shows a placeholder.

use super::toolkit::{Model, PlatformError};
use super::{NativeExportRuntime, PrismStudio};
use std::rc::Rc;
use std::time::Duration;

/// Prism's palette (graphite surfaces, one violet accent), as in the Slint
/// `Theme`.
pub(super) mod theme {
    use egui::Color32;

    pub const GUTTER: Color32 = Color32::from_rgb(0x17, 0x17, 0x1b);
    pub const PANEL: Color32 = Color32::from_rgb(0x20, 0x20, 0x26);
    pub const HEADER: Color32 = Color32::from_rgb(0x22, 0x22, 0x27);
    pub const RAISED: Color32 = Color32::from_rgb(0x29, 0x29, 0x2f);
    pub const HOVER: Color32 = Color32::from_rgb(0x35, 0x35, 0x3d);
    pub const PRESSED: Color32 = Color32::from_rgb(0x38, 0x33, 0x43);
    pub const SELECTED: Color32 = Color32::from_rgb(0x36, 0x30, 0x47);
    pub const DIVIDER: Color32 = Color32::from_rgb(0x37, 0x37, 0x3e);
    pub const BORDER: Color32 = Color32::from_rgb(0x41, 0x41, 0x4c);
    pub const TEXT: Color32 = Color32::from_rgb(0xd8, 0xd8, 0xe0);
    pub const TEXT_STRONG: Color32 = Color32::from_rgb(0xee, 0xee, 0xf4);
    pub const TEXT_DIM: Color32 = Color32::from_rgb(0x92, 0x92, 0x9f);
    pub const TEXT_FAINT: Color32 = Color32::from_rgb(0x6e, 0x6e, 0x7d);
    pub const ACCENT: Color32 = Color32::from_rgb(0x92, 0x85, 0xf5);
    pub const ACCENT_TEXT: Color32 = Color32::from_rgb(0xc6, 0xbd, 0xff);
}

/// Studio's own fonts (Inter, OFL-1.1); egui's bundled fonts are not built.
fn install_fonts(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::empty();
    for (name, bytes) in [
        (
            "Inter",
            &include_bytes!("../../../../assets/fonts/Inter-Regular.ttf")[..],
        ),
        (
            "Inter Bold",
            &include_bytes!("../../../../assets/fonts/Inter-Bold.ttf")[..],
        ),
    ] {
        fonts.font_data.insert(
            name.to_owned(),
            Arc::new(egui::FontData::from_static(bytes)),
        );
    }
    for family in [egui::FontFamily::Proportional, egui::FontFamily::Monospace] {
        fonts
            .families
            .entry(family)
            .or_default()
            .push("Inter".to_owned());
    }
    fonts
        .families
        .entry(egui::FontFamily::Name("bold".into()))
        .or_default()
        .push("Inter Bold".to_owned());
    ctx.set_fonts(fonts);
}

use std::sync::Arc;

fn install_style(ctx: &egui::Context) {
    let mut visuals = egui::Visuals::dark();
    visuals.panel_fill = theme::PANEL;
    visuals.window_fill = theme::PANEL;
    visuals.extreme_bg_color = theme::GUTTER;
    visuals.faint_bg_color = theme::RAISED;
    visuals.override_text_color = Some(theme::TEXT);
    visuals.selection.bg_fill = theme::SELECTED;
    visuals.selection.stroke.color = theme::ACCENT;
    visuals.hyperlink_color = theme::ACCENT_TEXT;
    visuals.widgets.noninteractive.bg_fill = theme::PANEL;
    visuals.widgets.noninteractive.bg_stroke.color = theme::DIVIDER;
    visuals.widgets.inactive.bg_fill = theme::RAISED;
    visuals.widgets.inactive.weak_bg_fill = theme::RAISED;
    visuals.widgets.hovered.bg_fill = theme::HOVER;
    visuals.widgets.hovered.weak_bg_fill = theme::HOVER;
    visuals.widgets.hovered.bg_stroke.color = theme::BORDER;
    visuals.widgets.active.bg_fill = theme::PRESSED;
    visuals.widgets.active.weak_bg_fill = theme::PRESSED;
    ctx.set_visuals(visuals);
}

struct StudioApp {
    ui: PrismStudio,
    runtime: Rc<NativeExportRuntime>,
    capture: Option<super::egui_screenshot::Capture>,
}

impl StudioApp {
    fn workspace_bar(&self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.add_space(8.0);
            ui.label(
                egui::RichText::new("Prism")
                    .family(egui::FontFamily::Name("bold".into()))
                    .size(15.0)
                    .color(theme::TEXT_STRONG),
            );
            ui.add_space(16.0);
            let active = self.ui.get_active_workspace();
            for (id, label) in [
                ("HOME", "Home"),
                ("IMPORT", "Import"),
                ("EDIT", "Edit"),
                ("EXPORT", "Export"),
            ] {
                let selected = active.as_str() == id;
                let text = egui::RichText::new(label).color(if selected {
                    theme::ACCENT_TEXT
                } else {
                    theme::TEXT_DIM
                });
                if ui.selectable_label(selected, text).clicked() {
                    self.ui.set_active_workspace(id.into());
                }
            }
        });
    }

    fn home(&self, ui: &mut egui::Ui) {
        ui.add_space(24.0);
        ui.heading(egui::RichText::new("Recent projects").color(theme::TEXT_STRONG));
        ui.add_space(8.0);
        let recent = self.ui.get_recent_projects();
        if recent.row_count() == 0 {
            ui.label(egui::RichText::new("No recent projects").color(theme::TEXT_FAINT));
        }
        for (index, item) in recent.iter().enumerate() {
            let text = egui::RichText::new(format!("{}  ·  {}", item.name, item.path)).color(
                if item.missing {
                    theme::TEXT_FAINT
                } else {
                    theme::TEXT
                },
            );
            if ui
                .add_enabled(!item.missing, egui::Button::new(text))
                .clicked()
            {
                self.ui
                    .invoke_open_recent(i32::try_from(index).unwrap_or(-1));
            }
        }
    }

    fn not_yet_ported(ui: &mut egui::Ui, name: &str) {
        ui.centered_and_justified(|ui| {
            ui.label(
                egui::RichText::new(format!(
                    "The {name} workspace is being moved to the new interface."
                ))
                .color(theme::TEXT_DIM),
            );
        });
    }
}

impl eframe::App for StudioApp {
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        let rect = ctx.content_rect();
        let scale = ctx.pixels_per_point();
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        self.ui.window().set_size(
            super::toolkit_plain::PhysicalSize {
                width: (rect.width() * scale).round() as u32,
                height: (rect.height() * scale).round() as u32,
            },
            scale,
        );
        self.runtime.poll(&self.ui);
        ctx.request_repaint_after(Duration::from_millis(50));
        if let Some(capture) = &mut self.capture {
            capture.step(ctx);
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        egui::Panel::top("workspaces")
            .frame(egui::Frame::new().fill(theme::HEADER).inner_margin(6.0))
            .show(ui, |ui| self.workspace_bar(ui));
        let feedback = self.ui.get_feedback();
        egui::Panel::bottom("status")
            .frame(egui::Frame::new().fill(theme::HEADER).inner_margin(4.0))
            .show(ui, |ui| {
                ui.label(egui::RichText::new(feedback.as_str()).color(theme::TEXT_DIM));
            });
        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(theme::GUTTER).inner_margin(12.0))
            .show(ui, |ui| match self.ui.get_active_workspace().as_str() {
                "HOME" => self.home(ui),
                "IMPORT" => Self::not_yet_ported(ui, "Import"),
                "EXPORT" => Self::not_yet_ported(ui, "Export"),
                _ => Self::not_yet_ported(ui, "Edit"),
            });
    }
}

/// Opens the Studio window and runs until it closes.
pub(super) fn run(ui: PrismStudio, runtime: Rc<NativeExportRuntime>) -> Result<(), PlatformError> {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("Prism Studio — Edit with perspective")
            .with_inner_size([1440.0, 900.0])
            .with_min_inner_size([1100.0, 720.0]),
        ..Default::default()
    };
    eframe::run_native(
        "Prism Studio",
        options,
        Box::new(move |creation| {
            install_fonts(&creation.egui_ctx);
            install_style(&creation.egui_ctx);
            if let Some(workspace) = super::egui_screenshot::Capture::workspace() {
                ui.set_active_workspace(workspace.into());
            }
            Ok(Box::new(StudioApp {
                ui,
                runtime,
                capture: super::egui_screenshot::Capture::from_env(),
            }))
        }),
    )
    .map_err(|error| PlatformError(error.to_string()))
}
