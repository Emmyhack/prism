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
//! A picture whose look changes every frame (effect keyframes) or that
//! holds one frame (a frame hold or a time-remap freeze) cannot stream: it
//! is decoded one frame at a time, as export draws such a clip, and the
//! frames to come are decoded ahead on a few threads (#552). A held frame
//! is decoded once while it stays on screen.
//!
//! An adjustment layer that is a colour grade (#556), perhaps within masks
//! (#562), is a colour table, and a coverage picture, applied over the
//! layers beneath it, each built by `FFmpeg` on a thread of its own; a
//! keyframed grade has a table (or mask) per frame, and the coming frames'
//! are built ahead.
//!
//! Frames the GPU path cannot draw as export does fall back to the CPU
//! path: an adjustment layer with more than a colour grade (blur, masks and
//! the like run over the stack beneath) and a nested sequence. Paused frames stay on the CPU path, which renders each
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
    /// Decoded one frame at a time, not streamed: the look changes every
    /// frame, or the picture holds one frame.
    pub(super) still: bool,
}

impl StreamedPicture {
    /// This picture with its frames between source frames made as
    /// `sampling` says (#565).
    fn sampled(mut self, sampling: Option<&'static str>) -> Self {
        self.look.sampling = sampling;
        self
    }

    /// This picture decoded one frame at a time when `still`.
    fn decoded_still(mut self, still: bool) -> Self {
        self.still = still;
        self
    }

    /// Whether a decode of `other` gives this picture.
    fn decodes_as(&self, other: &Self) -> bool {
        self.path == other.path
            && self.time == other.time
            && self.frame_rate == other.frame_rate
            && self.look == other.look
    }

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
                    sampling: None,
                },
                transform: ClipTransform::default(),
                still: false,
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
                sampling: None,
            },
            transform: now,
            still: false,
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

/// An adjustment layer's colour grade during GPU playback (#556): its
/// effects' `FFmpeg` filters, which `prism_export::adjustment_colour_table`
/// turns into a colour table, applied over the first `beneath` layers.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct PlaybackGrade {
    pub(super) beneath: usize,
    pub(super) filters: String,
    /// Its masks' filters (#562), for `prism_export::adjustment_mask`, or
    /// `None` when it covers the whole frame.
    pub(super) mask: Option<String>,
    pub(super) opacity: f32,
}

/// Every visible track's layer at a time, bottom first, and the grades of
/// the adjustment layers among them.
#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct PlaybackStack {
    pub(super) layers: Vec<PlaybackLayer>,
    pub(super) grades: Vec<PlaybackGrade>,
}

/// What the coming frames need made ahead: pictures decoded a frame at a
/// time, colour tables and masks (by their filters).
#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Ahead {
    pub(super) pictures: Vec<StreamedPicture>,
    pub(super) grades: Vec<String>,
    pub(super) masks: Vec<String>,
}

/// A frame of GPU playback to draw.
#[derive(Clone, Debug)]
pub(super) struct GpuFrame {
    pub(super) layers: Vec<PlaybackLayer>,
    pub(super) grades: Vec<PlaybackGrade>,
    pub(super) titles: Vec<(Title, TitleStyle)>,
    pub(super) timeline_time: RationalTime,
    pub(super) canvas: SequenceCanvas,
    /// Also read the pixels back (the scopes are showing).
    pub(super) read_back: bool,
    /// Pictures decoded one frame at a time and colour tables that the
    /// coming frames show, to make ahead.
    pub(super) ahead: Ahead,
}

