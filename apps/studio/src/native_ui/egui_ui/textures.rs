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

    /// Frees textures whose image only this cache still holds.
    pub(super) fn prune(&self) {
        self.loaded
            .borrow_mut()
            .retain(|_, (pixels, _)| Arc::strong_count(pixels) > 1);
    }

    /// Draws `image` centred in `rect` at its own aspect ratio, as Slint's
    /// `image-fit: contain`. Returns false for an empty image.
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
