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
//!
//! Effects that only map each colour to another reach the GPU as a
//! [`ColourTable`]: `FFmpeg` runs them once over every colour, and the GPU
//! looks each pixel up, so they match export exactly. Every other effect is
//! applied by `FFmpeg` before the picture is handed over
//! ([`prism_render::colour_table_start`]).

mod gpu;

pub use gpu::GpuRenderer;
pub use prism_compositor::BlendMode;
pub use wgpu;

pub use prism_project::{TransitionDirection, TransitionKind, TransitionSettings};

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

/// Every 8-bit colour's result under a run of colour-only effects: RGB
/// bytes for colour `(r, g, b)` at `(r + 256 g + 65536 b) * 3`.
///
/// It is made by running the effects' `FFmpeg` filters on
/// [`ColourTable::FFMPEG_SOURCE`], the identity table in that order, and
/// reading the single frame back as `rgb24`. A table is 48 MiB; share one
/// between frames (cloning shares it).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ColourTable {
    rgb: Arc<[u8]>,
}

impl ColourTable {
    /// The `FFmpeg` source of the identity table: `haldclutsrc` at level 16
    /// holds all 16,777,216 colours, red varying fastest, then green, then
    /// blue.
    pub const FFMPEG_SOURCE: &'static str = "haldclutsrc=level=16:rate=1";
    /// A table's length in bytes.
    pub const BYTES: usize = 256 * 256 * 256 * 3;

    /// A table from `FFmpeg`'s `rgb24` frame, if it is the right length.
    #[must_use]
    pub fn from_rgb24(rgb: impl Into<Arc<[u8]>>) -> Option<Self> {
        let rgb = rgb.into();
        (rgb.len() == Self::BYTES).then_some(Self { rgb })
    }

    /// The table that changes nothing.
    #[must_use]
    pub fn identity() -> Self {
        let mut rgb = Vec::with_capacity(Self::BYTES);
        for blue in 0..=u8::MAX {
            for green in 0..=u8::MAX {
                for red in 0..=u8::MAX {
                    rgb.extend_from_slice(&[red, green, blue]);
                }
            }
        }
        Self { rgb: rgb.into() }
    }

    /// `colour`'s result.
    #[must_use]
    pub fn look_up(&self, [red, green, blue]: [u8; 3]) -> [u8; 3] {
        let at = (usize::from(red) + usize::from(green) * 256 + usize::from(blue) * 65_536) * 3;
        [self.rgb[at], self.rgb[at + 1], self.rgb[at + 2]]
    }

    /// The table's bytes.
    #[must_use]
    pub fn bytes(&self) -> &Arc<[u8]> {
        &self.rgb
    }
}

/// A rectangle of a picture, in pixels.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Area {
    /// Left edge.
    pub x: u32,
    /// Top edge.
    pub y: u32,
    /// Width.
    pub width: u32,
    /// Height.
    pub height: u32,
}

/// Colour effects applied to a picture: `table` within `area`, the fitted
/// picture inside any padding that centres its anchor (the effects ran
/// before that padding was added).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Colour {
    /// The effects' table.
    pub table: ColourTable,
    /// Where they apply.
    pub area: Area,
}

impl Colour {
    /// `table` applied to the whole of a `width` × `height` picture.
    #[must_use]
    pub const fn whole(table: ColourTable, width: u32, height: u32) -> Self {
        Self {
            table,
            area: Area {
                x: 0,
                y: 0,
                width,
                height,
            },
        }
    }

