//! The wgpu renderer: three compute passes a layer (scale, rotate, then
//! place and blend onto the canvas), all on storage buffers of packed RGBA
//! so every step can follow the CPU's integer arithmetic.

use crate::{Adjustment, Colour, FramePlan, GpuError, Layer, Picture, Transition, black, check};
use prism_compositor::BlendMode;
use prism_project::ClipTransform;
use std::borrow::Cow;
use std::future::Future;
use std::pin::pin;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::task::{Context, Poll, Waker};

/// Runs a wgpu future to completion; native wgpu resolves them promptly.
fn block_on<T>(future: impl Future<Output = T>) -> T {
    let mut future = pin!(future);
    let mut context = Context::from_waker(Waker::noop());
    loop {
        if let Poll::Ready(value) = future.as_mut().poll(&mut context) {
            return value;
        }
        std::thread::yield_now();
    }
}

/// The 16 × 16 workgroups covering `size` pixels.
fn groups(size: u32) -> u32 {
    size.div_ceil(16)
}

/// Uniform bytes for 32-bit fields.
fn uniform(fields: &[[u8; 4]]) -> Vec<u8> {
    fields.iter().flatten().copied().collect()
}

fn u32_field(value: usize) -> Result<[u8; 4], GpuError> {
    u32::try_from(value)
        .map(u32::to_le_bytes)
        .map_err(|_| GpuError::TooLarge("a size beyond 32 bits".to_owned()))
}

fn i32_field(value: i64) -> Result<[u8; 4], GpuError> {
    i32::try_from(value)
        .map(i32::to_le_bytes)
        .map_err(|_| GpuError::TooLarge("a coordinate beyond 32 bits".to_owned()))
}

const fn blend_index(mode: BlendMode) -> u32 {
    match mode {
        BlendMode::Normal => 0,
        BlendMode::Multiply => 1,
        BlendMode::Screen => 2,
        BlendMode::Additive => 3,
        BlendMode::Overlay => 4,
    }
}

/// A picture on the GPU: its packed pixels and size.
struct Surface {
    buffer: wgpu::Buffer,
    width: usize,
    height: usize,
}

/// A submitted frame's download buffer, and where the result of mapping it
/// arrives.
type Submitted = (
    wgpu::Buffer,
    std::sync::mpsc::Receiver<Result<(), wgpu::BufferAsyncError>>,
);

/// A prepared picture and where it sits on the canvas.
struct Positioned {
    surface: Surface,
    left: i64,
    top: i64,
    /// The opacity's alpha table, 256 `u32`s.
    faded: wgpu::Buffer,
}

/// Renders [`FramePlan`]s on a wgpu device.
pub struct GpuRenderer {
    device: wgpu::Device,
    queue: wgpu::Queue,
    scale: wgpu::ComputePipeline,
    rotate: wgpu::ComputePipeline,
    stack: wgpu::ComputePipeline,
    place: wgpu::ComputePipeline,
    transition: wgpu::ComputePipeline,
    colour: wgpu::ComputePipeline,
    alpha: wgpu::ComputePipeline,
    present: wgpu::ComputePipeline,
    /// Colour tables already on the GPU, most recently used last.
    tables: Mutex<Vec<(Arc<[u8]>, wgpu::Buffer)>>,
    lost: Arc<AtomicBool>,
}

impl GpuRenderer {
    /// A renderer on its own device, on the system's default adapter, with
    /// the adapter's full limits so large frames fit.
    ///
    /// # Errors
    ///
    /// [`GpuError::NoAdapter`] or [`GpuError::NoDevice`] when the machine
    /// has no usable GPU.
    pub fn new() -> Result<Self, GpuError> {
        let instance = wgpu::Instance::default();
        let adapter = block_on(instance.request_adapter(&wgpu::RequestAdapterOptions::default()))
            .map_err(|error| GpuError::NoAdapter(error.to_string()))?;
        let (device, queue) = block_on(adapter.request_device(&wgpu::DeviceDescriptor {
            label: Some("prism-gpu"),
            required_limits: adapter.limits(),
            ..wgpu::DeviceDescriptor::default()
        }))
        .map_err(|error| GpuError::NoDevice(error.to_string()))?;
        Self::with_device(device, queue)
    }