/// Every visible track's layer at `time` for GPU playback, bottom first,
/// and the colour grades of adjustment layers; `None` when the frame needs
/// the CPU path (see the module notes).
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
) -> Option<PlaybackStack> {
    let mut layers = Vec::new();
    let mut grades = Vec::new();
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
            // Keyframed effects on either side: both sides are decoded a
            // frame at a time with that frame's effects.
            let still = dissolve.animated_effects;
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
                )
                .sampled(dissolve.outgoing_sampling)
                .decoded_still(still),
                mode: dissolve.mode,
                transition: Some((
                    StreamedPicture::new(
                        (blend.path, blend.time, blend.frame_rate),
                        (blend.static_transform, blend.transform),
                        blend.animated,
                        (blend.effects, None),
                    )
                    .sampled(blend.sampling)
                    .decoded_still(still),
                    blend.weight,
                    blend.kind,
                    blend.settings,
                )),
            });
            continue;
        }
        // A disabled clip is not shown (#682).
        let Some(clip) = track.clips.iter().find(|clip| {
            project.clip_enabled(clip.id)
                && clip
                    .timeline_end()
                    .is_ok_and(|end| clip.timeline_start <= time && time < end)
        }) else {
            continue;
        };
        if project.is_adjustment_media(clip.media_id) {
            let local = time.checked_sub(clip.timeline_start).ok()?;
            let opacity = project.evaluate_clip_transform(clip, local).opacity;
            // Anything but a colour grade takes the CPU path. A LUT whose
            // file is offline is bypassed, as preview bypasses it elsewhere.
            let online: std::collections::BTreeMap<_, _> = project
                .luts()
                .iter()
                .filter(|(_, path)| std::path::Path::new(path.as_str()).is_file())
                .map(|(id, path)| (*id, path.clone()))
                .collect();
            let grade = prism_export::adjustment_grade(
                &project.evaluate_clip_effects(clip, local),
                &online,
            )?;
            if !grade.filters.is_empty() && opacity > 0.0 {
                grades.push(PlaybackGrade {
                    beneath: layers.len(),
                    filters: grade.filters,
                    mask: grade.mask,
                    opacity,
                });
            }
            continue;
        }
        layers.push(clip_layer(
            project,
            sequence,
            clip,
            time,
            &mut media_path,
            (sequence_rate, scale),
        )?);
    }
    Some(PlaybackStack { layers, grades })
}

/// What the [`lookahead`] frames after `time` need made ahead, when the
/// frame at `time` has any picture decoded a frame at a time or any grade:
/// `stack_at` gives a later frame's stack.
pub(super) fn made_ahead(
    stack: &PlaybackStack,
    mut stack_at: impl FnMut(RationalTime) -> Option<PlaybackStack>,
    (time, frame): (RationalTime, RationalTime),
) -> Ahead {
    let still = |layer: &PlaybackLayer| {
        layer.picture.still
            || layer
                .transition
                .as_ref()
                .is_some_and(|(incoming, ..)| incoming.still)
    };
    let mut ahead = Ahead::default();
    if !stack.layers.iter().any(still) && stack.grades.is_empty() {
        return ahead;
    }
    for step in 1..=lookahead() {
        let Some(later) = i64::try_from(step)
            .ok()
            .and_then(|step| frame.checked_mul_i64(step).ok())
            .and_then(|offset| time.checked_add(offset).ok())
            .and_then(&mut stack_at)
        else {
            break;
        };
        for layer in later.layers {
            for picture in std::iter::once(layer.picture)
                .chain(layer.transition.map(|(incoming, ..)| incoming))
                .filter(|picture| picture.still)
            {
                if !ahead
                    .pictures
                    .iter()
                    .any(|known: &StreamedPicture| known.decodes_as(&picture))
                {
                    ahead.pictures.push(picture);
                }
            }
        }
        for grade in later.grades {
            if !ahead.grades.contains(&grade.filters) {
                ahead.grades.push(grade.filters);
            }
            if let Some(mask) = grade.mask
                && !ahead.masks.contains(&mask)
            {
                ahead.masks.push(mask);
            }
        }
    }
    ahead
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
    // Through the file at its rate as read (#668).
    let speed = project.file_speed(clip.media_id, project.clip_speed_at(clip, local));
    if project.is_adjustment_media(clip.media_id) {
        return None;
    }
    let path = media_path(asset);
    if super::nest_ui::is_nest_path(&path.to_string_lossy()) {
        return None;
    }
    // A frame hold or a freeze in a time remap shows one frame; keyframed
    // effects change the look every frame. Neither can stream.
    let hold_frame = project.clip_hold(clip.id);
    let held = hold_frame.is_some() || speed.is_zero();
    let still = held || project.has_effect_keyframes(clip.id);
    let source_time = match hold_frame {
        Some(frame) => frame,
        None => clip
            .source_start
            .checked_add(project.clip_source_offset(clip, local)?)
            .ok()?,
    };
    let source_time = project.file_time(clip.media_id, source_time).ok()?;
    let frame_rate = if held {
        sequence_rate
    } else {
        super::preview::source_frame_rate(sequence_rate, speed)
    };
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
            (path, source_time, frame_rate),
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
        )
        .sampled(super::preview::clip_sampling(project, clip, speed, held))
        .decoded_still(still),
        mode: project.clip_blend_mode(clip.id),
        transition: None,
    })
}

