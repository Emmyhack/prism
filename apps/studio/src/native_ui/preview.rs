use super::playback_resolution::{PlaybackResolution, PreviewScale};
use super::*;
use crate::stream_preview::ClipLook;

/// Native shell startup failures.
#[derive(Debug, Error)]
pub enum NativeUiError {
    /// Native window or event-loop initialization failed.
    #[error("native platform error: {0}")]
    Platform(#[from] super::toolkit::PlatformError),
    /// The requested project could not be loaded safely.
    #[error("could not open project: {0}")]
    Persistence(#[from] prism_persistence::PersistenceError),
}

// Decode away from the UI thread. Each monitor holds at most one queued request;
// a newer scrub position supersedes pending work and stale replies are discarded.
#[derive(Debug)]
pub(super) struct PreviewRequest {
    pub(super) generation: u64,
    pub(super) path: PathBuf,
    pub(super) time: RationalTime,
    pub(super) timeline_time: RationalTime,
    pub(super) cache_root: Option<PathBuf>,
    pub(super) playback: bool,
    pub(super) frame_rate: RationalTime,
    pub(super) transform: Option<prism_project::ClipTransform>,
    /// The clip's compiled effect filters (empty for none).
    pub(super) effects: String,
    /// During playback of a keyframed clip, the transform at this frame
    /// (see [`ClipLook`]).
    pub(super) motion: Option<prism_project::ClipTransform>,
    /// How a retimed clip's frames between source frames are made (#565).
    pub(super) sampling: Option<&'static str>,
    pub(super) titles: Vec<(prism_project::Title, prism_project::TitleStyle)>,
    pub(super) canvas: Option<prism_project::SequenceCanvas>,
    pub(super) resolution: PlaybackResolution,
    /// Inside a dissolve: the incoming frame to blend over this one.
    pub(super) blend: Option<super::preview_dissolve::PreviewBlend>,
    /// A paused frame stacked from several layers, bottom first; when set
    /// it replaces `path`, `transform`, `effects` and `blend`.
    pub(super) layers: Vec<super::preview_layers::PreviewLayer>,
    /// Show the one layer in `layers` as its matte: its transparency in
    /// grey, white where it is opaque.
    pub(super) matte: bool,
    /// GPU playback: every track's layer, drawn by `prism-gpu`.
    pub(super) gpu: Option<super::program_gpu::GpuFrame>,
    pub(super) cancelled: Arc<AtomicBool>,
}

impl PreviewRequest {
    /// A paused Program request for the frame of `path` at `time`, shown
    /// at `timeline_time`, with nothing else set.
    pub(super) fn new(path: PathBuf, time: RationalTime, timeline_time: RationalTime) -> Self {
        Self {
            generation: 0,
            path,
            time,
            timeline_time,
            cache_root: None,
            playback: false,
            frame_rate: RationalTime::from_integer(30),
            transform: None,
            effects: String::new(),
            motion: None,
            sampling: None,
            titles: Vec::new(),
            canvas: None,
            resolution: PlaybackResolution::Full,
            blend: None,
            layers: Vec::new(),
            matte: false,
            gpu: None,
            cancelled: Arc::default(),
        }
    }
}

/// One Program-monitor frame resolved from the authoritative timeline.
#[derive(Debug)]
pub(super) struct ProgramPreviewTarget {
    pub(super) path: PathBuf,
    pub(super) source_time: RationalTime,
    pub(super) timeline_time: RationalTime,
    /// Persisted clip transform without keyframes. Continuous playback keys
    /// decoder-session reuse on this value.
    pub(super) static_transform: prism_project::ClipTransform,
    /// Transform with keyframes evaluated at the clip-local playhead, as export
    /// evaluates it for the same output frame.
    pub(super) evaluated_transform: prism_project::ClipTransform,
    pub(super) titles: Vec<(prism_project::Title, prism_project::TitleStyle)>,
    pub(super) canvas: prism_project::SequenceCanvas,
    /// The clip's speed; continuous playback reads its source at
    /// [`source_frame_rate`].
    pub(super) speed: RationalTime,
    /// The clip holds one frame (`source_time`), so playback shows that
    /// still frame instead of decoding continuously.
    pub(super) held: bool,
    /// The clip's effects compiled to filters, without keyframes. Continuous
    /// playback keys decoder-session reuse on this value.
    pub(super) effects: String,
    /// The effects with keyframes evaluated at the clip-local playhead, as
    /// export evaluates them for the same output frame.
    pub(super) evaluated_effects: String,
    /// The clip has position, scale, rotation or opacity keyframes.
    pub(super) animated_transform: bool,
    /// The clip has effect keyframes.
    pub(super) animated_effects: bool,
    /// How the frames between source frames are made (#565).
    pub(super) sampling: Option<&'static str>,
}

/// The `minterpolate` mode `clip` plays with at `speed` (#565): none at
/// 100% or on a held frame, which show source frames as they are.
pub(super) fn clip_sampling(
    project: &Project,
    clip: &prism_project::Clip,
    speed: RationalTime,
    held: bool,
) -> Option<&'static str> {
    if held || speed == prism_project::NORMAL_SPEED {
        return None;
    }
    prism_export::frame_sampling_mode(project.clip_frame_sampling(clip.id))
}

/// Whether an adjustment layer on a visible video track plays at `time`
/// (`docs/QUESTIONS.md`, "Adjustment layers"): the frame is then stacked
/// from every layer, also during playback.
pub(super) fn adjustment_at(project: &Project, sequence: &Sequence, time: RationalTime) -> bool {
    sequence
        .tracks
        .iter()
        .filter(|track| track.visible && track.kind == TrackKind::Video)
        .flat_map(|track| &track.clips)
        .filter(|clip| project.clip_enabled(clip.id))
        .filter(|clip| project.is_adjustment_media(clip.media_id))
        .any(|clip| {
            clip.timeline_end()
                .is_ok_and(|end| clip.timeline_start <= time && time < end)
        })
}

impl ProgramPreviewTarget {
    /// The clip's look for paused frames (keyframes evaluated).
    pub(super) fn evaluated_look(&self) -> ClipLook {
        ClipLook {
            transform: self.evaluated_transform,
            effects: self.evaluated_effects.clone(),
            motion: None,
            pin: None,
            sampling: self.sampling,
        }
    }

