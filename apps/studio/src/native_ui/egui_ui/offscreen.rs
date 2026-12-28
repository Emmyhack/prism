//! Draws Studio's egui interface into a GPU texture with no window and reads
//! the pixels back, for tests and screen checks. Uses eframe's own wgpu; works with the display
//! asleep. Pointer and key events can be fed in frame by frame.

use eframe::egui_wgpu::{self, wgpu};
use std::future::Future;
use std::pin::pin;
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

/// A headless egui context with a GPU renderer.
pub(in crate::native_ui) struct Offscreen {
    pub(in crate::native_ui) ctx: egui::Context,
    device: wgpu::Device,
    queue: wgpu::Queue,
    renderer: std::sync::Arc<egui::mutex::RwLock<egui_wgpu::Renderer>>,
    size: [u32; 2],
    scale: f32,
    /// Seconds since the first frame; each frame is 1/60 s later, so
    /// timed input such as double-clicks behaves as on screen.
    time: f64,
    /// What a screen reader was told in the last frame, once
    /// `enable_accessibility` has been called.
    accessibility: Option<egui::accesskit::TreeUpdate>,
}

const FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;

impl Offscreen {
    /// A `width` × `height` point canvas at `scale` pixels per point.
    pub(in crate::native_ui) fn new(width: u32, height: u32, scale: f32) -> Result<Self, String> {
        let instance = wgpu::Instance::default();
        let adapter = block_on(instance.request_adapter(&wgpu::RequestAdapterOptions::default()))
            .map_err(|error| format!("no GPU adapter: {error}"))?;
        let (device, queue) = block_on(adapter.request_device(&wgpu::DeviceDescriptor::default()))
            .map_err(|error| format!("no GPU device: {error}"))?;
        let renderer = std::sync::Arc::new(egui::mutex::RwLock::new(egui_wgpu::Renderer::new(
            &device,
            FORMAT,
            egui_wgpu::RendererOptions::default(),
        )));
        let ctx = egui::Context::default();
        super::theme::install(&ctx);
        Ok(Self {
            ctx,
            device,
            queue,
            renderer,
            size: [width, height],
            scale,
            time: 0.0,
            accessibility: None,
        })
    }

    /// The device, queue and renderer, for drawing the Program monitor on
    /// the GPU as the window does.
    pub(in crate::native_ui) fn gpu(
        &self,
    ) -> (
        wgpu::Device,
        wgpu::Queue,
        std::sync::Arc<egui::mutex::RwLock<egui_wgpu::Renderer>>,
    ) {
        (
            self.device.clone(),
            self.queue.clone(),
            std::sync::Arc::clone(&self.renderer),
        )
    }

    /// Builds the accessibility tree a screen reader reads, from the next
    /// frame on, as the window does when a screen reader is running.
    pub(in crate::native_ui) fn enable_accessibility(&mut self) {
        self.ctx.enable_accesskit();
    }

    /// The names (labels) a screen reader would announce in the last frame.
    pub(in crate::native_ui) fn accessible_names(&self) -> Vec<String> {
        self.accessibility
            .as_ref()
            .map(|update| {
                update
                    .nodes
                    .iter()
                    .filter_map(|(_, node)| node.label().map(str::to_owned))
                    .collect()
            })
            .unwrap_or_default()
    }

    /// The name of the control a screen reader says has the keyboard focus.
    pub(in crate::native_ui) fn focused_name(&self) -> Option<String> {
        let update = self.accessibility.as_ref()?;
        update
            .nodes
            .iter()
            .find(|(id, _)| *id == update.focus)
            .and_then(|(_, node)| node.label().map(str::to_owned))
    }

