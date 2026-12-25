//! Program playback on the GPU (`docs/QUESTIONS.md`, "GPU rendering
//! (#509)", part 2).
//!
//! With View › GPU Rendering on, playback stacks every visible video track,
//! not only the top clip. Each track's clip streams continuously from its
//! own `FFmpeg` decoder as a layer (crop, fit, effects and anchor; or, for
//! a clip with no transform, the fitted picture on black, as the CPU path
//! decodes it), and `prism-gpu` places, blends and mixes the layers into the
//! texture the Program monitor shows, sharing egui's wgpu device, with no
//! readback unless the scopes need the pixels. Titles and captions are drawn
//! on a transparent layer laid on top.
//!
//! Frames the GPU path cannot draw as export does fall back to the CPU
//! path: an adjustment layer (its effects run over the stack beneath),
//! effect keyframes or a held frame (decoded still frame by still frame), a
//! nested sequence. Paused frames stay on the CPU path, which renders each
//! layer's transform with `FFmpeg` as export does and feeds the scopes, the
//! eyedropper and Colour Match. When the GPU fails, the same plan is drawn
//! on the CPU and later frames use the CPU path.

use super::playback_resolution::PreviewScale;
use super::preview_dissolve::dissolve_on_track;
use crate::stream_preview::{ClipLook, StreamControl, StreamPreview};
use prism_gpu::{FramePlan, GpuError, GpuRenderer, Layer, Picture, Transition, wgpu};
use prism_project::{
    ClipBlendMode, ClipTransform, MediaAsset, Project, Sequence, SequenceCanvas, Title, TitleStyle,
    TrackKind, TransitionKind, TransitionSettings,
};
use prism_timeline::RationalTime;
use std::path::PathBuf;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

/// The Program monitor's GPU: the renderer on egui's device and the texture
/// it draws playback frames into.
pub(crate) struct ProgramGpu {
    renderer: GpuRenderer,
    texture: Mutex<Option<wgpu::Texture>>,
    /// Bumped each time the texture is replaced, so the window registers
    /// the new one.
    version: AtomicU64,
    /// Why the GPU stopped drawing, once it has.
    failure: Mutex<Option<String>>,
}

impl std::fmt::Debug for ProgramGpu {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("ProgramGpu")
            .field("failure", &self.failure())
            .finish_non_exhaustive()
    }
}

impl ProgramGpu {
    /// The Program GPU on `device`, egui's.
    ///
    /// # Errors
    ///
    /// When the device cannot build the renderer's shaders.
    pub(crate) fn new(device: wgpu::Device, queue: wgpu::Queue) -> Result<Self, GpuError> {
        Ok(Self {
            renderer: GpuRenderer::with_device(device, queue)?,
            texture: Mutex::new(None),
            version: AtomicU64::new(0),
            failure: Mutex::new(None),
        })
    }

    /// The device frames are drawn with.
    pub(crate) fn device(&self) -> &wgpu::Device {
        self.renderer.device()
    }

    /// The texture holding the last frame and its version, if one was drawn.
    pub(crate) fn texture(&self) -> Option<(wgpu::Texture, u64)> {
        let texture = self.texture.lock().ok()?.clone()?;
        Some((texture, self.version.load(Ordering::Acquire)))
    }

    /// Why the GPU stopped drawing, once it has.
    pub(crate) fn failure(&self) -> Option<String> {
        self.failure.lock().ok().and_then(|failure| failure.clone())
    }

    /// Whether frames can still be drawn on the GPU.
    pub(crate) fn working(&self) -> bool {
        self.failure().is_none() && !self.renderer.is_lost()
    }

    /// Draws `plan` into the display texture (a new one when the size
    /// changes); with `read_back`, also returns the pixels. On failure the
    /// GPU is retired and the error returned.
    pub(super) fn show(
        &self,
        plan: &FramePlan,
        read_back: bool,
    ) -> Result<Option<Vec<u8>>, GpuError> {
        let result = self
            .texture_for(plan.width, plan.height)
            .and_then(|texture| self.renderer.render_to_texture(plan, &texture, read_back));
        if let Err(error) = &result
            && let Ok(mut failure) = self.failure.lock()
        {
            failure.get_or_insert_with(|| error.to_string());
        }
        result
    }