    /// The clip's look for continuous playback: the persisted transform and
    /// effects, which key decoder reuse, and for a clip with transform
    /// keyframes the transform at this frame, which the decoded layer is
    /// finished with.
    pub(super) fn static_look(&self) -> ClipLook {
        ClipLook {
            transform: self.static_transform,
            effects: self.effects.clone(),
            motion: self.animated_transform.then_some(self.evaluated_transform),
            pin: None,
            sampling: self.sampling,
        }
    }
}

/// `clip`'s transform at `local_time` with Stabilise's correction for the
/// source frame at `source_time` on top, on the sequence's own canvas
/// (`docs/QUESTIONS.md`, "Stabilise"), as export draws it.
pub(super) fn picture_transform(
    project: &Project,
    sequence: prism_core::SequenceId,
    clip: &prism_project::Clip,
    local_time: RationalTime,
    source_time: RationalTime,
) -> prism_project::ClipTransform {
    let transform = project.evaluate_clip_transform(clip, local_time);
    project
        .sequence_canvas(sequence)
        .map_or(transform, |canvas| {
            project.stabilised_transform(
                clip,
                transform,
                source_time,
                (canvas.width, canvas.height),
            )
        })
}

/// Whether `clip`'s picture moves on every frame: it has Motion keyframes
/// or a working Stabilise, so playback places each frame on its own.
pub(super) fn moves_every_frame(project: &Project, clip: &prism_project::Clip) -> bool {
    has_transform_keyframes(project, clip.id) || project.clip_stabilisation(clip).is_some()
}

/// Whether `clip` has position, scale, rotation or opacity keyframes.
pub(super) fn has_transform_keyframes(project: &Project, clip: prism_core::ClipId) -> bool {
    use prism_project::AnimatedProperty;
    project.clip_keyframes(clip).iter().any(|keyframe| {
        matches!(
            keyframe.property,
            AnimatedProperty::PositionX
                | AnimatedProperty::PositionY
                | AnimatedProperty::ScaleX
                | AnimatedProperty::ScaleY
                | AnimatedProperty::Rotation
                | AnimatedProperty::Opacity
        )
    })
}

/// The rate at which a clip at `speed` steps through its source while the
/// sequence plays at `frame_rate`: each sequence frame shows the nearest
/// source frame, as export does.
pub(super) fn source_frame_rate(frame_rate: RationalTime, speed: RationalTime) -> RationalTime {
    if speed == prism_project::NORMAL_SPEED {
        return frame_rate;
    }
    frame_rate
        .checked_mul_ratio(prism_project::NORMAL_SPEED, speed)
        .unwrap_or(frame_rate)
}

/// Resolves the topmost visible video clip under `time`, evaluating its
/// keyframes with the same project API that sequence export uses.
pub(super) fn program_preview_target(
    project: &Project,
    sequence: &prism_project::Sequence,
    time: RationalTime,
    resolution: PlaybackResolution,
    caption_style: Option<prism_export::CaptionStyle>,
    mut media_path: impl FnMut(&MediaAsset) -> PathBuf,
) -> Option<ProgramPreviewTarget> {
    let original = project.sequence_canvas(sequence.id)?;
    let canvas = resolution.canvas(original);
    let scale = PreviewScale::between(original, canvas);
    sequence
        .tracks
        .iter()
        .filter(|track| track.visible && track.kind == TrackKind::Video)
        .flat_map(|track| &track.clips)
        // A disabled clip is not shown (#682).
        .filter(|clip| project.clip_enabled(clip.id))
        // An adjustment layer has no picture of its own to show.
        .filter(|clip| !project.is_adjustment_media(clip.media_id))
        .find_map(|clip| {
            let end = clip.timeline_end().ok()?;
            if time < clip.timeline_start || time >= end {
                return None;
            }
            let asset = project.media.get(&clip.media_id)?;
            let local_time = time.checked_sub(clip.timeline_start).ok()?;
            let hold = project.clip_hold(clip.id);
            // A remapped clip plays each stretch at its own speed; a freeze
            // in the remap plays like a frame hold.
            // Through the file at its rate as read (#668).
            let speed = project.file_speed(clip.media_id, project.clip_speed_at(clip, local_time));
            let source_time = match hold {
                Some(frame) => frame,
                None => clip
                    .source_start
                    .checked_add(project.clip_source_offset(clip, local_time)?)
                    .ok()?,
            };
            let source_time = project.file_time(clip.media_id, source_time).ok()?;
            let still = hold.is_some() || speed.is_zero();
            Some(ProgramPreviewTarget {
                path: media_path(asset),
                source_time,
                held: still,
                sampling: clip_sampling(project, clip, speed, still),
                timeline_time: time,
                static_transform: scale.transform(clip.transform),
                evaluated_transform: scale.transform(picture_transform(
                    project,
                    sequence.id,
                    clip,
                    local_time,
                    source_time,
                )),
                // Captions draw as titles in the sequence's caption style, as at export.
                titles: sequence
                    .titles
                    .iter()
                    .map(|title| (title.clone(), project.title_style(title.id)))
                    .chain(caption_style.into_iter().flat_map(|style| {
                        prism_export::caption_overlays(
                            project,
                            sequence.id,
                            usize::try_from(original.height).unwrap_or(1080),
                            style,
                        )
                    }))
                    .map(|(title, style)| (scale.title(title), scale.title_style(style)))
                    .collect(),
                canvas,
                speed,
                effects: prism_render::ffmpeg_preview_effect_filters(
                    project.clip_effects(clip.id),
                    scale.effect_scale(),
                    project.luts(),
                    "fx",
                ),
                evaluated_effects: prism_render::ffmpeg_preview_effect_filters(
                    &project.evaluate_clip_effects(clip, local_time),
                    scale.effect_scale(),
                    project.luts(),
                    "fx",
                ),
                animated_transform: moves_every_frame(project, clip),
                animated_effects: project.has_effect_keyframes(clip.id),
            })
        })
}

type PreviewPayload = (
    prism_media::DecodedVideoFrame,
    RationalTime,
    Option<MediaFingerprint>,
    bool,
);
type PreviewReply = Result<PreviewPayload, String>;

/// Keeps a drawn frame in the render cache during a render pass. A GPU
/// frame without its pixels, or one that failed, is not kept.
fn keep_frame(
    keep: Option<&(super::render_cache::RenderCache, prism_cache::CacheKey)>,
    reply: &PreviewReply,
) {
    if let (Some((cache, key)), Ok((frame, ..))) = (keep, reply)
        && !frame.rgba.is_empty()
    {
        let _ = cache.put(*key, frame);
    }
}

#[derive(Debug)]
pub(super) struct PreviewWorker {
    pub(super) sender: SyncSender<PreviewRequest>,
    /// Replies, each with whether its frame is in the GPU's texture.
    pub(super) receiver: Receiver<(u64, PreviewReply, bool)>,
    pub(super) pending: RefCell<Option<PreviewRequest>>,
    pub(super) generation: Cell<u64>,
    pub(super) busy: Cell<bool>,
    pub(super) requested_at: Cell<Option<Instant>>,
    pub(super) last_decode_elapsed: Cell<Option<Duration>>,
    pub(super) stream_control: StreamControl,
    /// The Program GPU, once the window has one.
    pub(super) gpu: Arc<std::sync::Mutex<Option<Arc<super::program_gpu::ProgramGpu>>>>,
    /// Whether the last frame polled is in the GPU's texture.
    pub(super) on_gpu: Cell<bool>,
    /// Rendered Program frames (`docs/QUESTIONS.md`, "Preview render
    /// cache"), shown in place of decoding when a playing frame's identity
    /// is there.
    pub(super) render_cache: Arc<std::sync::Mutex<Option<super::render_cache::RenderCache>>>,
    /// While a render pass runs, every frame drawn is kept in the cache.
    pub(super) keep_frames: Arc<AtomicBool>,
    /// Requests kept rather than sent while [`Self::capture`] runs.
    pub(super) captured: RefCell<Option<Vec<PreviewRequest>>>,
}

#[derive(Debug)]
pub(super) struct ProxyGeneration {
    pub(super) receiver: Receiver<Result<PathBuf, String>>,
    pub(super) cancelled: Arc<AtomicBool>,
    pub(super) media_id: MediaAssetId,
    pub(super) source_fingerprint: ProxySourceFingerprint,
}

impl Drop for PreviewWorker {
    fn drop(&mut self) {
        self.stream_control.stop();
    }
}

impl PreviewWorker {
    pub(super) fn new() -> Self {
        Self::with_thumbnails(false)
    }