    /// Every control a pointer can click that a screen reader cannot name,
    /// as its role and bounds in points, from the last frame.
    pub(in crate::native_ui) fn unnamed_controls(&self) -> Vec<String> {
        let Some(update) = self.accessibility.as_ref() else {
            return Vec::new();
        };
        update
            .nodes
            .iter()
            .filter(|(_, node)| {
                node.supports_action(egui::accesskit::Action::Click)
                    && node.label().is_none_or(str::is_empty)
                    && node.value().is_none_or(str::is_empty)
            })
            .map(|(_, node)| {
                let bounds = node.bounds().unwrap_or_default();
                format!(
                    "{:?} at ({:.0}, {:.0}) {:.0}×{:.0}",
                    node.role(),
                    bounds.x0,
                    bounds.y0,
                    bounds.width(),
                    bounds.height()
                )
            })
            .collect()
    }

    /// The centre, in points, of the first element a screen reader names
    /// `name`, as the last frame laid it out.
    pub(in crate::native_ui) fn accessible_centre(&self, name: &str) -> Option<egui::Pos2> {
        self.accessibility
            .as_ref()?
            .nodes
            .iter()
            .find_map(|(_, node)| {
                let bounds = node.bounds().filter(|_| node.label() == Some(name))?;
                #[allow(clippy::cast_possible_truncation)]
                Some(egui::pos2(
                    f64::midpoint(bounds.x0, bounds.x1) as f32,
                    f64::midpoint(bounds.y0, bounds.y1) as f32,
                ))
            })
    }

    /// How many elements a screen reader names `name`, ignoring case, in
    /// the last frame.
    pub(in crate::native_ui) fn accessible_count(&self, name: &str) -> usize {
        self.accessibility.as_ref().map_or(0, |update| {
            update
                .nodes
                .iter()
                .filter(|(_, node)| {
                    node.label()
                        .is_some_and(|label| label.eq_ignore_ascii_case(name))
                })
                .count()
        })
    }

    /// The request a screen reader sends to move the keyboard focus to the
    /// control named `name` in the last frame.
    pub(in crate::native_ui) fn focus_request(&self, name: &str) -> Option<egui::Event> {
        let (target_node, _) = self
            .accessibility
            .as_ref()?
            .nodes
            .iter()
            .find(|(_, node)| node.label() == Some(name))?;
        Some(egui::Event::AccessKitActionRequest(
            egui::accesskit::ActionRequest {
                action: egui::accesskit::Action::Focus,
                target_node: *target_node,
                target_tree: egui::accesskit::TreeId::ROOT,
                data: None,
            },
        ))
    }

    /// Draws at `width` × `height` points from the next frame.
    pub(in crate::native_ui) fn set_size(&mut self, width: u32, height: u32) {
        self.size = [width, height];
    }

