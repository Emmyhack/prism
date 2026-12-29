//! Studio's interface, drawn with egui (`docs/decisions/ADR-015-egui.md`). It
//! draws `PrismStudio`'s state and calls its callbacks; the runtime polls
//! background work once per frame.

mod caption_lane;
mod caption_style_ui;
mod clip_mixer;
mod colour;
mod colour_hue;
mod colour_mode;
#[cfg(test)]
mod colour_mode_tests;
#[cfg(test)]
mod context_menu_tests;
mod context_menus;
mod edit;
mod effect_controls;
mod effect_controls_clip;
mod effect_controls_more;
mod effect_controls_remap;
mod export;
mod floating;
mod freeform;
mod graphics;
mod guides_ui;
mod header;
mod home;
#[cfg(test)]
mod home_tests;
mod icons;
mod import;
mod keyboard;
mod keyframe_graph;
mod library_saved;
pub(in crate::native_ui) mod markers_panel;
mod media_browser;
mod media_grid;
mod media_labels;
mod menu_bar;
mod metadata_panel;
mod meters;
mod mixer;
mod mixer_fader;
mod mixer_inserts;
#[cfg(test)]
mod mixer_loudness_tests;
#[cfg(test)]
mod mixer_record_tests;
mod multicam;
mod multicam_grid;
#[cfg(test)]
mod offscreen;
mod overlays;
#[cfg(test)]
mod panel_focus_tests;
mod panel_tabs;
mod panels;
mod preferences;
pub(super) mod probe;
mod program;
mod program_button_editor;
mod program_comparison;
mod program_mask;
mod program_mask_track;
mod program_path_feather;
mod program_path_mask;
mod program_path_shapes;
mod program_pen;
mod program_titles;
mod program_trim;
mod program_view;
mod project_bins;
mod project_manager;
mod project_panel;
mod project_panel_more;
mod property_list;
mod reference;
mod rubber_band_ui;
mod scene_dialog;
#[cfg(test)]
mod scope_tests;
mod scope_view;
pub(super) mod shared_media;
mod shots_panel;
mod sound;
mod source_comparison;
mod source_transcript_view;
mod source_view;
#[cfg(test)]
pub(super) mod test_window;
#[cfg(test)]
mod tests;
mod text_panel;
mod textures;
mod theme;
mod timecode;
pub(super) mod timeline;
mod timeline_lanes;
mod title_animation_ui;
pub(super) mod title_keyframes_ui;
mod title_shapes_ui;
mod title_text_ui;
mod tools;
mod transcribe_button;
mod transcript_view;
#[cfg(test)]
mod transcript_view_tests;
mod transition_controls;
mod webdav;
mod widgets;

use super::toolkit::PlatformError;
use super::{NativeExportRuntime, PrismStudio};
use std::rc::Rc;
use std::time::Duration;

/// Height of the menu bar above the header.
const MENU_BAR: f32 = 22.0;

/// The window: Studio's state, its runtime and the drawing resources.
struct Studio {
    ui: PrismStudio,
    runtime: Rc<NativeExportRuntime>,
    icons: icons::Icons,
    textures: textures::Textures,
    scopes: scope_view::ScopeCache,
    /// Where this frame put the panels tests aim at.
    probe: std::cell::RefCell<probe::LayoutProbe>,
    /// A path mask being drawn on the Program monitor.
    pen: std::cell::RefCell<Option<program_pen::Pen>>,
    stock: std::cell::RefCell<shared_media::CommonsState>,
    libraries: std::cell::RefCell<shared_media::LibrariesState>,
    markers: std::cell::RefCell<markers_panel::MarkerFilter>,
}

