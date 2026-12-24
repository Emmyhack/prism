//! The wgpu renderer: three compute passes a layer (scale, rotate, then
//! place and blend onto the canvas), all on storage buffers of packed RGBA
//! so every step can follow the CPU's integer arithmetic.

use crate::{FramePlan, GpuError, Layer, black, check};
use prism_compositor::BlendMode;
use std::borrow::Cow;
use std::future::Future;
use std::pin::pin;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::task::{Context, Poll, Waker};
use wgpu::util::DeviceExt as _;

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

/// Renders [`FramePlan`]s on a wgpu device.
pub struct GpuRenderer {
    device: wgpu::Device,
    queue: wgpu::Queue,
    scale: wgpu::ComputePipeline,
    rotate: wgpu::ComputePipeline,
    stack: wgpu::ComputePipeline,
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
        Ok(Self::with_device(device, queue))
    }

    /// A renderer on an existing device, such as the window's.
    #[must_use]
    pub fn with_device(device: wgpu::Device, queue: wgpu::Queue) -> Self {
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
        Self {
            scale: pipeline("prism-gpu scale", include_str!("shaders/scale.wgsl")),
            rotate: pipeline("prism-gpu rotate", include_str!("shaders/rotate.wgsl")),
            stack: pipeline("prism-gpu stack", include_str!("shaders/stack.wgsl")),
            device,
            queue,
            lost,
        }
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
        check(plan)?;
        if self.is_lost() {
            return Err(GpuError::DeviceLost);
        }
        let memory = self.device.push_error_scope(wgpu::ErrorFilter::OutOfMemory);
        let validation = self.device.push_error_scope(wgpu::ErrorFilter::Validation);
        let result = self.encode_and_read(plan);
        let invalid = block_on(validation.pop());
        let exhausted = block_on(memory.pop());
        if self.is_lost() {
            return Err(GpuError::DeviceLost);
        }
        if let Some(error) = invalid.or(exhausted) {
            return Err(GpuError::Gpu(error.to_string()));
        }
        result
    }

    fn storage(&self, label: &str, bytes: &[u8]) -> wgpu::Buffer {
        self.device
            .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some(label),
                contents: bytes,
                usage: wgpu::BufferUsages::STORAGE
                    | wgpu::BufferUsages::COPY_SRC
                    | wgpu::BufferUsages::COPY_DST,
            })
    }

    fn uniform(&self, bytes: &[u8]) -> wgpu::Buffer {
        self.device
            .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("prism-gpu params"),
                contents: bytes,
                usage: wgpu::BufferUsages::UNIFORM,
            })
    }

    fn empty(&self, label: &str, width: usize, height: usize) -> Result<Surface, GpuError> {
        let size = u64::try_from(width * height * 4)
            .map_err(|_| GpuError::TooLarge("a picture beyond 64 bits".to_owned()))?;
        self.fits(size)?;
        Ok(Surface {
            buffer: self.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some(label),
                size,
                usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC,
                mapped_at_creation: false,
            }),
            width,
            height,
        })
    }

    /// Refuses buffers beyond the device's storage limits.
    fn fits(&self, size: u64) -> Result<(), GpuError> {
        let limits = self.device.limits();
        let most = limits.max_storage_buffer_binding_size.min(limits.max_buffer_size);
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
        layer: &Layer,
        source: Surface,
    ) -> Result<Surface, GpuError> {
        let width = prism_render::scaled_size_of(source.width, layer.transform.scale_x);
        let height = prism_render::scaled_size_of(source.height, layer.transform.scale_y);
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
        let weights: Vec<u8> = weights.iter().flat_map(|weight| weight.to_le_bytes()).collect();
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
        layer: &Layer,
        source: Surface,
    ) -> Result<Surface, GpuError> {
        let Some(steps) = prism_render::rotation_steps(
            source.width,
            source.height,
            f64::from(layer.transform.rotation_degrees).to_radians(),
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

    fn encode_and_read(&self, plan: &FramePlan) -> Result<Vec<u8>, GpuError> {
        let to_usize = |value: u32| usize::try_from(value).unwrap_or(usize::MAX);
        let canvas_size = (to_usize(plan.width), to_usize(plan.height));
        let background = black(plan.width, plan.height)?;
        self.fits(u64::try_from(background.len()).unwrap_or(u64::MAX))?;
        let canvas = self.storage("prism-gpu canvas", &background);
        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor { label: None });
        for layer in &plan.layers {
            self.fits(u64::try_from(layer.picture.rgba.len()).unwrap_or(u64::MAX))?;
            let source = Surface {
                buffer: self.storage("prism-gpu picture", &layer.picture.rgba),
                width: to_usize(layer.picture.width),
                height: to_usize(layer.picture.height),
            };
            let scaled = self.scaled(&mut encoder, layer, source)?;
            let placed = self.rotated(&mut encoder, layer, scaled)?;
            let (left, top) = prism_render::placement_offset(
                canvas_size,
                (placed.width, placed.height),
                (layer.transform.position_x, layer.transform.position_y),
            );
            let faded: Vec<u8> = (0..=u8::MAX)
                .flat_map(|alpha| {
                    u32::from(prism_render::faded_alpha(alpha, layer.transform.opacity))
                        .to_le_bytes()
                })
                .collect();
            let params = self.uniform(&uniform(&[
                u32_field(canvas_size.0)?,
                u32_field(canvas_size.1)?,
                u32_field(placed.width)?,
                u32_field(placed.height)?,
                i32_field(left)?,
                i32_field(top)?,
                blend_index(layer.blend).to_le_bytes(),
                [0; 4],
            ]));
            let faded = self.storage("prism-gpu fade", &faded);
            self.dispatch(
                &mut encoder,
                &self.stack,
                &[&params, &placed.buffer, &faded, &canvas],
                canvas_size,
            )?;
        }
        let size = u64::try_from(background.len()).unwrap_or(u64::MAX);
        let readback = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("prism-gpu readback"),
            size,
            usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        encoder.copy_buffer_to_buffer(&canvas, 0, &readback, 0, size);
        self.queue.submit([encoder.finish()]);
        let slice = readback.slice(..);
        slice.map_async(wgpu::MapMode::Read, |_| {});
        self.device
            .poll(wgpu::PollType::wait_indefinitely())
            .map_err(|error| GpuError::Gpu(error.to_string()))?;
        let bytes = slice.get_mapped_range().to_vec();
        readback.unmap();
        Ok(bytes)
    }
}
