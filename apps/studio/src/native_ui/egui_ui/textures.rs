//! GPU textures for Studio's images (thumbnails, monitor frames). Each
//! distinct image is uploaded once; textures for images no longer held by
//! the state are freed each frame.

use crate::native_ui::toolkit::Image;
use egui::{Rect, TextureHandle, Ui};
use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::Arc;

#[derive(Default)]
pub(super) struct Textures {
    loaded: RefCell<HashMap<usize, (Arc<egui::ColorImage>, TextureHandle)>>,
    /// The Program GPU's texture, registered with egui's renderer.
    gpu: RefCell<Option<GpuDisplay>>,
}

/// The texture GPU playback draws into, as egui shows it.
pub(super) struct GpuDisplay {
    gpu: Arc<crate::native_ui::program_gpu::ProgramGpu>,
    renderer: Arc<egui::mutex::RwLock<eframe::egui_wgpu::Renderer>>,
    /// The egui texture and the version of the GPU's texture it shows.
    registered: std::cell::Cell<Option<(egui::TextureId, u64)>>,
}

impl Textures {
    /// The texture for `image`, uploading it the first time; `None` for an
    /// empty image.
    pub(super) fn get(&self, ctx: &egui::Context, image: &Image) -> Option<TextureHandle> {
        let pixels = image.pixels()?;
        let key = Arc::as_ptr(pixels) as usize;
        let mut loaded = self.loaded.borrow_mut();
        let entry = loaded.entry(key).or_insert_with(|| {
            let texture = ctx.load_texture(
                format!("image:{key:x}"),
                egui::ImageData::Color(Arc::clone(pixels)),
                egui::TextureOptions::LINEAR,
            );
            (Arc::clone(pixels), texture)
        });
        Some(entry.1.clone())
    }

    /// Shows GPU playback frames from `gpu` through `renderer`, egui's.
    pub(super) fn show_gpu(
        &self,
        gpu: Arc<crate::native_ui::program_gpu::ProgramGpu>,
        renderer: Arc<egui::mutex::RwLock<eframe::egui_wgpu::Renderer>>,
    ) {
        *self.gpu.borrow_mut() = Some(GpuDisplay {
            gpu,
            renderer,
            registered: std::cell::Cell::new(None),
        });
    }

    /// The texture holding the last GPU playback frame and its size in
    /// pixels, registered with egui (again when the GPU made a new one).
    pub(super) fn program_gpu(&self) -> Option<(egui::TextureId, egui::Vec2)> {
        let display = self.gpu.borrow();
        let display = display.as_ref()?;
        let (texture, version) = display.gpu.texture()?;
        let view = texture.create_view(&eframe::egui_wgpu::wgpu::TextureViewDescriptor::default());
        let filter = eframe::egui_wgpu::wgpu::FilterMode::Linear;
        let id = match display.registered.get() {
            Some((id, shown)) if shown == version => id,
            Some((id, _)) => {
                display
                    .renderer
                    .write()
                    .update_egui_texture_from_wgpu_texture(display.gpu.device(), &view, filter, id);
                id
            }
            None => display.renderer.write().register_native_texture(
                display.gpu.device(),
                &view,
                filter,
            ),
        };
        display.registered.set(Some((id, version)));
        #[allow(clippy::cast_precision_loss)]
        Some((
            id,
            egui::vec2(texture.width() as f32, texture.height() as f32),
        ))
    }

    /// Frees textures whose image only this cache still holds.
    pub(super) fn prune(&self) {
        self.loaded
            .borrow_mut()
            .retain(|_, (pixels, _)| Arc::strong_count(pixels) > 1);
    }

    /// Draws `image` centred in `rect` at its own aspect ratio. Returns false for an empty image.
    pub(super) fn contain(&self, ui: &Ui, image: &Image, rect: Rect) -> bool {
        let Some(texture) = self.get(ui.ctx(), image) else {
            return false;
        };
        let size = texture.size_vec2();
        if size.x <= 0.0 || size.y <= 0.0 {
            return false;
        }
        let scale = (rect.width() / size.x).min(rect.height() / size.y);
        let shown = Rect::from_center_size(rect.center(), size * scale);
        ui.painter().image(
            texture.id(),
            shown,
            Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
            egui::Color32::WHITE,
        );
        true
    }
}