    fn texture_for(&self, width: u32, height: u32) -> Result<wgpu::Texture, GpuError> {
        let mut current = self
            .texture
            .lock()
            .map_err(|_| GpuError::Gpu("the Program texture lock was poisoned".to_owned()))?;
        if let Some(texture) = current
            .as_ref()
            .filter(|texture| (texture.width(), texture.height()) == (width, height))
        {
            return Ok(texture.clone());
        }
        let texture = self.device().create_texture(&wgpu::TextureDescriptor {
            label: Some("Program monitor"),
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::STORAGE_BINDING | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        });
        *current = Some(texture.clone());
        self.version.fetch_add(1, Ordering::AcqRel);
        Ok(texture)
    }
}

/// One continuously decoded picture: what its stream decodes and where the
/// GPU puts it.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct StreamedPicture {
    pub(super) path: PathBuf,
    pub(super) time: RationalTime,
    /// Rate at which the decoder steps through the source.
    pub(super) frame_rate: RationalTime,
    /// What the stream decodes: the layer (crop, fit, effects, anchor), or
    /// for a clip with no transform the fitted picture on black.
    pub(super) look: ClipLook,
    /// The second half of the transform, applied on the GPU.
    pub(super) transform: ClipTransform,
}

impl StreamedPicture {
    /// The picture for a clip whose transform without keyframes is `fixed`
    /// and at this frame `now`.
    fn new(
        (path, time, frame_rate): (PathBuf, RationalTime, RationalTime),
        (fixed, now): (ClipTransform, ClipTransform),
        moving: bool,
        (effects, pin): (String, Option<[f32; 8]>),
    ) -> Self {
        if fixed == ClipTransform::default() && !moving {
            // Decoded as export draws it: fitted, centred on opaque black,
            // on whichever track it is.
            return Self {
                path,
                time,
                frame_rate,
                look: ClipLook {
                    transform: fixed,
                    effects,
                    motion: None,
                    pin,
                },
                transform: ClipTransform::default(),
            };
        }
        Self {
            path,
            time,
            frame_rate,
            look: ClipLook {
                transform: fixed,
                effects,
                motion: Some(now),
                pin,
            },
            transform: now,
        }
    }
}

/// One track's layer during GPU playback.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct PlaybackLayer {
    pub(super) picture: StreamedPicture,
    pub(super) mode: ClipBlendMode,
    /// Inside a transition: the incoming clip, the progress, and how they
    /// mix.
    pub(super) transition: Option<(StreamedPicture, f32, TransitionKind, TransitionSettings)>,
}

/// A frame of GPU playback to draw.
#[derive(Clone, Debug)]
pub(super) struct GpuFrame {
    pub(super) layers: Vec<PlaybackLayer>,
    pub(super) titles: Vec<(Title, TitleStyle)>,
    pub(super) timeline_time: RationalTime,
    pub(super) canvas: SequenceCanvas,
    /// Also read the pixels back (the scopes are showing).
    pub(super) read_back: bool,
}

/// Every visible track's layer at `time` for GPU playback, bottom first;
/// `None` when the frame needs the CPU path (see the module notes).
#[allow(clippy::too_many_arguments)]
pub(super) fn playback_layers(
    project: &Project,
    sequence: &Sequence,
    time: RationalTime,
    mut media_path: impl FnMut(&MediaAsset) -> PathBuf,
    mut length: impl FnMut(&MediaAsset) -> Option<RationalTime>,
    frame: RationalTime,
    sequence_rate: RationalTime,
    scale: PreviewScale,
) -> Option<Vec<PlaybackLayer>> {
    let mut layers = Vec::new();
    for track in sequence
        .tracks
        .iter()
        .filter(|track| track.visible && track.kind == TrackKind::Video)
    {
        if let Some(dissolve) = dissolve_on_track(
            project,
            sequence,
            track,
            time,
            &mut media_path,
            &mut length,
            frame,
            scale,
        ) {
            if dissolve.animated_effects {
                return None;
            }
            let blend = dissolve.blend;
            layers.push(PlaybackLayer {
                picture: StreamedPicture::new(
                    (
                        dissolve.outgoing_path,
                        dissolve.outgoing_time,
                        dissolve.outgoing_frame_rate,
                    ),
                    (
                        dissolve.outgoing_static_transform,
                        dissolve.outgoing_transform,
                    ),
                    dissolve.outgoing_animated,
                    (dissolve.outgoing_effects, None),
                ),
                mode: dissolve.mode,
                transition: Some((
                    StreamedPicture::new(
                        (blend.path, blend.time, blend.frame_rate),
                        (blend.static_transform, blend.transform),
                        blend.animated,
                        (blend.effects, None),
                    ),
                    blend.weight,
                    blend.kind,
                    blend.settings,
                )),
            });
            continue;
        }
        let Some(clip) = track.clips.iter().find(|clip| {
            clip.timeline_end()
                .is_ok_and(|end| clip.timeline_start <= time && time < end)
        }) else {
            continue;
        };
        layers.push(clip_layer(
            project,
            sequence,
            clip,
            time,
            &mut media_path,
            (sequence_rate, scale),
        )?);
    }
    Some(layers)
}

