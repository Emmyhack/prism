//! The one place Studio's runtime names its UI toolkit
//! (`docs/decisions/ADR-015-egui.md`). Studio is moving from Slint to egui;
//! the runtime builds lists, images and timers only through this module, so
//! the toolkit can be swapped behind it. The `slint-ui` build (the default
//! until the port is done) re-exports Slint's types; the `egui-ui` build uses
//! the plain Rust ones in `toolkit_plain.rs`.

#[cfg(all(feature = "slint-ui", feature = "egui-ui"))]
compile_error!("choose one UI toolkit: `slint-ui` (default) or `egui-ui`");

#[cfg(feature = "slint-ui")]
pub(super) use slint::{Image, Model, ModelRc, PlatformError, SharedString, Timer, TimerMode};

#[cfg(feature = "egui-ui")]
pub(super) use super::toolkit_plain::{
    Color, Image, Model, ModelRc, PlatformError, SharedString, Window,
};

/// A UI list holding `items`.
#[cfg(feature = "slint-ui")]
pub(super) fn list<T: Clone + 'static>(items: Vec<T>) -> ModelRc<T> {
    ModelRc::new(slint::VecModel::from(items))
}

/// A UI list holding `items`.
#[cfg(feature = "egui-ui")]
pub(super) fn list<T: Clone + 'static>(items: Vec<T>) -> ModelRc<T> {
    ModelRc::from(items)
}

/// An image from tightly packed 8-bit RGBA pixels, `width` × `height`.
#[cfg(feature = "slint-ui")]
pub(super) fn rgba_image(rgba: &[u8], width: u32, height: u32) -> Image {
    Image::from_rgba8(
        slint::SharedPixelBuffer::<slint::Rgba8Pixel>::clone_from_slice(rgba, width, height),
    )
}

/// An image from tightly packed 8-bit RGBA pixels, `width` × `height`.
#[cfg(feature = "egui-ui")]
pub(super) fn rgba_image(rgba: &[u8], width: u32, height: u32) -> Image {
    Image::from_rgba(rgba, width, height)
}