    /// `picture` with the table applied within the area.
    fn applied(&self, picture: &Picture) -> Vec<u8> {
        let mut rgba = picture.rgba.to_vec();
        let width = usize::try_from(picture.width).unwrap_or(0);
        let span = |start: u32, length: u32, size: u32| {
            let end = start.saturating_add(length).min(size);
            usize::try_from(start.min(end)).unwrap_or(0)..usize::try_from(end).unwrap_or(0)
        };
        for y in span(self.area.y, self.area.height, picture.height) {
            for x in span(self.area.x, self.area.width, picture.width) {
                let at = (y * width + x) * 4;
                let [red, green, blue] = self.table.look_up([rgba[at], rgba[at + 1], rgba[at + 2]]);
                rgba[at..at + 3].copy_from_slice(&[red, green, blue]);
            }
        }
        rgba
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
    /// Colour effects applied to the picture before it is placed.
    pub colour: Option<Colour>,
    /// A transition into the next clip on the track, mixed in after both
    /// pictures are placed and before the layer is blended.
    pub transition: Option<Box<Transition>>,
}

impl Layer {
    /// A layer with no transition.
    #[must_use]
    pub const fn new(picture: Picture, transform: ClipTransform, blend: BlendMode) -> Self {
        Self {
            picture,
            transform,
            blend,
            colour: None,
            transition: None,
        }
    }
}

/// A transition from a layer's picture to the incoming clip's.
#[derive(Clone, Debug, PartialEq)]
pub struct Transition {
    /// The incoming clip's picture.
    pub incoming: Picture,
    /// Where it sits on the canvas.
    pub transform: ClipTransform,
    /// Its colour effects.
    pub colour: Option<Colour>,
    /// How far through the transition the frame is: 0 at its first frame,
    /// 1 at its end.
    pub progress: f32,
    /// The transition.
    pub kind: TransitionKind,
    /// Its direction and softness.
    pub settings: TransitionSettings,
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
    /// Colour adjustments over the stack, in order of `beneath`.
    pub adjustments: Vec<Adjustment>,
}

/// An adjustment layer's colour grade (`docs/QUESTIONS.md`, "Colour
/// adjustment layers on the GPU (#556)"): once the first `beneath` layers are
/// stacked, `table` is applied to a copy of the whole canvas, which takes
/// `mask`'s alpha when there is one (#562), is faded by `opacity` as
/// `colorchannelmixer` fades it and is laid back over, as the export graph
/// does.
#[derive(Clone, Debug, PartialEq)]
pub struct Adjustment {
    /// How many of the plan's layers it applies to: the layers it sits on.
    pub beneath: usize,
    /// Its effects' table.
    pub table: ColourTable,
    /// Its opacity, 0 to 1.
    pub opacity: f32,
    /// Its masks' coverage as a canvas-sized picture whose alpha is used, or
    /// `None` for the whole canvas.
    pub mask: Option<Picture>,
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

/// Which renderer drew a frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Backend {
    /// The GPU.
    Gpu,
    /// The CPU, because there is no GPU or it failed.
    Cpu,
}

/// Renders frames on the GPU while it works, and on the CPU from the first
/// frame it cannot: no adapter, a lost device or a GPU error. The CPU draws
/// the same pixels to within 2/255 (`tests/parity.rs`), so the switch does
/// not show.
pub struct FrameRenderer {
    gpu: Option<GpuRenderer>,
    /// Why the GPU is not used, once it is not.
    fallback: Option<String>,
}

impl FrameRenderer {
    /// A renderer on the system's GPU, or on the CPU when there is none.
    #[must_use]
    pub fn new() -> Self {
        match GpuRenderer::new() {
            Ok(gpu) => Self::on(gpu),
            Err(error) => Self {
                gpu: None,
                fallback: Some(error.to_string()),
            },
        }
    }

    /// A renderer using `gpu` until it fails.
    #[must_use]
    pub const fn on(gpu: GpuRenderer) -> Self {
        Self {
            gpu: Some(gpu),
            fallback: None,
        }
    }

    /// A renderer that only uses the CPU.
    #[must_use]
    pub fn cpu() -> Self {
        Self {
            gpu: None,
            fallback: Some("the GPU was turned off".to_owned()),
        }
    }

    /// Why frames are drawn on the CPU, if they are.
    #[must_use]
    pub fn fallback(&self) -> Option<&str> {
        self.fallback.as_deref()
    }

