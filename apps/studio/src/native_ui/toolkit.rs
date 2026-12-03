//! The one place Studio's runtime names its UI toolkit types
//! (`docs/decisions/ADR-015-egui.md`): lists, strings, images and the
//! window, as plain Rust types in `toolkit_plain.rs` that the egui front end
//! draws.

pub(super) use super::toolkit_plain::{
    Color, Image, Model, ModelRc, PlatformError, SharedString, Window,
};

/// A UI list holding `items`.
pub(super) fn list<T: Clone + 'static>(items: Vec<T>) -> ModelRc<T> {
    ModelRc::from(items)
}

/// An image from tightly packed 8-bit RGBA pixels, `width` × `height`.
pub(super) fn rgba_image(rgba: &[u8], width: u32, height: u32) -> Image {
    Image::from_rgba(rgba, width, height)
}