    fn input(&mut self, events: Vec<egui::Event>) -> egui::RawInput {
        self.time += 1.0 / 60.0;
        #[allow(clippy::cast_precision_loss)]
        let points = egui::vec2(self.size[0] as f32, self.size[1] as f32);
        // Keys held during a press, as a window reports them for the frame.
        let modifiers = events
            .iter()
            .rev()
            .find_map(|event| match event {
                egui::Event::PointerButton { modifiers, .. }
                | egui::Event::Key { modifiers, .. } => Some(*modifiers),
                _ => None,
            })
            .unwrap_or_default();
        let mut input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, points)),
            modifiers,
            events,
            focused: true,
            time: Some(self.time),
            ..Default::default()
        };
        if let Some(viewport) = input.viewports.get_mut(&egui::ViewportId::ROOT) {
            viewport.native_pixels_per_point = Some(self.scale);
        }
        input
    }

    /// Runs one frame of `draw` with `events` and returns the picture.
    pub(in crate::native_ui) fn frame(
        &mut self,
        events: Vec<egui::Event>,
        draw: impl FnMut(&mut egui::Ui),
    ) -> Result<egui::ColorImage, String> {
        let input = self.input(events);
        let mut output = self.ctx.run_ui(input, draw);
        if let Some(update) = output.platform_output.accesskit_update.take() {
            self.accessibility = Some(update);
        }
        let jobs = self.ctx.tessellate(output.shapes, output.pixels_per_point);
        for (id, delta) in &output.textures_delta.set {
            self.renderer
                .write()
                .update_texture(&self.device, &self.queue, *id, delta);
        }
        #[allow(
            clippy::cast_possible_truncation,
            clippy::cast_precision_loss,
            clippy::cast_sign_loss
        )]
        let pixels = [
            (self.size[0] as f32 * output.pixels_per_point).round() as u32,
            (self.size[1] as f32 * output.pixels_per_point).round() as u32,
        ];
        let screen = egui_wgpu::ScreenDescriptor {
            size_in_pixels: pixels,
            pixels_per_point: output.pixels_per_point,
        };
        let image = self.render(&jobs, &screen)?;
        for id in &output.textures_delta.free {
            self.renderer.write().free_texture(id);
        }
        Ok(image)
    }

    fn render(
        &mut self,
        jobs: &[egui::ClippedPrimitive],
        screen: &egui_wgpu::ScreenDescriptor,
    ) -> Result<egui::ColorImage, String> {
        let [width, height] = screen.size_in_pixels;
        let extent = wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        };
        let texture = self.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("offscreen"),
            size: extent,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: FORMAT,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
        let mut buffers = self.renderer.write().update_buffers(
            &self.device,
            &self.queue,
            &mut encoder,
            jobs,
            screen,
        );
        {
            let mut pass = encoder
                .begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("offscreen"),
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view: &view,
                        depth_slice: None,
                        resolve_target: None,
                        ops: wgpu::Operations {
                            load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                            store: wgpu::StoreOp::Store,
                        },
                    })],
                    ..Default::default()
                })
                .forget_lifetime();
            self.renderer.read().render(&mut pass, jobs, screen);
        }
        let row = (width * 4).div_ceil(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT)
            * wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
        let readback = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("offscreen readback"),
            size: u64::from(row) * u64::from(height),
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        encoder.copy_texture_to_buffer(
            texture.as_image_copy(),
            wgpu::TexelCopyBufferInfo {
                buffer: &readback,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(row),
                    rows_per_image: Some(height),
                },
            },
            extent,
        );
        buffers.push(encoder.finish());
        self.queue.submit(buffers);
        let slice = readback.slice(..);
        slice.map_async(wgpu::MapMode::Read, |_| {});
        self.device
            .poll(wgpu::PollType::wait_indefinitely())
            .map_err(|error| format!("GPU readback failed: {error}"))?;
        let data = slice.get_mapped_range();
        let (width_px, row_bytes) = (
            usize::try_from(width).map_err(|e| e.to_string())?,
            usize::try_from(row).map_err(|e| e.to_string())?,
        );
        let mut rgba = Vec::with_capacity(width_px * 4 * data.len() / row_bytes.max(1));
        for line in data.chunks_exact(row_bytes) {
            rgba.extend_from_slice(&line[..width_px * 4]);
        }
        drop(data);
        readback.unmap();
        let height_px = usize::try_from(height).map_err(|e| e.to_string())?;
        Ok(egui::ColorImage::from_rgba_unmultiplied(
            [width_px, height_px],
            &rgba,
        ))
    }
}

/// Writes `image` as a binary PPM to `PRISM_UI_SNAPSHOTS/<name>-egui.ppm`
/// when that variable names a folder.
pub(in crate::native_ui) fn snapshot(image: &egui::ColorImage, name: &str) {
    use std::io::Write;
    let Some(folder) = std::env::var_os("PRISM_UI_SNAPSHOTS") else {
        return;
    };
    let path = std::path::Path::new(&folder).join(format!("{name}-egui.ppm"));
    let [width, height] = image.size;
    if let Ok(mut file) = std::fs::File::create(path) {
        let _ = write!(file, "P6\n{width} {height}\n255\n");
        for pixel in &image.pixels {
            let _ = file.write_all(&[pixel.r(), pixel.g(), pixel.b()]);
        }
    }
}