    /// Renders `plan`, with the backend that drew it.
    ///
    /// # Errors
    ///
    /// [`GpuError::InvalidPlan`] for a plan neither can draw.
    pub fn render(&mut self, plan: &FramePlan) -> Result<(Vec<u8>, Backend), GpuError> {
        check(plan)?;
        if let Some(gpu) = &self.gpu {
            match gpu.render(plan) {
                Ok(frame) => return Ok((frame, Backend::Gpu)),
                // Too large for this device: this frame only.
                Err(GpuError::TooLarge(_)) => return Ok((render_cpu(plan)?, Backend::Cpu)),
                Err(error) => {
                    self.fallback = Some(error.to_string());
                    self.gpu = None;
                }
            }
        }
        Ok((render_cpu(plan)?, Backend::Cpu))
    }
}

impl Default for FrameRenderer {
    fn default() -> Self {
        Self::new()
    }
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
    let pictures = plan.layers.iter().flat_map(|layer| {
        std::iter::once(&layer.picture).chain(
            layer
                .transition
                .as_deref()
                .map(|transition| &transition.incoming),
        )
    });
    if plan
        .adjustments
        .windows(2)
        .any(|pair| pair[0].beneath > pair[1].beneath)
        || plan
            .adjustments
            .last()
            .is_some_and(|last| last.beneath > plan.layers.len())
    {
        return Err(GpuError::InvalidPlan(
            "the adjustments are out of order or above the stack",
        ));
    }
    if plan.adjustments.iter().any(|adjustment| {
        adjustment.mask.as_ref().is_some_and(|mask| {
            (mask.width, mask.height) != (plan.width, plan.height)
                || Picture::new(mask.width, mask.height, Arc::clone(&mask.rgba)).is_none()
        })
    }) {
        return Err(GpuError::InvalidPlan(
            "an adjustment's mask does not fit the canvas",
        ));
    }
    for picture in pictures {
        if Picture::new(picture.width, picture.height, Arc::clone(&picture.rgba)).is_none() {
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
    let place = |picture: &Picture,
                 colour: Option<&Colour>,
                 transform: ClipTransform|
     -> Result<Vec<u8>, GpuError> {
        let coloured = colour.map(|colour| colour.applied(picture));
        Ok(prism_render::place_clip_layer(
            coloured.as_deref().unwrap_or(&picture.rgba),
            (size(picture.width)?, size(picture.height)?),
            transform,
            canvas_size,
        ))
    };
    let mut adjustments = plan.adjustments.iter().peekable();
    let mut adjust = |canvas: &mut Vec<u8>, stacked: usize| -> Result<(), GpuError> {
        while let Some(adjustment) = adjustments.next_if(|next| next.beneath == stacked) {
            adjusted_cpu(canvas, (plan.width, plan.height), adjustment)?;
        }
        Ok(())
    };
    adjust(&mut canvas, 0)?;
    for (index, layer) in plan.layers.iter().enumerate() {
        let mut placed = place(&layer.picture, layer.colour.as_ref(), layer.transform)?;
        if let Some(transition) = &layer.transition {
            let incoming = place(
                &transition.incoming,
                transition.colour.as_ref(),
                transition.transform,
            )?;
            prism_render::mix_transition(
                &mut placed,
                &incoming,
                canvas_size,
                transition.progress,
                transition.kind,
                transition.settings,
            );
        }
        prism_compositor::composite_rgba8(&mut canvas, &placed, layer.blend)
            .map_err(|error| GpuError::Gpu(error.to_string()))?;
        adjust(&mut canvas, index + 1)?;
    }
    Ok(canvas)
}

/// Lays `adjustment` over `canvas` on the CPU.
fn adjusted_cpu(
    canvas: &mut Vec<u8>,
    (width, height): (u32, u32),
    adjustment: &Adjustment,
) -> Result<(), GpuError> {
    let whole = Colour::whole(adjustment.table.clone(), width, height);
    let picture = Picture::new(width, height, canvas.as_slice())
        .ok_or(GpuError::InvalidPlan("canvas size"))?;
    let mut graded = whole.applied(&picture);
    if let Some(mask) = &adjustment.mask {
        for (pixel, covered) in graded.chunks_exact_mut(4).zip(mask.rgba.chunks_exact(4)) {
            pixel[3] = covered[3];
        }
    } else if (adjustment.opacity - 1.0).abs() < f32::EPSILON {
        *canvas = graded;
        return Ok(());
    }
    for pixel in graded.chunks_exact_mut(4) {
        pixel[3] = prism_render::faded_alpha(pixel[3], adjustment.opacity);
    }
    prism_compositor::composite_rgba8(canvas, &graded, BlendMode::Normal)
        .map_err(|error| GpuError::Gpu(error.to_string()))
}