/// The worker's open decoders, one per streamed picture, kept from frame to
/// frame while each can serve the next; and the pictures decoded one frame
/// at a time.
#[derive(Default)]
pub(super) struct Streams(Vec<StreamPreview>, Stills, Grades);

/// How many frames ahead pictures decoded a frame at a time are started,
/// and how many such decodes run at once: half the cores, 2 to 6.
fn lookahead() -> usize {
    std::thread::available_parallelism()
        .map_or(2, |cores| cores.get() / 2)
        .clamp(2, 6)
}

/// Pictures decoded one frame at a time, each by its own `FFmpeg` on its
/// own thread: those the coming frames show are started ahead, and a
/// picture is kept while frames still show it (a held frame).
#[derive(Default)]
struct Stills {
    running: Vec<(
        StreamedPicture,
        std::thread::JoinHandle<Result<Picture, String>>,
    )>,
    ready: Vec<(StreamedPicture, Picture)>,
    canvas: Option<SequenceCanvas>,
}

impl Stills {
    fn clear(&mut self) {
        self.ready.clear();
        // Running decodes finish on their own; their pictures are dropped.
        self.running.clear();
        self.canvas = None;
    }

    fn start(&mut self, wanted: &StreamedPicture, canvas: SequenceCanvas) {
        let (path, time, frame_rate, look) = (
            wanted.path.clone(),
            wanted.time,
            wanted.frame_rate,
            wanted.look.clone(),
        );
        let ffmpeg = super::media_tool("ffmpeg");
        let job = std::thread::spawn(move || {
            let frame = crate::stream_preview::still_frame(
                &path,
                (time, frame_rate),
                &look,
                canvas,
                &ffmpeg,
            )?;
            Picture::new(frame.width, frame.height, frame.rgba)
                .ok_or_else(|| "The decoder returned an empty picture".to_owned())
        });
        self.running.push((wanted.clone(), job));
    }

    /// Keeps only what `frame` shows or will show, and starts decoding
    /// what it will show, up to [`lookahead`] decodes at once.
    fn prepare(&mut self, frame: &GpuFrame) {
        if self.canvas != Some(frame.canvas) {
            self.clear();
            self.canvas = Some(frame.canvas);
        }
        let shown: Vec<&StreamedPicture> = frame
            .layers
            .iter()
            .flat_map(|layer| {
                std::iter::once(&layer.picture)
                    .chain(layer.transition.as_ref().map(|(incoming, ..)| incoming))
            })
            .filter(|picture| picture.still)
            .chain(&frame.ahead.pictures)
            .collect();
        let wanted =
            |picture: &StreamedPicture| shown.iter().any(|shown| shown.decodes_as(picture));
        self.ready.retain(|(picture, _)| wanted(picture));
        self.running.retain(|(picture, _)| wanted(picture));
        for picture in shown.iter().copied() {
            if self.running.len() >= lookahead() {
                break;
            }
            let known = self
                .ready
                .iter()
                .map(|(known, _)| known)
                .chain(self.running.iter().map(|(known, _)| known))
                .any(|known| known.decodes_as(picture));
            if !known {
                self.start(picture, frame.canvas);
            }
        }
    }

    /// `wanted`, waiting for its decode, or decoding it now.
    fn picture(
        &mut self,
        wanted: &StreamedPicture,
        canvas: SequenceCanvas,
    ) -> Result<Picture, String> {
        if let Some((_, picture)) = self
            .ready
            .iter()
            .find(|(known, _)| known.decodes_as(wanted))
        {
            return Ok(picture.clone());
        }
        let found = self
            .running
            .iter()
            .position(|(known, _)| known.decodes_as(wanted));
        let index = found.unwrap_or_else(|| {
            self.start(wanted, canvas);
            self.running.len() - 1
        });
        let (picture, job) = self.running.swap_remove(index);
        let decoded = job
            .join()
            .map_err(|_| "The frame decoder stopped".to_owned())??;
        self.ready.push((picture, decoded.clone()));
        Ok(decoded)
    }
}

