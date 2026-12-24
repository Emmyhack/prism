//! GPU rendering of Prism frames with wgpu (ADR-003, `docs/QUESTIONS.md`,
//! "GPU rendering (#509)").
//!
//! A [`FramePlan`] describes one Program frame as plain data: the canvas
//! size and the layers stacked on opaque black, bottom first, each a decoded
//! picture with its clip transform and blend mode. The plan holds no wgpu
//! handles, so the same plan renders on the GPU ([`GpuRenderer`]) or on the
//! CPU ([`render_cpu`]), and tests hold the two to the same pixels.
//!
//! Each step reproduces the CPU's arithmetic, which itself follows the
//! `FFmpeg` filters export uses: bicubic scaling with `swscale`'s kernel,
//! `rotate`'s 16.16 fixed-point bilinear stepping, `colorchannelmixer`'s
//! alpha fade, `overlay`'s truncated offsets, and
//! [`prism_compositor::composite_over`] for blending.

mod gpu;

pub use gpu::GpuRenderer;
pub use prism_compositor::BlendMode;

use prism_project::ClipTransform;
use std::sync::Arc;
use thiserror::Error;

/// A decoded picture: straight-alpha RGBA, four bytes a pixel, rows top
/// first.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Picture {
    /// Width in pixels.
    pub width: u32,
    /// Height in pixels.
    pub height: u32,
    /// The pixels.
    pub rgba: Arc<[u8]>,
}

impl Picture {
    /// A picture, if `rgba` holds exactly `width` × `height` pixels.
    #[must_use]
    pub fn new(width: u32, height: u32, rgba: impl Into<Arc<[u8]>>) -> Option<Self> {
        let rgba = rgba.into();
        (pixel_bytes(width, height) == Some(rgba.len()) && width > 0 && height > 0).then_some(
            Self {
                width,
                height,
                rgba,
            },
        )
    }
}

/// One layer of a frame: a picture placed by the second half of a clip
/// transform (scale, rotation, opacity and position; crop and anchor were
/// applied when the picture was made) and blended with `blend`.
#[derive(Clone, Debug, PartialEq)]
pub struct Layer {
    /// The layer's picture.
    pub picture: Picture,
    /// Where and how it sits on the canvas.
    pub transform: ClipTransform,
    /// How it combines with the layers beneath.
    pub blend: BlendMode,
}

/// One frame: layers stacked bottom first over opaque black.
#[derive(Clone, Debug, PartialEq)]
pub struct FramePlan {
    /// Canvas width in pixels.
    pub width: u32,
    /// Canvas height in pixels.
    pub height: u32,
    /// The layers, bottom first.
    pub layers: Vec<Layer>,
}

/// Why a frame could not be rendered.
#[derive(Debug, Error)]
pub enum GpuError {
    /// The machine has no usable GPU adapter.
    #[error("no GPU adapter: {0}")]
    NoAdapter(String),
    /// The adapter refused to open a device.
    #[error("no GPU device: {0}")]
    NoDevice(String),
    /// The device was lost (driver reset, GPU removed); open a new renderer
    /// or render on the CPU.
    #[error("the GPU device was lost")]
    DeviceLost,
    /// The frame needs more than the device allows, or more than its
    /// integer arithmetic can hold; render it on the CPU.
    #[error("too large for the GPU: {0}")]
    TooLarge(String),
    /// The canvas or a picture has no pixels, or the wrong number of bytes.
    #[error("the frame plan is invalid: {0}")]
    InvalidPlan(&'static str),
    /// The GPU reported an error while rendering.
    #[error("GPU error: {0}")]
    Gpu(String),
}

/// The byte length of a `width` × `height` RGBA picture.
fn pixel_bytes(width: u32, height: u32) -> Option<usize> {
    usize::try_from(u64::from(width) * u64::from(height) * 4).ok()
}

/// Opaque black, `width` × `height`.
fn black(width: u32, height: u32) -> Result<Vec<u8>, GpuError> {
    let bytes = pixel_bytes(width, height).ok_or(GpuError::InvalidPlan("canvas too large"))?;
    Ok([0, 0, 0, u8::MAX].repeat(bytes / 4))
}

fn check(plan: &FramePlan) -> Result<(), GpuError> {
    if plan.width == 0 || plan.height == 0 {
        return Err(GpuError::InvalidPlan("the canvas has no pixels"));
    }
    for layer in &plan.layers {
        if Picture::new(
            layer.picture.width,
            layer.picture.height,
            Arc::clone(&layer.picture.rgba),
        )
        .is_none()
        {
            return Err(GpuError::InvalidPlan(
                "a picture's bytes do not match its size",
            ));
        }
    }
    Ok(())
}

/// Renders `plan` on the CPU: the reference the GPU is held to, and the
/// fallback when there is no GPU. Returns the canvas's RGBA bytes.
///
/// # Errors
///
/// [`GpuError::InvalidPlan`] for an empty canvas or a malformed picture.
pub fn render_cpu(plan: &FramePlan) -> Result<Vec<u8>, GpuError> {
    check(plan)?;
    let mut canvas = black(plan.width, plan.height)?;
    let size = |value: u32| usize::try_from(value).map_err(|_| GpuError::InvalidPlan("size"));
    let canvas_size = (size(plan.width)?, size(plan.height)?);
    for layer in &plan.layers {
        let placed = prism_render::place_clip_layer(
            &layer.picture.rgba,
            (size(layer.picture.width)?, size(layer.picture.height)?),
            layer.transform,
            canvas_size,
        );
        prism_compositor::composite_rgba8(&mut canvas, &placed, layer.blend)
            .map_err(|error| GpuError::Gpu(error.to_string()))?;
    }
    Ok(canvas)
}