    #[allow(clippy::too_many_lines)]
    pub(super) fn with_thumbnails(thumbnails: bool) -> Self {
        let (sender, requests) = mpsc::sync_channel::<PreviewRequest>(1);
        let (replies, receiver) = mpsc::sync_channel(1);
        let stream_control = StreamControl::default();
        let decode_control = stream_control.clone();
        let gpu: Arc<std::sync::Mutex<Option<Arc<super::program_gpu::ProgramGpu>>>> =
            Arc::default();
        let worker_gpu = Arc::clone(&gpu);
        let render_cache: Arc<std::sync::Mutex<Option<super::render_cache::RenderCache>>> =
            Arc::default();
        let worker_render = Arc::clone(&render_cache);
        let keep_frames = Arc::new(AtomicBool::new(false));
        let worker_keep = Arc::clone(&keep_frames);
        std::thread::spawn(move || {
            // Every track's decoder during GPU playback.
            let mut layer_streams = super::program_gpu::Streams::default();
            let mut stream: Option<StreamPreview> = None;
            // The incoming clip's decoder while playing through a dissolve.
            let mut incoming_stream: Option<StreamPreview> = None;
            while let Ok(mut request) = requests.recv() {
                while let Ok(newer) = requests.try_recv() {
                    request = newer;
                }
                if request.cancelled.load(Ordering::Acquire) {
                    continue;
                }
                // A Program frame already rendered is shown from the cache:
                // playing frames, and the paused-style frames playback asks
                // for (held clips, adjustment layers, animated dissolves).
                // Source and thumbnail requests have no canvas.
                let render = worker_render.lock().ok().and_then(|cache| cache.clone());
                let key = render
                    .as_ref()
                    .filter(|_| request.canvas.is_some())
                    .and_then(|_| super::render_cache::frame_identity(&request));
                if let (Some(cache), Some(key)) = (&render, key)
                    && let Some(frame) = cache.get(key)
                {
                    let reply = Ok((frame, RationalTime::ZERO, None, false));
                    if replies.send((request.generation, reply, false)).is_err() {
                        break;
                    }
                    continue;
                }
                let keep = render
                    .zip(key)
                    .filter(|_| worker_keep.load(Ordering::Acquire));
                if !request.playback {
                    stream.take();
                    incoming_stream.take();
                }
                if request.gpu.is_none() {
                    layer_streams.clear();
                }
                if let Some(frame) = &request.gpu {
                    stream.take();
                    incoming_stream.take();
                    let program_gpu = worker_gpu.lock().ok().and_then(|gpu| gpu.clone());
                    let drawn = super::program_gpu::draw(
                        &mut layer_streams,
                        frame,
                        program_gpu.as_deref(),
                        &decode_control,
                        &request.cancelled,
                    );
                    if drawn.is_err() {
                        layer_streams.clear();
                    }
                    let (reply, on_gpu) = match drawn {
                        Ok(drawn) => (
                            Ok((drawn.frame, RationalTime::ZERO, None, false)),
                            drawn.on_gpu,
                        ),
                        Err(error) => (Err(error), false),
                    };
                    keep_frame(keep.as_ref(), &reply);
                    if replies.send((request.generation, reply, on_gpu)).is_err() {
                        break;
                    }
                    continue;
                }
                let source_fingerprint = thumbnails
                    .then(|| fingerprint(&request.path).ok())
                    .flatten();
                let cached = if thumbnails {
                    request.cache_root.as_ref().and_then(|root| {
                        let entry = MediaCatalogEntry {
                            path: request.path.clone(),
                            kind: MediaItemKind::Video,
                            metadata: None,
                            fingerprint: source_fingerprint.clone(),
                            offline: false,
                            diagnostic: None,
                        };
                        let key = MediaArtifactWorker::thumbnail_variant_key(
                            &entry,
                            BROWSER_THUMBNAIL_VARIANT,
                        );
                        let layout = CacheLayout::new(root);
                        match layout.read(key, MediaArtifactKind::Thumbnail.extension()) {
                            Ok(Some(bytes)) => {
                                if let Ok(frame) = decode_thumbnail_artifact(&bytes) {
                                    Some(frame)
                                } else {
                                    let _ = layout
                                        .remove(key, MediaArtifactKind::Thumbnail.extension());
                                    None
                                }
                            }
                            Ok(None) | Err(_) => None,
                        }
                    })
                } else {
                    None
                };
                let result = if let Some(frame) = cached {
                    Ok((frame, RationalTime::ZERO, source_fingerprint, true))
                } else if request.playback {
                    (|| {
                        if !decode_control.active() {
                            return Err("Video playback stopped".to_owned());
                        }
                        let canvas = request
                            .canvas
                            .unwrap_or(prism_project::DEFAULT_SEQUENCE_CANVAS);
                        let transform = ClipLook {
                            transform: request.transform.unwrap_or_default(),
                            effects: request.effects.clone(),
                            motion: request.motion,
                            pin: None,
                            sampling: request.sampling,
                        };
                        // After a dissolve the incoming decoder carries on as
                        // the main one, so playback does not restart a decoder.
                        if request.blend.is_none()
                            && !stream.as_ref().is_some_and(|stream| {
                                stream.reusable(
                                    &request.path,
                                    request.time,
                                    request.frame_rate,
                                    transform.clone(),
                                    canvas,
                                )
                            })
                            && incoming_stream.as_ref().is_some_and(|stream| {
                                stream.reusable(
                                    &request.path,
                                    request.time,
                                    request.frame_rate,
                                    transform.clone(),
                                    canvas,
                                )
                            })
                        {
                            stream = incoming_stream.take();
                        }
                        let (mut frame, duration) = continuous_frame(
                            &mut stream,
                            &request.path,
                            request.time,
                            request.frame_rate,
                            &transform,
                            canvas,
                            &decode_control,
                            &request.cancelled,
                        )?;
                        if let Some(blend) = &request.blend {
                            let (incoming, _) = continuous_frame(
                                &mut incoming_stream,
                                &blend.path,
                                blend.time,
                                blend.frame_rate,
                                &ClipLook {
                                    transform: blend.static_transform,
                                    effects: blend.effects.clone(),
                                    motion: blend.animated.then_some(blend.transform),
                                    pin: None,
                                    sampling: blend.sampling,
                                },
                                canvas,
                                &decode_control,
                                &request.cancelled,
                            )?;
                            if (incoming.width, incoming.height) == (frame.width, frame.height) {
                                super::preview_dissolve::transition_rgba(
                                    &mut frame.rgba,
                                    &incoming.rgba,
                                    (frame.width, frame.height),
                                    blend.weight,
                                    (blend.kind, blend.settings),
                                );
                            }
                        } else if !incoming_stream.as_ref().is_some_and(|stream| {
                            stream.reusable(
                                &request.path,
                                request.time,
                                request.frame_rate,
                                transform.clone(),
                                canvas,
                            )
                        }) {
                            incoming_stream.take();
                        }
                        prism_render::render_styled_titles_rgba8(
                            &mut frame.rgba,
                            frame.width,
                            frame.height,
                            &styled_titles(&request.titles),
                            request.timeline_time,
                        )
                        .map_err(|error| error.to_string())?;
                        Ok((frame, duration, None, false))
                    })()
                } else {
                    decode_program_frame(&request).and_then(|(mut frame, duration)| {
                        prism_render::render_styled_titles_rgba8(
                            &mut frame.rgba,
                            frame.width,
                            frame.height,
                            &styled_titles(&request.titles),
                            request.timeline_time,
                        )
                        .map_err(|error| error.to_string())?;
                        if thumbnails {
                            let longest = u64::from(frame.width.max(frame.height)).max(1);
                            let width = u32::try_from(u64::from(frame.width) * 160 / longest)
                                .unwrap_or(1)
                                .max(1);
                            let height = u32::try_from(u64::from(frame.height) * 160 / longest)
                                .unwrap_or(1)
                                .max(1);
                            frame
                                .thumbnail(width, height)
                                .map(|frame| (frame, duration, source_fingerprint, false))
                                .map_err(|e| e.to_string())
                        } else {
                            Ok((frame, duration, None, false))
                        }
                    })
                };
                if request.playback && result.is_err() {
                    stream.take();
                    incoming_stream.take();
                }
                keep_frame(keep.as_ref(), &result);
                if replies.send((request.generation, result, false)).is_err() {
                    break;
                }
            }
        });
        Self {
            sender,
            receiver,
            pending: RefCell::new(None),
            generation: Cell::new(0),
            busy: Cell::new(false),
            requested_at: Cell::new(None),
            last_decode_elapsed: Cell::new(None),
            stream_control,
            gpu,
            on_gpu: Cell::new(false),
            render_cache,
            keep_frames,
            captured: RefCell::new(None),
        }
    }