impl Studio {
    /// The Program picture's scopes, read as the chosen signal: every
    /// pixel while paused, sampled while playing. `None` without a frame.
    fn program_scopes(&self, ctx: &egui::Context) -> Option<Rc<scope_view::Measured>> {
        // GPU playback reads the pixels back while the scopes are showing.
        self.runtime.want_program_pixels();
        if !self.ui.get_has_program_frame() {
            return None;
        }
        self.scopes.measure(
            ctx,
            &self.ui.get_program_frame(),
            scope_view::signal(self.ui.get_scope_signal()),
            self.ui.get_playing(),
        )
    }

    /// Opens Commands with an empty search, as the old `open-palette`.
    fn open_palette(&self) {
        self.ui.set_palette_open(true);
        self.ui.set_palette_query("".into());
        self.ui.invoke_palette_filter();
    }

    /// Shows a Project group tab in the Edit workspace, as `show-browser`.
    fn show_browser(&self, tab: &str) {
        self.ui.set_active_workspace("EDIT".into());
        self.ui.set_browser_tab(tab.into());
    }
}

impl eframe::App for Studio {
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
        crate::native_ui::one_side::sync(&self.ui);
        self.keyboard(ctx);
        self.runtime.poll(&self.ui);
        self.textures.prune();
        ctx.request_repaint_after(Duration::from_millis(50));
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.draw(ui);
    }
}

impl Studio {
    /// Draws the whole window into `ui`.
    fn draw(&self, ui: &mut egui::Ui) {
        *self.probe.borrow_mut() = probe::LayoutProbe::default();
        theme::refresh(ui.ctx());
        let help = widgets::take_context_help(ui.ctx());
        egui::Panel::top("menus")
            .exact_size(MENU_BAR)
            .frame(egui::Frame::NONE.inner_margin(egui::Margin::symmetric(6, 0)))
            .show(ui, |ui| self.menu_bar(ui));
        egui::Panel::top("header")
            .exact_size(header::HEIGHT)
            .frame(egui::Frame::NONE)
            .show(ui, |ui| self.header(ui));
        egui::Panel::bottom("status")
            .exact_size(self.status_height())
            .frame(egui::Frame::NONE)
            .show(ui, |ui| self.status_line(ui, &help));
        egui::CentralPanel::default()
            .frame(egui::Frame::NONE.fill(theme::GUTTER))
            .show(ui, |ui| match self.ui.get_active_workspace().as_str() {
                "HOME" => self.home(ui),
                "IMPORT" => self.import(ui),
                "EXPORT" => self.export(ui),
                "COLOUR" => self.colour_mode(ui),
                _ => self.edit(ui),
            });
        self.drag_label(ui.ctx());
        self.overlays(ui.ctx());
        self.floating_windows(ui.ctx());
        widgets::focus_ring(ui.ctx());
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
            theme::install(&creation.egui_ctx);
            let textures = textures::Textures::default();
            // GPU playback draws on egui's own device (#509).
            if let Some(state) = creation.wgpu_render_state.as_ref() {
                match crate::native_ui::program_gpu::ProgramGpu::new(
                    state.device.clone(),
                    state.queue.clone(),
                ) {
                    Ok(gpu) => {
                        let gpu = std::sync::Arc::new(gpu);
                        runtime
                            .program_preview
                            .set_gpu(Some(std::sync::Arc::clone(&gpu)));
                        textures.show_gpu(gpu, std::sync::Arc::clone(&state.renderer));
                    }
                    Err(error) => ui.set_feedback(
                        format!("GPU rendering unavailable ({error}) · playback uses the CPU")
                            .into(),
                    ),
                }
            }
            Ok(Box::new(Studio {
                ui,
                runtime,
                icons: icons::Icons::default(),
                textures,
                scopes: scope_view::ScopeCache::default(),
                probe: std::cell::RefCell::default(),
                pen: std::cell::RefCell::default(),
                stock: std::cell::RefCell::default(),
                libraries: std::cell::RefCell::default(),
                markers: std::cell::RefCell::default(),
            }))
        }),
    )
    .map_err(|error| PlatformError(error.to_string()))
}