/// The parts of adjustment layers' grades (#556, #562): colour tables and
/// masks, each built by its own `FFmpeg` on its own thread
/// (`prism_export::GradeBuilds`); those the coming frames use are started
/// ahead, and a part is kept while frames still use it.
#[derive(Default)]
struct Grades {
    parts: Option<(
        prism_export::GradeBuilds<String, prism_gpu::ColourTable>,
        prism_export::GradeBuilds<prism_export::MaskKey, Picture>,
    )>,
}

impl Grades {
    fn clear(&mut self) {
        self.parts = None;
    }

    /// The colour tables and masks of `frame`'s grades, in order, after
    /// starting those the coming frames use.
    fn parts(
        &mut self,
        frame: &GpuFrame,
    ) -> Result<Vec<(prism_gpu::ColourTable, Option<Picture>)>, String> {
        if frame.grades.is_empty() && frame.ahead.grades.is_empty() {
            return Ok(Vec::new());
        }
        let (tables, masks) = self.parts.get_or_insert_with(|| {
            let ffmpeg = super::media_tool("ffmpeg");
            (
                prism_export::GradeBuilds::new(&ffmpeg, |ffmpeg, filters: &String| {
                    prism_export::adjustment_colour_table(ffmpeg, filters)
                }),
                prism_export::GradeBuilds::new(&ffmpeg, prism_export::adjustment_mask),
            )
        });
        let size = |mask: &String| (mask.clone(), frame.canvas.width, frame.canvas.height);
        let mut wanted_tables: Vec<String> = Vec::new();
        let mut wanted_masks: Vec<prism_export::MaskKey> = Vec::new();
        for filters in frame
            .grades
            .iter()
            .map(|grade| &grade.filters)
            .chain(&frame.ahead.grades)
        {
            if !wanted_tables.contains(filters) {
                wanted_tables.push(filters.clone());
            }
        }
        for mask in frame
            .grades
            .iter()
            .filter_map(|grade| grade.mask.as_ref())
            .chain(&frame.ahead.masks)
            .map(size)
        {
            if !wanted_masks.contains(&mask) {
                wanted_masks.push(mask);
            }
        }
        tables.prepare(&wanted_tables);
        masks.prepare(&wanted_masks);
        frame
            .grades
            .iter()
            .map(|grade| {
                let table = tables
                    .get(&grade.filters)
                    .map_err(|error| error.to_string())?;
                let mask = match &grade.mask {
                    Some(mask) => Some(masks.get(&size(mask)).map_err(|error| error.to_string())?),
                    None => None,
                };
                Ok((table, mask))
            })
            .collect()
    }
}

impl Streams {
    /// Closes every decoder.
    pub(super) fn clear(&mut self) {
        self.0.clear();
        self.1.clear();
        self.2.clear();
    }

    /// The colour tables and masks of `frame`'s grades, in order.
    fn grades(
        &mut self,
        frame: &GpuFrame,
    ) -> Result<Vec<(prism_gpu::ColourTable, Option<Picture>)>, String> {
        self.2.parts(frame)
    }