    pub(super) fn invalidate(&self) {
        self.stream_control.stop();
        self.busy.set(false);
        self.requested_at.set(None);
        self.generation.set(self.generation.get().wrapping_add(1));
        *self.pending.borrow_mut() = None;
    }

    pub(super) fn request(
        &self,
        path: PathBuf,
        time: RationalTime,
        resolution: PlaybackResolution,
    ) {
        self.invalidate();
        self.busy.set(true);
        self.requested_at.set(Some(Instant::now()));
        *self.pending.borrow_mut() = Some(PreviewRequest {
            generation: self.generation.get(),
            path,
            time,
            timeline_time: time,
            cache_root: None,
            playback: false,
            frame_rate: RationalTime::from_integer(30),
            transform: None,
            effects: String::new(),
            motion: None,
            sampling: None,
            titles: Vec::new(),
            canvas: None,
            resolution,
            blend: None,
            layers: Vec::new(),
            matte: false,
            gpu: None,
            cancelled: self.stream_control.request_token(),
        });
        self.flush();
    }

    pub(super) fn request_program(
        &self,
        path: PathBuf,
        time: RationalTime,
        transform: impl Into<ClipLook>,
        timeline_time: RationalTime,
        titles: Vec<(prism_project::Title, prism_project::TitleStyle)>,
        canvas: prism_project::SequenceCanvas,
    ) {
        self.request_program_blend(path, time, transform, timeline_time, titles, canvas, None);
    }