/// `clip`'s layer at `time`; `None` when it needs the CPU path.
fn clip_layer(
    project: &Project,
    sequence: &Sequence,
    clip: &prism_project::Clip,
    time: RationalTime,
    media_path: &mut impl FnMut(&MediaAsset) -> PathBuf,
    (sequence_rate, scale): (RationalTime, PreviewScale),
) -> Option<PlaybackLayer> {
    let asset = project.media.get(&clip.media_id)?;
    let local = time.checked_sub(clip.timeline_start).ok()?;
    let speed = project.clip_speed_at(clip, local);
    if project.is_adjustment_media(clip.media_id)
        || project.has_effect_keyframes(clip.id)
        || project.clip_hold(clip.id).is_some()
        || speed.is_zero()
    {
        return None;
    }
    let path = media_path(asset);
    if super::nest_ui::is_nest_path(&path.to_string_lossy()) {
        return None;
    }
    let source_time = clip
        .source_start
        .checked_add(project.clip_source_offset(clip, local)?)
        .ok()?;
    // A last corner pin is drawn by Prism on each decoded picture, not by
    // the decoder's `geq` (#546).
    let evaluated = project.evaluate_clip_effects(clip, local);
    let (pin, effects) = match prism_render::native_corner_pin(&evaluated) {
        Some((corners, before)) => (Some(corners), before),
        None => (None, evaluated),
    };
    let effects = prism_render::ffmpeg_preview_effect_filters(
        &effects,
        scale.effect_scale(),
        project.luts(),
        "fx",
    );
    Some(PlaybackLayer {
        picture: StreamedPicture::new(
            (
                path,
                source_time,
                super::preview::source_frame_rate(sequence_rate, speed),
            ),
            (
                scale.transform(clip.transform),
                scale.transform(super::preview::picture_transform(
                    project,
                    sequence.id,
                    clip,
                    local,
                    source_time,
                )),
            ),
            super::preview::moves_every_frame(project, clip),
            (effects, pin),
        ),
        mode: project.clip_blend_mode(clip.id),
        transition: None,
    })
}

/// The worker's open decoders, one per streamed picture, kept from frame to
/// frame while each can serve the next.
#[derive(Default)]
pub(super) struct Streams(Vec<StreamPreview>);

impl Streams {
    /// Closes every decoder.
    pub(super) fn clear(&mut self) {
        self.0.clear();
    }

    /// Decodes `frame`'s pictures, reusing the decoders that can serve them
    /// and closing the rest.
    fn pictures(
        &mut self,
        frame: &GpuFrame,
        control: &StreamControl,
        cancelled: &AtomicBool,
    ) -> Result<Vec<(Picture, Option<Picture>)>, String> {
        let mut open = std::mem::take(&mut self.0);
        let mut pictures = Vec::with_capacity(frame.layers.len());
        for layer in &frame.layers {
            let main = self.picture(&mut open, &layer.picture, frame.canvas, control, cancelled)?;
            let incoming = match &layer.transition {
                Some((incoming, ..)) => {
                    Some(self.picture(&mut open, incoming, frame.canvas, control, cancelled)?)
                }
                None => None,
            };
            pictures.push((main, incoming));
        }
        Ok(pictures)
    }

