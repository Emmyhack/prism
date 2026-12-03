//! The one place Studio's runtime names its UI toolkit
//! (`docs/decisions/ADR-015-egui.md`). Studio is moving from Slint to egui;
//! the runtime builds lists, images and timers only through this module, so
//! the toolkit can be swapped behind it.

pub(super) use slint::{
    Image, Model, ModelRc, PlatformError, SharedString, Timer, TimerMode, VecModel,
};

/// A UI list holding `items`.
pub(super) fn list<T: Clone + 'static>(items: Vec<T>) -> ModelRc<T> {
    ModelRc::new(VecModel::from(items))
}

/// An image from tightly packed 8-bit RGBA pixels, `width` × `height`.
pub(super) fn rgba_image(rgba: &[u8], width: u32, height: u32) -> Image {
    Image::from_rgba8(
        slint::SharedPixelBuffer::<slint::Rgba8Pixel>::clone_from_slice(rgba, width, height),
    )
}