    /// A paused Program frame, blended with `blend` inside a dissolve.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn request_program_blend(
        &self,
        path: PathBuf,
        time: RationalTime,
        transform: impl Into<ClipLook>,
        timeline_time: RationalTime,
        titles: Vec<(prism_project::Title, prism_project::TitleStyle)>,
        canvas: prism_project::SequenceCanvas,
        blend: Option<super::preview_dissolve::PreviewBlend>,
    ) {
        let look = transform.into();
        self.submit(PreviewRequest {
            transform: Some(look.transform),
            effects: look.effects,
            sampling: look.sampling,
            titles,
            canvas: Some(canvas),
            blend,
            ..PreviewRequest::new(path, time, timeline_time)
        });
    }

    /// A paused Program frame stacked from `layers`, bottom first.
    pub(super) fn request_program_layers(
        &self,
        layers: Vec<super::preview_layers::PreviewLayer>,
        timeline_time: RationalTime,
        titles: Vec<(prism_project::Title, prism_project::TitleStyle)>,
        canvas: prism_project::SequenceCanvas,
    ) {
        self.request_layers(layers, timeline_time, titles, canvas, false);
    }

    /// Requests `layer`'s matte: its transparency in grey, without titles.
    pub(super) fn request_program_matte(
        &self,
        layer: super::preview_layers::PreviewLayer,
        timeline_time: RationalTime,
        canvas: prism_project::SequenceCanvas,
    ) {
        self.request_layers(vec![layer], timeline_time, Vec::new(), canvas, true);
    }

    fn request_layers(
        &self,
        layers: Vec<super::preview_layers::PreviewLayer>,
        timeline_time: RationalTime,
        titles: Vec<(prism_project::Title, prism_project::TitleStyle)>,
        canvas: prism_project::SequenceCanvas,
        matte: bool,
    ) {
        let Some(top) = layers.last() else {
            return;
        };
        let (path, time) = (top.path.clone(), top.time);
        self.submit(PreviewRequest {
            titles,
            canvas: Some(canvas),
            layers,
            matte,
            ..PreviewRequest::new(path, time, timeline_time)
        });
    }