    /// Decodes `frame`'s pictures, reusing the decoders that can serve them
    /// and closing the rest.
    fn pictures(
        &mut self,
        frame: &GpuFrame,
        control: &StreamControl,
        cancelled: &AtomicBool,
    ) -> Result<Vec<(Picture, Option<Picture>)>, String> {
        self.1.prepare(frame);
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
        if wanted.still {
            return self.1.picture(wanted, canvas);
        }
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
    grades: Vec<(prism_gpu::ColourTable, Option<Picture>)>,
) -> Result<FramePlan, String> {
    let adjustments = frame
        .grades
        .iter()
        .zip(grades)
        .map(|(grade, (table, mask))| prism_gpu::Adjustment {
            beneath: grade.beneath,
            table,
            opacity: grade.opacity,
            mask,
        })
        .collect();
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
        adjustments,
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
    let grades = streams.grades(frame)?;
    let plan = plan(frame, pictures, grades)?;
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
        let Some(stack) = playback_layers(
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
        // A render keeps each frame's pixels.
        let read_back = self.rendering()
            || self
                .program_pixels_wanted
                .get()
                .is_some_and(|asked| asked.elapsed() < std::time::Duration::from_millis(500));
        let ahead = made_ahead(
            &stack,
            |later| {
                playback_layers(
                    project,
                    sequence,
                    later,
                    |asset| self.program_media_path(project, asset),
                    |asset| self.source_length_cached(&asset.source_path),
                    self.frame_duration(),
                    self.frame_rate(),
                    scale,
                )
            },
            (time, self.frame_duration()),
        );
        self.program_preview.request_playback_layers(GpuFrame {
            layers: stack.layers,
            grades: stack.grades,
            titles: target.titles.clone(),
            timeline_time: target.timeline_time,
            canvas: target.canvas,
            read_back,
            ahead,
        });
        true
    }

    /// Requests the playing frame at `time` (a frame start), the way
    /// playback and a render pass ask for it.
    pub(super) fn request_playing_frame(
        &self,
        project: &Project,
        sequence: &Sequence,
        target: super::preview::ProgramPreviewTarget,
        time: RationalTime,
    ) {
        // With GPU rendering every track plays; frames it cannot draw as
        // export does take the paths below.
        if self.request_gpu_playback(project, sequence, &target, time)
            || self.request_dissolve_while_playing(project, sequence, &target, time)
        {
            // Blended frames are requested one at a time above.
        } else if super::preview::adjustment_at(project, sequence, time) {
            // An adjustment layer changes the layers beneath it, so each
            // frame is stacked like a paused frame (never the matte).
            self.request_paused_program(project, sequence, target, time, false);
        } else if target.held || target.animated_effects {
            // A held frame, or effect settings that change each frame,
            // decode like a paused frame (`docs/QUESTIONS.md`, "Keyframed
            // visual motion during continuous playback").
            self.request_held_frame(target);
        } else {
            // Keep the last completed frame visible while the next one
            // decodes. A clip with transform keyframes streams its layer
            // and each frame is finished with the transform at that frame.
            self.program_preview.request_playback(
                target.path.clone(),
                target.source_time,
                super::preview::source_frame_rate(self.frame_rate(), target.speed),
                target.static_look(),
                target.timeline_time,
                target.titles,
                target.canvas,
            );
        }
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

    /// View › Hardware Decoding (`docs/QUESTIONS.md`, "Hardware decoding"):
    /// turns it on or off, applies it to every later decode and keeps the
    /// choice.
    pub(super) fn toggle_hardware_decode(&self, ui: &super::PrismStudio) {
        let on = !self.hardware_decode.get();
        self.hardware_decode.set(on);
        let method = apply_hardware_decode(on);
        if let Some(store) = crate::gpu_setting::default_store() {
            let saved = crate::gpu_setting::load(Some(&store));
            let settings = crate::gpu_setting::GpuSettings {
                hardware_decode: on,
                ..saved
            };
            if let Err(error) = crate::gpu_setting::save(&store, settings) {
                ui.set_feedback(
                    crate::i18n::tr_with("Could not save the GPU setting: {}", &error.to_string())
                        .into(),
                );
                return;
            }
        }
        let message = match (on, method) {
            (true, Some(method)) => {
                crate::i18n::tr_with("Hardware decoding on · video decodes with {}", method)
            }
            (true, None) => crate::i18n::tr(
                "Hardware decoding unavailable · FFmpeg offers no hardware decoder here, so video decodes in software",
            )
            .into_owned(),
            (false, _) => {
                crate::i18n::tr("Hardware decoding off · video decodes in software").into_owned()
            }
        };
        ui.set_feedback(message.into());
    }

    /// View › GPU Rendering: turns it on or off and keeps the choice.
    pub(super) fn toggle_gpu_rendering(&self, ui: &super::PrismStudio) {
        let on = !self.gpu_rendering.get();
        self.gpu_rendering.set(on);
        if let Some(store) = crate::gpu_setting::default_store()
            && let Err(error) = crate::gpu_setting::save(
                &store,
                crate::gpu_setting::GpuSettings {
                    playback: on,
                    export: ui.export_render_on_gpu(),
                    hardware_decode: self.hardware_decode.get(),
                },
            )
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

/// Applies View › Hardware Decoding to every later decode (or
/// `PRISM_HWACCEL` over it) and returns the decoder in use.
pub(super) fn apply_hardware_decode(on: bool) -> Option<&'static str> {
    prism_media::configure_hardware_decode(
        &super::media_tool("ffmpeg"),
        if on {
            prism_media::HardwareDecode::Auto
        } else {
            prism_media::HardwareDecode::Off
        },
    )
}