    /// A renderer on an existing device, such as the window's.
    ///
    /// # Errors
    ///
    /// [`GpuError::Gpu`] when the device cannot build the shaders.
    pub fn with_device(device: wgpu::Device, queue: wgpu::Queue) -> Result<Self, GpuError> {
        let scope = device.push_error_scope(wgpu::ErrorFilter::Validation);
        let pipeline = |label: &str, source: &'static str| {
            let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some(label),
                source: wgpu::ShaderSource::Wgsl(Cow::Borrowed(source)),
            });
            device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                label: Some(label),
                layout: None,
                module: &module,
                entry_point: Some("main"),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                cache: None,
            })
        };
        let lost = Arc::new(AtomicBool::new(false));
        let flag = Arc::clone(&lost);
        device.set_device_lost_callback(move |_, _| flag.store(true, Ordering::Release));
        // An error outside a render's error scopes (wgpu's default panics)
        // retires the renderer instead.
        let flag = Arc::clone(&lost);
        device.on_uncaptured_error(Arc::new(move |_| flag.store(true, Ordering::Release)));
        let renderer = Self {
            scale: pipeline("prism-gpu scale", include_str!("shaders/scale.wgsl")),
            rotate: pipeline("prism-gpu rotate", include_str!("shaders/rotate.wgsl")),
            stack: pipeline("prism-gpu stack", include_str!("shaders/stack.wgsl")),
            place: pipeline("prism-gpu place", include_str!("shaders/place.wgsl")),
            transition: pipeline(
                "prism-gpu transition",
                include_str!("shaders/transition.wgsl"),
            ),
            colour: pipeline("prism-gpu colour", include_str!("shaders/colour.wgsl")),
            alpha: pipeline("prism-gpu alpha", include_str!("shaders/alpha.wgsl")),
            present: pipeline("prism-gpu present", include_str!("shaders/present.wgsl")),
            tables: Mutex::new(Vec::new()),
            device,
            queue,
            lost,
        };
        match block_on(scope.pop()) {
            Some(error) => Err(GpuError::Gpu(error.to_string())),
            None => Ok(renderer),
        }
    }

    /// The device the renderer draws with.
    #[must_use]
    pub const fn device(&self) -> &wgpu::Device {
        &self.device
    }

    /// The queue the renderer submits to.
    #[must_use]
    pub const fn queue(&self) -> &wgpu::Queue {
        &self.queue
    }

    /// Whether the device has been lost; a lost renderer only returns
    /// [`GpuError::DeviceLost`].
    #[must_use]
    pub fn is_lost(&self) -> bool {
        self.lost.load(Ordering::Acquire)
    }

    /// Renders `plan` and reads the canvas back: RGBA bytes, rows top first.
    ///
    /// # Errors
    ///
    /// [`GpuError`] for an invalid plan, a frame too large for the device,
    /// a lost device or a GPU error. Render on the CPU instead.
    pub fn render(&self, plan: &FramePlan) -> Result<Vec<u8>, GpuError> {
        self.draw(plan, None, true)?
            .ok_or_else(|| GpuError::Gpu("the frame was never read back".to_owned()))
    }

    /// Renders `plan` into `texture` for display, with no download unless
    /// `read_back` asks for the RGBA bytes too. The texture must be
    /// `Rgba8Unorm`, the plan's size, with `STORAGE_BINDING` usage, and made
    /// on this renderer's device.
    ///
    /// # Errors
    ///
    /// As [`GpuRenderer::render`], and [`GpuError::InvalidPlan`] for a
    /// texture of another size or format.
    pub fn render_to_texture(
        &self,
        plan: &FramePlan,
        texture: &wgpu::Texture,
        read_back: bool,
    ) -> Result<Option<Vec<u8>>, GpuError> {
        if texture.width() != plan.width
            || texture.height() != plan.height
            || texture.format() != wgpu::TextureFormat::Rgba8Unorm
            || !texture
                .usage()
                .contains(wgpu::TextureUsages::STORAGE_BINDING)
        {
            return Err(GpuError::InvalidPlan("the texture does not fit the frame"));
        }
        self.draw(plan, Some(texture), read_back)
    }

    fn draw(
        &self,
        plan: &FramePlan,
        texture: Option<&wgpu::Texture>,
        read_back: bool,
    ) -> Result<Option<Vec<u8>>, GpuError> {
        check(plan)?;
        // Delivers a pending loss.
        let _ = self.device.poll(wgpu::PollType::Poll);
        if self.is_lost() {
            return Err(GpuError::DeviceLost);
        }
        let memory = self.device.push_error_scope(wgpu::ErrorFilter::OutOfMemory);
        let validation = self.device.push_error_scope(wgpu::ErrorFilter::Validation);
        let submitted = self.encode_and_submit(plan, texture, read_back);
        let invalid = block_on(validation.pop());
        let exhausted = block_on(memory.pop());
        if self.is_lost() {
            return Err(GpuError::DeviceLost);
        }
        if let Some(error) = invalid.or(exhausted) {
            return Err(GpuError::Gpu(error.to_string()));
        }
        let Some((download, mapped)) = submitted? else {
            return Ok(None);
        };
        self.device
            .poll(wgpu::PollType::wait_indefinitely())
            .map_err(|error| GpuError::Gpu(error.to_string()))?;
        match mapped.try_recv() {
            Ok(Ok(())) if !self.is_lost() => {}
            Ok(Ok(())) => return Err(GpuError::DeviceLost),
            Ok(Err(error)) => {
                return Err(if self.is_lost() {
                    GpuError::DeviceLost
                } else {
                    GpuError::Gpu(error.to_string())
                });
            }
            Err(_) => return Err(GpuError::Gpu("the frame was never read back".to_owned())),
        }
        let bytes = download.slice(..).get_mapped_range().to_vec();
        download.unmap();
        Ok(Some(bytes))
    }

    /// Writes the finished `canvas` into `texture`.
    fn present(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        canvas: &wgpu::Buffer,
        texture: &wgpu::Texture,
    ) {
        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        let params = self.uniform(&uniform(&[
            texture.width().to_le_bytes(),
            texture.height().to_le_bytes(),
            [0; 4],
            [0; 4],
        ]));
        let group = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: None,
            layout: &self.present.get_bind_group_layout(0),
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: params.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: canvas.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::TextureView(&view),
                },
            ],
        });
        let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
            label: None,
            timestamp_writes: None,
        });
        pass.set_pipeline(&self.present);
        pass.set_bind_group(0, &group, &[]);
        pass.dispatch_workgroups(groups(texture.width()), groups(texture.height()), 1);
    }

    /// A buffer holding `bytes`. Written through the queue rather than
    /// mapped at creation, so a lost device reports an error instead of
    /// panicking.
    fn filled(&self, label: &str, bytes: &[u8], usage: wgpu::BufferUsages) -> wgpu::Buffer {
        let size = u64::try_from(bytes.len().next_multiple_of(4).max(4)).unwrap_or(u64::MAX);
        let buffer = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some(label),
            size,
            usage: usage | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        if bytes.len().is_multiple_of(4) {
            self.queue.write_buffer(&buffer, 0, bytes);
        } else {
            let mut padded = bytes.to_vec();
            padded.resize(bytes.len().next_multiple_of(4), 0);
            self.queue.write_buffer(&buffer, 0, &padded);
        }
        buffer
    }

    fn storage(&self, label: &str, bytes: &[u8]) -> wgpu::Buffer {
        self.filled(
            label,
            bytes,
            wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC,
        )
    }

    fn uniform(&self, bytes: &[u8]) -> wgpu::Buffer {
        self.filled("prism-gpu params", bytes, wgpu::BufferUsages::UNIFORM)
    }

    fn empty(&self, label: &str, width: usize, height: usize) -> Result<Surface, GpuError> {
        let size = u64::try_from(width * height * 4)
            .map_err(|_| GpuError::TooLarge("a picture beyond 64 bits".to_owned()))?;
        self.fits(size)?;
        Ok(Surface {
            buffer: self.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some(label),
                size,
                usage: wgpu::BufferUsages::STORAGE
                    | wgpu::BufferUsages::COPY_SRC
                    | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            }),
            width,
            height,
        })
    }

    /// Refuses buffers beyond the device's storage limits.
    fn fits(&self, size: u64) -> Result<(), GpuError> {
        let limits = self.device.limits();
        let most = limits
            .max_storage_buffer_binding_size
            .min(limits.max_buffer_size);
        if size > most {
            return Err(GpuError::TooLarge(format!(
                "a {size}-byte picture beyond the device's {most}"
            )));
        }
        Ok(())
    }

    fn dispatch(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        pipeline: &wgpu::ComputePipeline,
        buffers: &[&wgpu::Buffer],
        size: (usize, usize),
    ) -> Result<(), GpuError> {
        let layout = pipeline.get_bind_group_layout(0);
        let entries: Vec<wgpu::BindGroupEntry<'_>> = buffers
            .iter()
            .enumerate()
            .map(|(index, buffer)| wgpu::BindGroupEntry {
                binding: u32::try_from(index).unwrap_or(u32::MAX),
                resource: buffer.as_entire_binding(),
            })
            .collect();
        let group = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: None,
            layout: &layout,
            entries: &entries,
        });
        let (width, height) = (
            u32::try_from(size.0).map_err(|_| GpuError::TooLarge("width".to_owned()))?,
            u32::try_from(size.1).map_err(|_| GpuError::TooLarge("height".to_owned()))?,
        );
        let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
            label: None,
            timestamp_writes: None,
        });
        pass.set_pipeline(pipeline);
        pass.set_bind_group(0, &group, &[]);
        pass.dispatch_workgroups(groups(width), groups(height), 1);
        Ok(())
    }

    /// The layer's picture scaled as `scale=iw*sx:ih*sy`.
    fn scaled(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        transform: ClipTransform,
        source: Surface,
    ) -> Result<Surface, GpuError> {
        let width = prism_render::scaled_size_of(source.width, transform.scale_x);
        let height = prism_render::scaled_size_of(source.height, transform.scale_y);
        if (width, height) == (source.width, source.height) {
            return Ok(source);
        }
        let mut taps = Vec::new();
        let mut weights: Vec<f32> = Vec::new();
        for (first, kernel) in prism_render::cubic_taps(source.width, width)
            .into_iter()
            .chain(prism_render::cubic_taps(source.height, height))
        {
            for value in [first, weights.len(), kernel.len(), 0] {
                taps.extend_from_slice(&u32_field(value)?);
            }
            weights.extend(kernel);
        }
        let weights: Vec<u8> = weights
            .iter()
            .flat_map(|weight| weight.to_le_bytes())
            .collect();
        let target = self.empty("prism-gpu scaled", width, height)?;
        let params = self.uniform(&uniform(&[
            u32_field(source.width)?,
            u32_field(source.height)?,
            u32_field(width)?,
            u32_field(height)?,
        ]));
        let (taps, weights) = (
            self.storage("prism-gpu taps", &taps),
            self.storage("prism-gpu weights", &weights),
        );
        self.dispatch(
            encoder,
            &self.scale,
            &[&params, &source.buffer, &taps, &weights, &target.buffer],
            (width, height),
        )?;
        Ok(target)
    }

    /// The picture turned as `rotate=a:ow=rotw(a):oh=roth(a):c=none`.
    fn rotated(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        transform: ClipTransform,
        source: Surface,
    ) -> Result<Surface, GpuError> {
        let Some(steps) = prism_render::rotation_steps(
            source.width,
            source.height,
            f64::from(transform.rotation_degrees).to_radians(),
        ) else {
            return Ok(source);
        };
        // Every coordinate the shader steps through must fit in 32 bits.
        let reach = steps.origin_x.abs().max(steps.origin_y.abs())
            + (steps.width + steps.height) * steps.cos.abs().max(steps.sin.abs());
        i32_field(reach)?;
        let (width, height) = (
            usize::try_from(steps.width).map_err(|_| GpuError::TooLarge("width".to_owned()))?,
            usize::try_from(steps.height).map_err(|_| GpuError::TooLarge("height".to_owned()))?,
        );
        let target = self.empty("prism-gpu rotated", width, height)?;
        let params = self.uniform(&uniform(&[
            i32_field(i64::try_from(source.width).unwrap_or(i64::MAX))?,
            i32_field(i64::try_from(source.height).unwrap_or(i64::MAX))?,
            i32_field(steps.width)?,
            i32_field(steps.height)?,
            i32_field(steps.cos)?,
            i32_field(steps.sin)?,
            i32_field(steps.origin_x)?,
            i32_field(steps.origin_y)?,
        ]));
        self.dispatch(
            encoder,
            &self.rotate,
            &[&params, &source.buffer, &target.buffer],
            (width, height),
        )?;
        Ok(target)
    }

    /// The colour table's GPU copy, uploaded once and kept for the next
    /// few frames.
    fn table(&self, colour: &Colour) -> Result<wgpu::Buffer, GpuError> {
        /// How many tables stay on the GPU (48 MiB each).
        const KEPT: usize = 4;
        let bytes = colour.table.bytes();
        self.fits(u64::try_from(bytes.len()).unwrap_or(u64::MAX))?;
        let mut tables = self
            .tables
            .lock()
            .map_err(|_| GpuError::Gpu("the colour table cache was poisoned".to_owned()))?;
        if let Some(index) = tables.iter().position(|(kept, _)| Arc::ptr_eq(kept, bytes)) {
            let entry = tables.remove(index);
            let buffer = entry.1.clone();
            tables.push(entry);
            return Ok(buffer);
        }
        let buffer = self.storage("prism-gpu colour table", bytes);
        if tables.len() >= KEPT {
            tables.remove(0);
        }
        tables.push((Arc::clone(bytes), buffer.clone()));
        Ok(buffer)
    }

    /// Applies `colour` to `picture` in place.
    fn coloured(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        picture: &Surface,
        colour: &Colour,
    ) -> Result<(), GpuError> {
        let table = self.table(colour)?;
        let params = self.uniform(&uniform(&[
            u32_field(picture.width)?,
            u32_field(picture.height)?,
            colour.area.x.to_le_bytes(),
            colour.area.y.to_le_bytes(),
            colour.area.width.to_le_bytes(),
            colour.area.height.to_le_bytes(),
            [0; 4],
            [0; 4],
        ]));
        let size = (
            usize::try_from(colour.area.width).unwrap_or(usize::MAX),
            usize::try_from(colour.area.height).unwrap_or(usize::MAX),
        );
        self.dispatch(
            encoder,
            &self.colour,
            &[&params, &picture.buffer, &table],
            size,
        )
    }

    /// `picture` scaled and turned by `transform`, with where it sits on a
    /// `canvas`-sized frame and its fade table.
    fn prepared(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        (picture, colour): (&Picture, Option<&Colour>),
        transform: ClipTransform,
        canvas: (usize, usize),
    ) -> Result<Positioned, GpuError> {
        self.fits(u64::try_from(picture.rgba.len()).unwrap_or(u64::MAX))?;
        let source = Surface {
            buffer: self.storage("prism-gpu picture", &picture.rgba),
            width: usize::try_from(picture.width).unwrap_or(usize::MAX),
            height: usize::try_from(picture.height).unwrap_or(usize::MAX),
        };
        if let Some(colour) = colour {
            self.coloured(encoder, &source, colour)?;
        }
        let scaled = self.scaled(encoder, transform, source)?;
        let surface = self.rotated(encoder, transform, scaled)?;
        let (left, top) = prism_render::placement_offset(
            canvas,
            (surface.width, surface.height),
            (transform.position_x, transform.position_y),
        );
        Ok(Positioned {
            faded: self.fade_table(transform.opacity),
            surface,
            left,
            top,
        })
    }

    fn fade_table(&self, opacity: f32) -> wgpu::Buffer {
        let faded: Vec<u8> = (0..=u8::MAX)
            .flat_map(|alpha| u32::from(prism_render::faded_alpha(alpha, opacity)).to_le_bytes())
            .collect();
        self.storage("prism-gpu fade", &faded)
    }

    /// Placement parameters: canvas size, layer size, offsets and `extra`.
    fn placement_params(
        &self,
        canvas: (usize, usize),
        layer: &Positioned,
        extra: u32,
    ) -> Result<wgpu::Buffer, GpuError> {
        Ok(self.uniform(&uniform(&[
            u32_field(canvas.0)?,
            u32_field(canvas.1)?,
            u32_field(layer.surface.width)?,
            u32_field(layer.surface.height)?,
            i32_field(layer.left)?,
            i32_field(layer.top)?,
            extra.to_le_bytes(),
            [0; 4],
        ])))
    }

    /// `layer` laid on a transparent `canvas`-sized frame.
    fn placed_on_clear(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        layer: &Positioned,
        canvas: (usize, usize),
    ) -> Result<Positioned, GpuError> {
        let target = self.empty("prism-gpu placed", canvas.0, canvas.1)?;
        let params = self.placement_params(canvas, layer, 0)?;
        self.dispatch(
            encoder,
            &self.place,
            &[&params, &layer.surface.buffer, &layer.faded, &target.buffer],
            canvas,
        )?;
        Ok(Positioned {
            surface: target,
            left: 0,
            top: 0,
            faded: self.fade_table(1.0),
        })
    }

    /// The layer's picture mixed with `transition`'s, both placed on
    /// transparent `canvas`-sized frames.
    fn transitioned(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        outgoing: &Positioned,
        transition: &Transition,
        canvas: (usize, usize),
    ) -> Result<Positioned, GpuError> {
        let outgoing = self.placed_on_clear(encoder, outgoing, canvas)?;
        let incoming = self.prepared(
            encoder,
            (&transition.incoming, transition.colour.as_ref()),
            transition.transform,
            canvas,
        )?;
        let incoming = self.placed_on_clear(encoder, &incoming, canvas)?;
        let (mode, shares, colour) = match prism_render::mix_shares(
            transition.kind,
            transition.settings,
            transition.progress,
        ) {
            Some((shares, colour)) => (0, shares, colour),
            None if transition.kind.shaped() => (4, [0; 3], [0; 4]),
            None if transition.kind == crate::TransitionKind::Wipe => (1, [0; 3], [0; 4]),
            None if transition.kind == crate::TransitionKind::Push => (2, [0; 3], [0; 4]),
            None => (3, [0; 3], [0; 4]),
        };
        #[allow(clippy::cast_possible_truncation)]
        let weights: Vec<u8> = if mode == 1 {
            prism_render::wipe_weights(canvas, transition.progress, transition.settings)
                .into_iter()
                .flat_map(|weight| (weight as f32).to_le_bytes())
                .collect()
        } else if mode == 4 {
            prism_render::shape_weights(
                canvas,
                transition.progress,
                transition.kind,
                transition.settings.softness,
            )
            .into_iter()
            .flat_map(|weight| (weight as f32).to_le_bytes())
            .collect()
        } else {
            0.0_f32.to_le_bytes().to_vec()
        };
        let direction = transition.settings.direction;
        let entering_low = matches!(
            direction,
            crate::TransitionDirection::Right | crate::TransitionDirection::Down
        );
        let packed = colour[0] | colour[1] << 8 | colour[2] << 16 | colour[3] << 24;
        let params = self.uniform(&uniform(&[
            u32_field(canvas.0)?,
            u32_field(canvas.1)?,
            u32::to_le_bytes(mode),
            u32::to_le_bytes(u32::from(prism_render::moves_horizontally(direction))),
            u32::to_le_bytes(u32::from(entering_low)),
            u32_field(prism_render::moved_by(
                canvas,
                transition.progress,
                direction,
            ))?,
            shares[0].to_le_bytes(),
            shares[1].to_le_bytes(),
            shares[2].to_le_bytes(),
            packed.to_le_bytes(),
            [0; 4],
            [0; 4],
        ]));
        let weights = self.storage("prism-gpu wipe", &weights);
        let target = self.empty("prism-gpu transition", canvas.0, canvas.1)?;
        self.dispatch(
            encoder,
            &self.transition,
            &[
                &params,
                &outgoing.surface.buffer,
                &incoming.surface.buffer,
                &weights,
                &target.buffer,
            ],
            canvas,
        )?;
        Ok(Positioned {
            surface: target,
            left: 0,
            top: 0,
            faded: outgoing.faded,
        })
    }

    /// Lays `layer` over the canvas.
    fn stacked(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        layer: &Layer,
        canvas: (&wgpu::Buffer, (usize, usize)),
    ) -> Result<(), GpuError> {
        let (buffer, size) = canvas;
        let mut positioned = self.prepared(
            encoder,
            (&layer.picture, layer.colour.as_ref()),
            layer.transform,
            size,
        )?;
        if let Some(transition) = &layer.transition {
            positioned = self.transitioned(encoder, &positioned, transition, size)?;
        }
        let params = self.placement_params(size, &positioned, blend_index(layer.blend))?;
        self.dispatch(
            encoder,
            &self.stack,
            &[
                &params,
                &positioned.surface.buffer,
                &positioned.faded,
                buffer,
            ],
            size,
        )
    }

    /// Lays `adjustment` over the canvas: its table applied to a copy of
    /// the canvas, faded and stacked back, or applied in place when the
    /// copy would be opaque.
    fn adjusted(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        adjustment: &Adjustment,
        canvas: (&wgpu::Buffer, (usize, usize)),
    ) -> Result<(), GpuError> {
        let (buffer, size) = canvas;
        let to_u32 = |value: usize| {
            u32::try_from(value).map_err(|_| GpuError::TooLarge("canvas".to_owned()))
        };
        let colour = Colour::whole(adjustment.table.clone(), to_u32(size.0)?, to_u32(size.1)?);
        let whole = Surface {
            buffer: buffer.clone(),
            width: size.0,
            height: size.1,
        };
        if adjustment.mask.is_none() && (adjustment.opacity - 1.0).abs() < f32::EPSILON {
            return self.coloured(encoder, &whole, &colour);
        }
        let copy = self.empty("prism-gpu adjustment", size.0, size.1)?;
        encoder.copy_buffer_to_buffer(buffer, 0, &copy.buffer, 0, buffer.size());
        self.coloured(encoder, &copy, &colour)?;
        if let Some(mask) = &adjustment.mask {
            let coverage = self.storage("prism-gpu mask", &mask.rgba);
            let params = self.uniform(&uniform(&[
                u32_field(size.0)?,
                u32_field(size.1)?,
                [0; 4],
                [0; 4],
            ]));
            self.dispatch(
                encoder,
                &self.alpha,
                &[&params, &copy.buffer, &coverage],
                size,
            )?;
        }
        let graded = Positioned {
            surface: copy,
            left: 0,
            top: 0,
            faded: self.fade_table(adjustment.opacity),
        };
        let params = self.placement_params(size, &graded, blend_index(BlendMode::Normal))?;
        self.dispatch(
            encoder,
            &self.stack,
            &[&params, &graded.surface.buffer, &graded.faded, buffer],
            size,
        )
    }

    /// Encodes `plan`, submits it and asks for the canvas to be mapped:
    /// the download buffer and where the mapping's result arrives.
    fn encode_and_submit(
        &self,
        plan: &FramePlan,
        texture: Option<&wgpu::Texture>,
        read_back: bool,
    ) -> Result<Option<Submitted>, GpuError> {
        let (sender, mapped) = std::sync::mpsc::channel();
        let to_usize = |value: u32| usize::try_from(value).unwrap_or(usize::MAX);
        let canvas_size = (to_usize(plan.width), to_usize(plan.height));
        let background = black(plan.width, plan.height)?;
        self.fits(u64::try_from(background.len()).unwrap_or(u64::MAX))?;
        let canvas = self.storage("prism-gpu canvas", &background);
        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor { label: None });
        let mut adjustments = plan.adjustments.iter().peekable();
        for stacked in 0..=plan.layers.len() {
            if let Some(layer) = stacked.checked_sub(1).map(|index| &plan.layers[index]) {
                self.stacked(&mut encoder, layer, (&canvas, canvas_size))?;
            }
            while let Some(adjustment) = adjustments.next_if(|next| next.beneath == stacked) {
                self.adjusted(&mut encoder, adjustment, (&canvas, canvas_size))?;
            }
        }
        if let Some(texture) = texture {
            self.present(&mut encoder, &canvas, texture);
        }
        if !read_back {
            self.queue.submit([encoder.finish()]);
            return Ok(None);
        }
        let size = u64::try_from(background.len()).unwrap_or(u64::MAX);
        let download = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("prism-gpu download"),
            size,
            usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        encoder.copy_buffer_to_buffer(&canvas, 0, &download, 0, size);
        self.queue.submit([encoder.finish()]);
        download
            .slice(..)
            .map_async(wgpu::MapMode::Read, move |result| {
                let _ = sender.send(result);
            });
        Ok(Some((download, mapped)))
    }
}