    fn picture(
        &mut self,
        open: &mut Vec<StreamPreview>,
        wanted: &StreamedPicture,
        canvas: SequenceCanvas,
        control: &StreamControl,
        cancelled: &AtomicBool,
    ) -> Result<Picture, String> {
        let reusable = |stream: &StreamPreview| {
            stream.reusable(
                &wanted.path,
                wanted.time,
                wanted.frame_rate,
                wanted.look.clone(),
                canvas,
            )
        };
        let mut stream = match open.iter().position(reusable) {
            Some(index) => open.swap_remove(index),
            None => StreamPreview::open(
                &wanted.path,
                wanted.time,
                wanted.frame_rate,
                wanted.look.clone(),
                canvas,
                &super::media_tool("ffmpeg"),
                &super::media_tool("ffprobe"),
                control.clone(),
                cancelled,
            )?,
        };
        // Past the end of the media (a held transition frame) the last
        // decoded frame repeats.
        let decoded = stream
            .frame(wanted.time)
            .or_else(|error| stream.last_frame().ok_or(error))
            .map(|(frame, _)| frame);
        self.0.push(stream);
        let decoded = decoded?;
        Picture::new(decoded.width, decoded.height, decoded.rgba)
            .ok_or_else(|| "The decoder returned an empty picture".to_owned())
    }
}

/// `frame` as a plan for `pictures`, with the titles on a transparent layer
/// on top.
pub(super) fn plan(
    frame: &GpuFrame,
    pictures: Vec<(Picture, Option<Picture>)>,
) -> Result<FramePlan, String> {
    let mut layers: Vec<Layer> = frame
        .layers
        .iter()
        .zip(pictures)
        .map(|(layer, (picture, incoming))| {
            let mut planned = Layer::new(
                picture,
                layer.picture.transform,
                super::preview_layers::compositor_mode(layer.mode),
            );
            if let (Some((streamed, progress, kind, settings)), Some(incoming)) =
                (&layer.transition, incoming)
            {
                planned.transition = Some(Box::new(Transition {
                    incoming,
                    transform: streamed.transform,
                    colour: None,
                    progress: *progress,
                    kind: *kind,
                    settings: *settings,
                }));
            }
            planned
        })
        .collect();
    if !frame.titles.is_empty() {
        let (width, height) = (frame.canvas.width, frame.canvas.height);
        let bytes = usize::try_from(u64::from(width) * u64::from(height) * 4)
            .map_err(|error| error.to_string())?;
        let mut rgba = vec![0; bytes];
        let titles: Vec<(&Title, TitleStyle)> = frame
            .titles
            .iter()
            .map(|(title, style)| (title, style.clone()))
            .collect();
        prism_render::render_styled_titles_rgba8(
            &mut rgba,
            width,
            height,
            &titles,
            frame.timeline_time,
        )
        .map_err(|error| error.to_string())?;
        if rgba.chunks_exact(4).any(|pixel| pixel[3] != 0) {
            let picture = Picture::new(width, height, rgba)
                .ok_or_else(|| "The title layer is empty".to_owned())?;
            layers.push(Layer::new(
                picture,
                ClipTransform::default(),
                prism_gpu::BlendMode::Normal,
            ));
        }
    }
    Ok(FramePlan {
        width: frame.canvas.width,
        height: frame.canvas.height,
        layers,
    })
}

/// A drawn frame: its size, its pixels when they were read back or drawn
/// on the CPU, and whether it is in the GPU's texture.
pub(super) struct Drawn {
    pub(super) frame: prism_media::DecodedVideoFrame,
    pub(super) on_gpu: bool,
}

/// Decodes and draws `frame`: on `gpu` while it works, else on the CPU.
pub(super) fn draw(
    streams: &mut Streams,
    frame: &GpuFrame,
    gpu: Option<&ProgramGpu>,
    control: &StreamControl,
    cancelled: &AtomicBool,
) -> Result<Drawn, String> {
    if !control.active() {
        return Err("Video playback stopped".to_owned());
    }
    let pictures = streams.pictures(frame, control, cancelled)?;
    let plan = plan(frame, pictures)?;
    let (width, height) = (plan.width, plan.height);
    if let Some(gpu) = gpu.filter(|gpu| gpu.working())
        && let Ok(pixels) = gpu.show(&plan, frame.read_back)
    {
        return Ok(Drawn {
            frame: prism_media::DecodedVideoFrame {
                width,
                height,
                rgba: pixels.unwrap_or_default(),
            },
            on_gpu: true,
        });
    }
    let rgba = prism_gpu::render_cpu(&plan).map_err(|error| error.to_string())?;
    Ok(Drawn {
        frame: prism_media::DecodedVideoFrame {
            width,
            height,
            rgba,
        },
        on_gpu: false,
    })
}