    // Playback must let the active decode finish. Scrubbing still supersedes it.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn request_playback(
        &self,
        path: PathBuf,
        time: RationalTime,
        frame_rate: RationalTime,
        transform: impl Into<ClipLook>,
        timeline_time: RationalTime,
        titles: Vec<(prism_project::Title, prism_project::TitleStyle)>,
        canvas: prism_project::SequenceCanvas,
    ) {
        self.request_playback_blend(
            path,
            time,
            frame_rate,
            transform,
            timeline_time,
            titles,
            canvas,
            None,
        );
    }

    /// A playback frame; inside a dissolve, blended with the incoming clip's
    /// own continuous decoder.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn request_playback_blend(
        &self,
        path: PathBuf,
        time: RationalTime,
        frame_rate: RationalTime,
        transform: impl Into<ClipLook>,
        timeline_time: RationalTime,
        titles: Vec<(prism_project::Title, prism_project::TitleStyle)>,
        canvas: prism_project::SequenceCanvas,
        blend: Option<super::preview_dissolve::PreviewBlend>,
    ) {
        let look = transform.into();
        self.submit(PreviewRequest {
            playback: true,
            frame_rate,
            transform: Some(look.transform),
            effects: look.effects,
            motion: look.motion,
            sampling: look.sampling,
            titles,
            canvas: Some(canvas),
            blend,
            ..PreviewRequest::new(path, time, timeline_time)
        });
    }

    /// Hands the window's GPU to the worker for GPU playback.
    /// Shows playing frames from `cache` when they were rendered (none
    /// turns the cache off).
    pub(super) fn set_render_cache(&self, cache: Option<super::render_cache::RenderCache>) {
        if let Ok(mut held) = self.render_cache.lock() {
            *held = cache;
        }
    }

    /// The render cache in use, if any.
    pub(super) fn render_cache(&self) -> Option<super::render_cache::RenderCache> {
        self.render_cache
            .lock()
            .ok()
            .and_then(|cache| cache.clone())
    }

    /// Keeps every frame drawn from now on in the render cache, or stops.
    pub(super) fn set_keep_frames(&self, keep: bool) {
        self.keep_frames.store(keep, Ordering::Release);
    }

    pub(super) fn set_gpu(&self, gpu: Option<Arc<super::program_gpu::ProgramGpu>>) {
        if let Ok(mut current) = self.gpu.lock() {
            *current = gpu;
        }
    }

    /// The Program GPU, if the window has one.
    pub(super) fn program_gpu(&self) -> Option<Arc<super::program_gpu::ProgramGpu>> {
        self.gpu.lock().ok().and_then(|gpu| gpu.clone())
    }

    /// Whether the last frame polled is in the GPU's texture rather than in
    /// its pixels.
    pub(super) fn last_frame_on_gpu(&self) -> bool {
        self.on_gpu.get()
    }

    /// A GPU playback frame: every track's continuous decoder, stacked by
    /// `prism-gpu`. Like other playback requests it lets the frame being
    /// drawn finish.
    pub(super) fn request_playback_layers(&self, frame: super::program_gpu::GpuFrame) {
        let Some(first) = frame.layers.first().map(|layer| layer.picture.clone()) else {
            return self.request_gpu_frame(PathBuf::new(), RationalTime::ZERO, frame);
        };
        self.request_gpu_frame(first.path, first.time, frame);
    }

    fn request_gpu_frame(
        &self,
        path: PathBuf,
        time: RationalTime,
        frame: super::program_gpu::GpuFrame,
    ) {
        let (canvas, timeline_time) = (frame.canvas, frame.timeline_time);
        self.submit(PreviewRequest {
            playback: true,
            canvas: Some(canvas),
            gpu: Some(frame),
            ..PreviewRequest::new(path, time, timeline_time)
        });
    }

    /// Sends a Program request: a playing one only when the last has been
    /// answered, a paused one in place of anything pending. While
    /// [`Self::capture`] runs, the request is kept instead.
    fn submit(&self, mut request: PreviewRequest) {
        if let Some(captured) = self.captured.borrow_mut().as_mut() {
            captured.push(request);
            return;
        }
        if request.playback {
            if self.busy.get() {
                return;
            }
            self.stream_control.activate();
            self.generation.set(self.generation.get().wrapping_add(1));
        } else {
            self.invalidate();
        }
        self.busy.set(true);
        self.requested_at.set(Some(Instant::now()));
        request.generation = self.generation.get();
        request.cancelled = self.stream_control.request_token();
        *self.pending.borrow_mut() = Some(request);
        self.flush();
    }

    /// The Program requests `ask` would send, without sending them or
    /// touching what is being decoded.
    pub(super) fn capture(&self, ask: impl FnOnce()) -> Vec<PreviewRequest> {
        let outer = self.captured.replace(Some(Vec::new()));
        ask();
        let captured = self.captured.replace(outer);
        captured.unwrap_or_default()
    }

    pub(super) fn request_thumbnail(&self, path: PathBuf, cache_root: Option<PathBuf>) {
        self.invalidate();
        self.busy.set(true);
        self.requested_at.set(Some(Instant::now()));
        *self.pending.borrow_mut() = Some(PreviewRequest {
            generation: self.generation.get(),
            path,
            time: RationalTime::ZERO,
            timeline_time: RationalTime::ZERO,
            cache_root,
            playback: false,
            frame_rate: RationalTime::from_integer(30),
            transform: None,
            effects: String::new(),
            motion: None,
            sampling: None,
            titles: Vec::new(),
            canvas: None,
            resolution: PlaybackResolution::Full,
            blend: None,
            layers: Vec::new(),
            matte: false,
            gpu: None,
            cancelled: self.stream_control.request_token(),
        });
        self.flush();
    }

    pub(super) fn flush(&self) {
        let pending = self.pending.borrow_mut().take();
        if let Some(request) = pending
            && let Err(TrySendError::Full(request)) = self.sender.try_send(request)
        {
            *self.pending.borrow_mut() = Some(request);
        }
    }

    pub(super) fn timed_out(&self, deadline: Duration) -> bool {
        self.busy.get()
            && self
                .requested_at
                .get()
                .is_some_and(|started| started.elapsed() > deadline)
    }

    pub(super) fn poll(&self) -> Option<Result<(super::toolkit::Image, RationalTime), String>> {
        self.poll_decoded().map(|result| {
            result.map(|(frame, duration, _, _)| {
                (
                    super::toolkit::rgba_image(&frame.rgba, frame.width, frame.height),
                    duration,
                )
            })
        })
    }

    pub(super) fn poll_decoded(&self) -> Option<PreviewReply> {
        self.flush();
        let mut result = None;
        while let Ok((generation, frame, on_gpu)) = self.receiver.try_recv() {
            if generation == self.generation.get() {
                self.on_gpu.set(on_gpu);
                if let Some(started) = self.requested_at.get() {
                    self.last_decode_elapsed.set(Some(started.elapsed()));
                }
                self.busy.set(false);
                self.requested_at.set(None);
                result = Some(frame);
            }
        }
        result
    }

    pub(super) fn take_decode_elapsed(&self) -> Option<Duration> {
        self.last_decode_elapsed.take()
    }
}