impl super::NativeExportRuntime {
    /// Requests the GPU playback frame at `time` when GPU rendering is on
    /// and can draw it. Returns whether it did.
    pub(super) fn request_gpu_playback(
        &self,
        project: &Project,
        sequence: &Sequence,
        target: &super::preview::ProgramPreviewTarget,
        time: RationalTime,
    ) -> bool {
        if !self.gpu_rendering.get()
            || !self
                .program_preview
                .program_gpu()
                .is_some_and(|gpu| gpu.working())
        {
            return false;
        }
        let scale = project
            .sequence_canvas(sequence.id)
            .map_or(PreviewScale::FULL, |canvas| {
                PreviewScale::between(canvas, target.canvas)
            });
        let Some(layers) = playback_layers(
            project,
            sequence,
            time,
            |asset| self.program_media_path(project, asset),
            |asset| self.source_length_cached(&asset.source_path),
            self.frame_duration(),
            self.frame_rate(),
            scale,
        ) else {
            return false;
        };
        let read_back = self
            .program_pixels_wanted
            .get()
            .is_some_and(|asked| asked.elapsed() < std::time::Duration::from_millis(500));
        self.program_preview.request_playback_layers(GpuFrame {
            layers,
            titles: target.titles.clone(),
            timeline_time: target.timeline_time,
            canvas: target.canvas,
            read_back,
        });
        true
    }

    /// While playing, requests the frame as several layers when it needs
    /// them: every track on the GPU, else a transition the CPU path mixes.
    /// Returns whether it did.
    pub(super) fn request_playing_layers(
        &self,
        project: Option<&Project>,
        sequence: Option<&Sequence>,
        target: &super::preview::ProgramPreviewTarget,
        time: RationalTime,
    ) -> bool {
        let (true, Some(project), Some(sequence)) = (self.playing.get(), project, sequence) else {
            return false;
        };
        self.request_gpu_playback(project, sequence, target, time)
            || self.request_dissolve_while_playing(project, sequence, target, time)
    }

    /// Notes that something needs the Program frame's pixels (the scopes),
    /// so GPU playback reads them back for the next half second.
    pub(super) fn want_program_pixels(&self) {
        self.program_pixels_wanted
            .set(Some(std::time::Instant::now()));
    }

    /// Says once that the GPU stopped and playback moved to the CPU.
    pub(super) fn report_gpu_failure(&self, ui: &super::PrismStudio) {
        if self.gpu_failure_reported.get() {
            return;
        }
        if let Some(failure) = self
            .program_preview
            .program_gpu()
            .and_then(|gpu| gpu.failure())
        {
            self.gpu_failure_reported.set(true);
            ui.set_feedback(
                format!("GPU rendering stopped ({failure}) · Program playback uses the CPU").into(),
            );
        }
    }

    /// View › GPU Rendering: turns it on or off and keeps the choice.
    pub(super) fn toggle_gpu_rendering(&self, ui: &super::PrismStudio) {
        let on = !self.gpu_rendering.get();
        self.gpu_rendering.set(on);
        if let Some(store) = crate::gpu_setting::default_store()
            && let Err(error) = crate::gpu_setting::save(&store, on)
        {
            ui.set_feedback(format!("Could not save the GPU setting: {error}").into());
        }
        if !on {
            ui.set_program_on_gpu(false);
        }
        ui.set_feedback(
            if on {
                "GPU rendering on · playback stacks every track on the GPU"
            } else {
                "GPU rendering off · playback shows the top clip, decoded on the CPU"
            }
            .into(),
        );
        self.seek_time(ui, self.playhead.get());
    }

    /// Whether View › GPU Rendering can be turned on: the window has a GPU
    /// that still works.
    pub(super) fn gpu_available(&self) -> bool {
        self.program_preview
            .program_gpu()
            .is_some_and(|gpu| gpu.working())
    }
}