/// The frame at `time` from a continuous decoder for `path`, opening one if
/// `stream` cannot serve it. Past the end of the media (a held dissolve
/// frame) the last decoded frame is repeated.
#[allow(clippy::too_many_arguments)]
fn continuous_frame(
    stream: &mut Option<StreamPreview>,
    path: &Path,
    time: RationalTime,
    frame_rate: RationalTime,
    look: &ClipLook,
    canvas: prism_project::SequenceCanvas,
    control: &StreamControl,
    cancelled: &AtomicBool,
) -> Result<(prism_media::DecodedVideoFrame, RationalTime), String> {
    if !stream
        .as_ref()
        .is_some_and(|stream| stream.reusable(path, time, frame_rate, look.clone(), canvas))
    {
        stream.take();
        *stream = Some(StreamPreview::open(
            path,
            time,
            frame_rate,
            look.clone(),
            canvas,
            &media_tool("ffmpeg"),
            &media_tool("ffprobe"),
            control.clone(),
            cancelled,
        )?);
    }
    let decoder = stream.as_mut().ok_or("Video decoder unavailable")?;
    decoder
        .frame(time)
        .or_else(|error| decoder.last_frame().ok_or(error))
        .map(|(frame, duration)| (look.finish(frame, canvas), duration))
}

/// The paused Program frame for `request`: inside a dissolve, both clips are
/// decoded at the canvas size in parallel (no probe needed) and blended.
fn decode_program_frame(
    request: &PreviewRequest,
) -> Result<(prism_media::DecodedVideoFrame, RationalTime), String> {
    if let (false, Some(canvas)) = (request.layers.is_empty(), request.canvas) {
        let frame = if request.matte {
            super::preview_layers::decode_matte(&request.layers[0], canvas, &request.cancelled)?
        } else {
            super::preview_layers::decode_stacked(&request.layers, canvas, &request.cancelled)?
        };
        return Ok((frame, RationalTime::ZERO));
    }
    let (Some(blend), Some(canvas)) = (&request.blend, request.canvas) else {
        return decode_preview(
            &request.path,
            request.time,
            request.transform,
            &request.effects,
            request.canvas,
            request.resolution,
            &request.cancelled,
        );
    };
    let (outgoing, incoming) = std::thread::scope(|scope| {
        let incoming = scope.spawn(|| {
            decode_canvas_frame(
                &blend.path,
                blend.time,
                blend.transform,
                &blend.effects,
                canvas,
                &request.cancelled,
            )
        });
        let outgoing = decode_canvas_frame(
            &request.path,
            request.time,
            request.transform.unwrap_or_default(),
            &request.effects,
            canvas,
            &request.cancelled,
        );
        (
            outgoing,
            incoming
                .join()
                .unwrap_or_else(|_| Err("Incoming frame decoder failed".to_owned())),
        )
    });
    let (mut frame, incoming) = (outgoing?, incoming?);
    if (incoming.width, incoming.height) == (frame.width, frame.height) {
        super::preview_dissolve::transition_rgba(
            &mut frame.rgba,
            &incoming.rgba,
            (frame.width, frame.height),
            blend.weight,
            (blend.kind, blend.settings),
        );
    }
    Ok((frame, RationalTime::ZERO))
}

/// One frame of `path` at `time`, transformed into the canvas.
fn decode_canvas_frame(
    path: &Path,
    time: RationalTime,
    transform: prism_project::ClipTransform,
    effects: &str,
    canvas: prism_project::SequenceCanvas,
    cancelled: &AtomicBool,
) -> Result<prism_media::DecodedVideoFrame, String> {
    let mut graph = "[0:v:0]setpts=PTS-STARTPTS[program_raw];".to_owned();
    graph.push_str(
        &prism_render::ffmpeg_composited_clip_transform_filter(
            "program_raw",
            "program",
            canvas.width,
            canvas.height,
            transform,
            effects,
        )
        .map_err(|error| error.to_string())?,
    );
    FfmpegReferenceDecoder::new(media_tool("ffmpeg"))
        .decode_video_frame_rgba_filtered_with_control(
            path,
            time,
            canvas.width,
            canvas.height,
            &graph,
            "program",
            prism_media::MediaProcessControl {
                timeout: Duration::from_secs(5),
                cancelled,
            },
        )
        .map_err(|e| e.to_string())
}

pub(super) fn decode_preview(
    path: &Path,
    time: RationalTime,
    transform: Option<prism_project::ClipTransform>,
    effects: &str,
    canvas: Option<prism_project::SequenceCanvas>,
    resolution: PlaybackResolution,
    cancelled: &AtomicBool,
) -> Result<(prism_media::DecodedVideoFrame, RationalTime), String> {
    let metadata = FfprobeInspector::new(media_tool("ffprobe"))
        .inspect_with_control(
            path,
            prism_media::MediaProcessControl {
                timeout: Duration::from_secs(5),
                cancelled,
            },
        )
        .map_err(|e| e.to_string())?;
    let video = metadata
        .streams
        .iter()
        .find_map(|stream| match &stream.kind {
            StreamKind::Video(video) => Some(video),
            _ => None,
        })
        .ok_or_else(|| "No video stream available".to_owned())?;
    let (Some(source_width), Some(source_height)) = (video.width, video.height) else {
        return Err("Video dimensions unavailable".to_owned());
    };
    let canvas = canvas.unwrap_or_else(|| {
        resolution.canvas(prism_project::SequenceCanvas {
            width: source_width,
            height: source_height,
        })
    });
    let (width, height) = (canvas.width, canvas.height);
    let decoder = FfmpegReferenceDecoder::new(media_tool("ffmpeg"));
    let control = prism_media::MediaProcessControl {
        timeout: Duration::from_secs(5),
        cancelled,
    };
    let frame = if let Some(transform) = transform {
        let mut graph = "[0:v:0]setpts=PTS-STARTPTS[program_raw];".to_owned();
        graph.push_str(
            &prism_render::ffmpeg_composited_clip_transform_filter(
                "program_raw",
                "program",
                width,
                height,
                transform,
                effects,
            )
            .map_err(|error| error.to_string())?,
        );
        decoder.decode_video_frame_rgba_filtered_with_control(
            path, time, width, height, &graph, "program", control,
        )
    } else if (width, height) == (source_width, source_height) {
        decoder.decode_video_frame_rgba_with_control(path, 0, time, width, height, control)
    } else {
        let filter = format!("[0:v:0]scale={width}:{height}:flags=bilinear[preview]");
        decoder.decode_video_frame_rgba_filtered_with_control(
            path, time, width, height, &filter, "preview", control,
        )
    }
    .map_err(|e| e.to_string())?;
    Ok((frame, metadata.duration.unwrap_or(RationalTime::ZERO)))
}

pub(super) fn display_timecode(time: RationalTime) -> String {
    display_timecode_at_rate(time, RationalTime::from_integer(30))
}

pub(super) fn display_timecode_at_rate(time: RationalTime, frame_rate: RationalTime) -> String {
    display_timecode_in(
        time,
        prism_timeline::Timecode::new(frame_rate, false).unwrap_or_default(),
    )
}

/// `time` as timecode in `timecode`'s numbering, at the start of the frame
/// it falls in (`docs/QUESTIONS.md`, "Drop-frame timecode").
pub(super) fn display_timecode_in(
    time: RationalTime,
    timecode: prism_timeline::Timecode,
) -> String {
    timecode.format(timecode.frame_at(time).max(0))
}

pub(super) fn timing_text(time: RationalTime) -> super::toolkit::SharedString {
    if time.timescale() == 1 {
        time.value().to_string().into()
    } else {
        format!("{}/{}", time.value(), time.timescale()).into()
    }
}

pub(super) fn parse_timing(text: &str) -> Result<RationalTime, String> {
    let text = text.trim();
    let invalid = || "Enter non-negative seconds (1.5) or a fraction (3/2)".to_owned();
    let time = if let Some((numerator, denominator)) = text.split_once('/') {
        RationalTime::new(
            numerator.trim().parse().map_err(|_| invalid())?,
            denominator.trim().parse().map_err(|_| invalid())?,
        )
    } else if let Some((whole, fraction)) = text.split_once('.') {
        if fraction.is_empty()
            || fraction.len() > 6
            || !fraction.bytes().all(|c| c.is_ascii_digit())
            || !whole.bytes().all(|c| c.is_ascii_digit())
        {
            return Err(invalid());
        }
        let scale = 10_u32
            .checked_pow(u32::try_from(fraction.len()).map_err(|_| invalid())?)
            .ok_or_else(invalid)?;
        let whole: i64 = if whole.is_empty() {
            0
        } else {
            whole.parse().map_err(|_| invalid())?
        };
        let fraction: i64 = fraction.parse().map_err(|_| invalid())?;
        let value = whole
            .checked_mul(i64::from(scale))
            .and_then(|v| v.checked_add(fraction))
            .ok_or_else(invalid)?;
        RationalTime::new(value, scale)
    } else {
        RationalTime::new(text.parse().map_err(|_| invalid())?, 1)
    }
    .map_err(|e| e.to_string())?;
    if time.is_negative() {
        return Err(invalid());
    }
    Ok(time)
}

/// Titles paired with their styles, as the renderer takes them.
fn styled_titles(
    titles: &[(prism_project::Title, prism_project::TitleStyle)],
) -> Vec<(&prism_project::Title, prism_project::TitleStyle)> {
    titles
        .iter()
        .map(|(title, style)| (title, style.clone()))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::source_frame_rate;
    use prism_timeline::RationalTime;

    #[test]
    fn re_timed_clips_step_through_their_source_at_rate_over_speed()
    -> Result<(), prism_timeline::TimeError> {
        let ntsc = RationalTime::new(30_000, 1_001)?;
        assert_eq!(source_frame_rate(ntsc, RationalTime::from_integer(1)), ntsc);
        assert_eq!(
            source_frame_rate(ntsc, RationalTime::from_integer(2)),
            RationalTime::new(15_000, 1_001)?
        );
        assert_eq!(
            source_frame_rate(RationalTime::from_integer(30), RationalTime::new(1, 10)?),
            RationalTime::from_integer(300)
        );
        Ok(())
    }
}
