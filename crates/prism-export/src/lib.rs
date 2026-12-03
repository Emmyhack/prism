//! Validated export adapters with temporary-file finalization.
//!
//! The initial adapter establishes a real single-source MP4 workflow using an
//! explicitly configured `FFmpeg` executable. Multi-clip timeline rendering,
//! effects, and production codec distribution remain separate milestones.

mod captions;
mod codec;
mod inputs;
mod mix_export;
mod retime;
pub use mix_export::render_sequence_audio;
mod sequence_export;

pub use captions::{CaptionExport, caption_title, sidecar_path};
pub use codec::{
    AudioCodec, CodecCapabilities, CodecPolicyError, ContainerFormat, ExportCodecPolicy,
    ResolvedCodecPolicy, VideoCodec, VideoProfile,
};
pub use sequence_export::{
    SequenceAudioTrackPlan, SequenceExportPlan, SequenceMp4ExportRequest, SequenceVideoSegment,
    SequenceVideoTrackPlan, plan_sequence_export,
};

use prism_core::{ClipId, MediaAssetId, SequenceId, TrackId};
use prism_media::{FfprobeInspector, MediaError, StreamKind};
use prism_project::{Project, TrackKind};
use prism_timeline::{RationalTime, RoundingMode, TimeError};
use std::{
    collections::{BTreeMap, BTreeSet},
    ffi::OsString,
    fmt::Write as _,
    fs,
    path::{Path, PathBuf},
    process::{Child, Command, Output, Stdio},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::Duration,
};
use thiserror::Error;
use uuid::Uuid;

/// One exact source range exported to a new MP4 file.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct BasicMp4ExportRequest {
    /// Existing input media path.
    pub source: PathBuf,
    /// Nonnegative source timestamp.
    pub source_start: RationalTime,
    /// Strictly positive source duration.
    pub duration: RationalTime,
    /// New final output path. Existing files are never replaced.
    pub output: PathBuf,
}

/// Cooperative cancellation state shared with an in-flight export.
#[derive(Clone, Debug, Default)]
pub struct ExportCancellation {
    cancelled: Arc<AtomicBool>,
}

/// Stable identifier for a queued export job.
pub type ExportJobId = Uuid;

/// Lifecycle state reported by the export queue.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ExportJobState {
    /// Waiting for an available worker.
    Queued,
    /// Encoder is actively processing the job.
    Running {
        /// Encoder completion percentage from 0 through 100.
        progress_percent: u8,
    },
    /// Export completed and was atomically finalized.
    Completed,
    /// User requested cancellation before completion.
    Cancelled,
    /// Export failed; the message is actionable and safe to display.
    Failed {
        /// Actionable encoder or validation failure.
        message: String,
    },
}

/// Lightweight queue record suitable for UI subscriptions and persistence.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ExportJob {
    /// Stable job identifier.
    pub id: ExportJobId,
    /// Destination selected by the user.
    pub output: PathBuf,
    /// Current lifecycle state.
    pub state: ExportJobState,
}

/// Deterministic in-memory export queue state machine.
///
/// Encoding is intentionally performed by an external worker. This type owns
/// only lifecycle transitions so a UI cannot display progress that has not
/// been reported by the actual encoder.
#[derive(Clone, Debug, Default)]
pub struct ExportQueue {
    jobs: BTreeMap<ExportJobId, ExportJob>,
}

impl ExportQueue {
    /// Creates an empty queue.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Adds a destination to the queue and returns its stable identifier.
    pub fn enqueue(&mut self, output: PathBuf) -> ExportJobId {
        let id = Uuid::new_v4();
        self.jobs.insert(
            id,
            ExportJob {
                id,
                output,
                state: ExportJobState::Queued,
            },
        );
        id
    }

    /// Returns a job snapshot without exposing mutable queue internals.
    #[must_use]
    pub fn get(&self, id: ExportJobId) -> Option<&ExportJob> {
        self.jobs.get(&id)
    }

    /// Returns jobs in stable identifier order.
    pub fn jobs(&self) -> impl Iterator<Item = &ExportJob> {
        self.jobs.values()
    }

    /// Marks a queued job as running at zero progress.
    ///
    /// # Errors
    ///
    /// Returns an error when the job is unknown or is not queued.
    pub fn start(&mut self, id: ExportJobId) -> Result<(), ExportQueueError> {
        let job = self.job_mut(id)?;
        if !matches!(job.state, ExportJobState::Queued) {
            return Err(ExportQueueError::InvalidTransition);
        }
        job.state = ExportJobState::Running {
            progress_percent: 0,
        };
        Ok(())
    }

    /// Reports monotonic encoder progress in the inclusive range 0..=100.
    ///
    /// # Errors
    ///
    /// Returns an error for unknown, terminal, backwards, or out-of-range progress.
    pub fn report_progress(
        &mut self,
        id: ExportJobId,
        progress_percent: u8,
    ) -> Result<(), ExportQueueError> {
        if progress_percent > 100 {
            return Err(ExportQueueError::InvalidProgress);
        }
        let job = self.job_mut(id)?;
        let ExportJobState::Running {
            progress_percent: current,
        } = job.state
        else {
            return Err(ExportQueueError::InvalidTransition);
        };
        if progress_percent < current {
            return Err(ExportQueueError::NonMonotonicProgress);
        }
        job.state = ExportJobState::Running { progress_percent };
        Ok(())
    }

    /// Records successful atomic finalization.
    ///
    /// # Errors
    ///
    /// Returns an error when the job is unknown or has not reached 100 percent.
    pub fn complete(&mut self, id: ExportJobId) -> Result<(), ExportQueueError> {
        let job = self.job_mut(id)?;
        if !matches!(
            job.state,
            ExportJobState::Running {
                progress_percent: 100
            }
        ) {
            return Err(ExportQueueError::InvalidTransition);
        }
        job.state = ExportJobState::Completed;
        Ok(())
    }

    /// Requests cancellation for a queued or running job.
    ///
    /// # Errors
    ///
    /// Returns an error when the job is unknown or already terminal.
    pub fn cancel(&mut self, id: ExportJobId) -> Result<(), ExportQueueError> {
        let job = self.job_mut(id)?;
        if !matches!(
            job.state,
            ExportJobState::Queued | ExportJobState::Running { .. }
        ) {
            return Err(ExportQueueError::InvalidTransition);
        }
        job.state = ExportJobState::Cancelled;
        Ok(())
    }

    /// Records an encoder or validation failure.
    ///
    /// # Errors
    ///
    /// Returns an error when the job is unknown or already terminal.
    pub fn fail(
        &mut self,
        id: ExportJobId,
        message: impl Into<String>,
    ) -> Result<(), ExportQueueError> {
        let job = self.job_mut(id)?;
        if !matches!(
            job.state,
            ExportJobState::Queued | ExportJobState::Running { .. }
        ) {
            return Err(ExportQueueError::InvalidTransition);
        }
        job.state = ExportJobState::Failed {
            message: message.into(),
        };
        Ok(())
    }

    /// Requeues a cancelled or failed job for another real encoder attempt.
    ///
    /// # Errors
    ///
    /// Returns an error when the job is unknown or is not cancelled/failed.
    pub fn retry(&mut self, id: ExportJobId) -> Result<(), ExportQueueError> {
        let job = self.job_mut(id)?;
        if !matches!(
            job.state,
            ExportJobState::Cancelled | ExportJobState::Failed { .. }
        ) {
            return Err(ExportQueueError::InvalidTransition);
        }
        job.state = ExportJobState::Queued;
        Ok(())
    }

    /// Removes a terminal job from the queue and returns its final snapshot.
    ///
    /// # Errors
    ///
    /// Returns an error when the job is unknown or still active.
    pub fn remove(&mut self, id: ExportJobId) -> Result<ExportJob, ExportQueueError> {
        let can_remove = self
            .jobs
            .get(&id)
            .ok_or(ExportQueueError::UnknownJob)
            .map(|job| {
                matches!(
                    job.state,
                    ExportJobState::Completed
                        | ExportJobState::Cancelled
                        | ExportJobState::Failed { .. }
                )
            })?;
        if !can_remove {
            return Err(ExportQueueError::InvalidTransition);
        }
        self.jobs.remove(&id).ok_or(ExportQueueError::UnknownJob)
    }

    fn job_mut(&mut self, id: ExportJobId) -> Result<&mut ExportJob, ExportQueueError> {
        self.jobs.get_mut(&id).ok_or(ExportQueueError::UnknownJob)
    }
}

/// Errors raised when a queue lifecycle transition is invalid.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Error)]
pub enum ExportQueueError {
    /// The supplied identifier is not present in this queue.
    #[error("export job is unknown")]
    UnknownJob,
    /// The job is not in a state that permits this operation.
    #[error("invalid export job state transition")]
    InvalidTransition,
    /// Progress exceeded 100 percent.
    #[error("export progress must be between 0 and 100")]
    InvalidProgress,
    /// Progress moved backwards.
    #[error("export progress must be monotonic")]
    NonMonotonicProgress,
}

impl ExportCancellation {
    /// Creates a non-cancelled token.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Requests cancellation of an in-flight encoder.
    pub fn cancel(&self) {
        self.cancelled.store(true, Ordering::Release);
    }

    /// Returns whether cancellation has been requested.
    #[must_use]
    pub fn is_cancelled(&self) -> bool {
        self.cancelled.load(Ordering::Acquire)
    }
}

/// Output settings for rendering one planned video track.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SingleTrackMp4ExportRequest {
    /// Final encoded width in pixels.
    pub width: u32,
    /// Final encoded height in pixels.
    pub height: u32,
    /// Exact positive output frame rate.
    pub frame_rate: RationalTime,
    /// Target video bitrate in kilobits per second.
    pub video_bitrate_kbps: u32,
    /// New final output path. Existing files are never replaced.
    pub output: PathBuf,
}

/// Output settings for a synchronized video-plus-audio export.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct VideoAudioMp4ExportRequest {
    /// Final encoded width in pixels.
    pub width: u32,
    /// Final encoded height in pixels.
    pub height: u32,
    /// Exact positive output frame rate.
    pub frame_rate: RationalTime,
    /// Target video bitrate in kilobits per second.
    pub video_bitrate_kbps: u32,
    /// Target AAC audio bitrate in kilobits per second.
    pub audio_bitrate_kbps: u32,
    /// New final output path. Existing files are never replaced.
    pub output: PathBuf,
}

/// Validated initial export presets with explicit geometry, frame rate, and
/// video bitrate policy.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ExportPreset {
    /// 1920×1080 at 30000/1001 fps.
    Youtube1080p,
    /// 3840×2160 at 30000/1001 fps.
    Youtube4k,
    /// Vertical 1080×1920 at 30000/1001 fps.
    Vertical1080p,
    /// Square 1080×1080 at 30000/1001 fps.
    Square1080p,
}

impl ExportPreset {
    /// Returns the stable user-facing identifier for this preset.
    #[must_use]
    pub const fn identifier(self) -> &'static str {
        match self {
            Self::Youtube1080p => "youtube-1080p",
            Self::Youtube4k => "youtube-4k",
            Self::Vertical1080p => "vertical-1080x1920",
            Self::Square1080p => "square-1080x1080",
        }
    }

    /// Parses a stable user-facing preset identifier.
    ///
    /// # Errors
    ///
    /// Returns [`ExportError::UnknownPreset`] for unsupported identifiers.
    pub fn parse(name: &str) -> Result<Self, ExportError> {
        match name {
            "youtube-1080p" => Ok(Self::Youtube1080p),
            "youtube-4k" => Ok(Self::Youtube4k),
            "vertical-1080x1920" => Ok(Self::Vertical1080p),
            "square-1080x1080" => Ok(Self::Square1080p),
            _ => Err(ExportError::UnknownPreset(name.to_owned())),
        }
    }

    /// Returns exact dimensions, frame rate, and target bitrate for this preset.
    #[must_use]
    pub fn settings(self) -> (u32, u32, RationalTime, u32) {
        let frame_rate = RationalTime::new(30_000, 1_001)
            .unwrap_or_else(|_| unreachable!("built-in preset frame rate is valid"));
        match self {
            Self::Youtube1080p => (1920, 1080, frame_rate, 8_000),
            Self::Youtube4k => (3840, 2160, frame_rate, 35_000),
            Self::Vertical1080p => (1080, 1920, frame_rate, 8_000),
            Self::Square1080p => (1080, 1080, frame_rate, 8_000),
        }
    }

    /// Returns the target AAC audio bitrate for this preset.
    #[must_use]
    pub const fn audio_bitrate_kbps(self) -> u32 {
        192
    }
}

impl SingleTrackMp4ExportRequest {
    /// Creates a request from a validated preset and output path.
    #[must_use]
    pub fn from_preset(preset: ExportPreset, output: PathBuf) -> Self {
        let (width, height, frame_rate, video_bitrate_kbps) = preset.settings();
        Self {
            width,
            height,
            frame_rate,
            video_bitrate_kbps,
            output,
        }
    }
}

impl VideoAudioMp4ExportRequest {
    /// Creates a synchronized video/audio request from a preset and output.
    #[must_use]
    pub fn from_preset(preset: ExportPreset, output: PathBuf) -> Self {
        let (width, height, frame_rate, video_bitrate_kbps) = preset.settings();
        Self {
            width,
            height,
            frame_rate,
            video_bitrate_kbps,
            audio_bitrate_kbps: preset.audio_bitrate_kbps(),
            output,
        }
    }
}

/// Facts independently observed before finalizing an export.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ExportReport {
    /// Finalized output path.
    pub output: PathBuf,
    /// Finalized file length.
    pub byte_length: u64,
    /// Probed output duration.
    pub duration: RationalTime,
    /// Whether the finalized output contains a video stream.
    pub has_video: bool,
    /// Whether the finalized output contains an audio stream.
    pub has_audio: bool,
}

/// One exact segment in a single-video-track export plan.
#[derive(Clone, Debug, PartialEq)]
pub enum SequenceExportSegment {
    /// Transparent/black sequence time without a clip on the selected track.
    Gap {
        /// Exact start in sequence time.
        timeline_start: RationalTime,
        /// Exact positive gap duration.
        duration: RationalTime,
    },
    /// One nondestructive source range placed on the selected track.
    Clip {
        /// Authoritative clip identifier.
        clip_id: ClipId,
        /// Referenced source asset.
        media_id: MediaAssetId,
        /// Exact start in sequence time.
        timeline_start: RationalTime,
        /// Exact start in source media time.
        source_start: RationalTime,
        /// Exact timeline duration; the source read is `duration * speed`.
        duration: RationalTime,
        /// Clip speed.
        speed: RationalTime,
        /// Evaluated linear audio gain for this segment.
        gain: f32,
    },
}

/// Deterministic export interpretation of one video track.
#[derive(Clone, Debug, PartialEq)]
pub struct SingleTrackExportPlan {
    /// Source sequence.
    pub sequence_id: SequenceId,
    /// Selected video track.
    pub track_id: TrackId,
    /// Ordered, contiguous segments from zero through the final clip end.
    pub segments: Vec<SequenceExportSegment>,
    /// Exact plan duration, or zero for an empty track.
    pub duration: RationalTime,
}

/// Deterministic export interpretation of one audio track.
#[derive(Clone, Debug, PartialEq)]
pub struct SingleAudioTrackExportPlan {
    /// Source sequence.
    pub sequence_id: SequenceId,
    /// Selected audio track.
    pub track_id: TrackId,
    /// Ordered, contiguous segments from zero through the final clip end.
    pub segments: Vec<SequenceExportSegment>,
    /// Exact plan duration, or zero for an empty track.
    pub duration: RationalTime,
}

/// Basic export failures.
#[derive(Debug, Error)]
pub enum ExportError {
    /// User supplied an unsupported export preset identifier.
    #[error("unknown export preset: {0}")]
    UnknownPreset(String),
    /// Requested sequence was absent from the project.
    #[error("export sequence does not exist")]
    SequenceNotFound,
    /// Requested track was absent from the selected sequence.
    #[error("export track does not exist in the sequence")]
    TrackNotFound,
    /// The initial sequence exporter only accepts video tracks.
    #[error("export track is not a video track")]
    TrackIsNotVideo,
    /// The audio planning path was given a video track.
    #[error("export track is not an audio track")]
    TrackIsNotAudio,
    /// Hidden tracks cannot be selected as visible export output.
    #[error("export track is hidden")]
    TrackHidden,
    /// Muted audio tracks cannot be selected as audible export output.
    #[error("export audio track is muted")]
    TrackMuted,
    /// Track clips were overlapping, out of order, or otherwise invalid.
    #[error("export track layout is invalid")]
    InvalidTrackLayout,
    /// The selected track contains transitions whose source handles cannot yet
    /// be represented by the export plan.
    #[error("transition rendering requires validated source handles")]
    TransitionSourceHandlesRequired,
    /// A transition requires media outside an available source range.
    #[error("transition source handle is unavailable for clip {0:?}")]
    SourceHandleUnavailable(ClipId),
    /// A planned clip references media absent from the project.
    #[error("planned export clip references missing media")]
    MissingMedia,
    /// The selected track has no clips and therefore no duration.
    #[error("selected export track is empty")]
    EmptyPlan,
    /// Explicit sequence output dimensions or frame rate were invalid.
    #[error("sequence export video settings are invalid")]
    InvalidVideoSettings,
    /// Requested dimensions do not match the sequence's persisted canvas.
    #[error(
        "export dimensions {requested_width}x{requested_height} do not match sequence canvas {canvas_width}x{canvas_height}"
    )]
    SequenceCanvasMismatch {
        /// Persisted canvas width.
        canvas_width: u32,
        /// Persisted canvas height.
        canvas_height: u32,
        /// Requested export width.
        requested_width: u32,
        /// Requested export height.
        requested_height: u32,
    },
    /// Shared title layout or rasterization failed.
    #[error("title rendering failed: {0}")]
    TitleRender(#[from] prism_render::TitleRenderError),
    /// The caption sidecar would replace an existing file.
    #[error("{0} already exists; Prism does not replace files")]
    SidecarExists(PathBuf),
    /// A dissolve touches a held clip, which export does not blend yet.
    #[error("a dissolve touches a held clip; remove the dissolve or the frame hold to export")]
    DissolveOnHeldClip,
    /// Input source does not exist as a regular file.
    #[error("export source is not a regular file: {0}")]
    InvalidSource(PathBuf),
    /// Output already exists and will not be overwritten.
    #[error("export output already exists: {0}")]
    OutputExists(PathBuf),
    /// Output has no existing parent directory.
    #[error("export output parent is unavailable: {0}")]
    InvalidOutputParent(PathBuf),
    /// Source start was before zero or duration was not positive.
    #[error("export range must have a nonnegative start and positive duration")]
    InvalidRange,
    /// Exact timestamp conversion failed.
    #[error("export time conversion failed: {0}")]
    Time(#[from] TimeError),
    /// Video and audio plans do not cover the same exact duration.
    #[error("video and audio export plans have different durations")]
    MismatchedPlanDuration,
    /// The encoder process could not start or file finalization failed.
    #[error("export I/O failed: {0}")]
    Io(#[from] std::io::Error),
    /// The encoder process reported failure.
    #[error("encoder failed with status {status}: {stderr}")]
    Encoder {
        /// Process exit status when available.
        status: i32,
        /// Diagnostic output with lossy UTF-8 conversion.
        stderr: String,
    },
    /// Shared mix rendering or source audio decoding failed.
    #[error("export audio could not be rendered: {0}")]
    AudioDecode(String),
    /// An audible clip's media has no audio stream.
    #[error("export audio source has no audio stream: {0}")]
    MissingAudioStream(PathBuf),
    /// The caller cancelled the encoder before finalization.
    #[error("export cancelled")]
    Cancelled,
    /// Independent output inspection failed.
    #[error("export validation probe failed: {0}")]
    Probe(#[from] MediaError),
    /// The encoder output was empty or lacked required video/duration evidence.
    #[error("encoded output failed validation: {0}")]
    InvalidOutput(&'static str),
}

/// Builds contiguous export timing for one authoritative video track.
///
/// Gaps before or between clips are explicit plan segments. No trailing gap is
/// invented because the current sequence model has no independent duration.
///
/// # Errors
///
/// Returns [`ExportError`] for missing/wrong-kind objects or exact-time
/// arithmetic overflow.
pub fn plan_single_video_track(
    project: &Project,
    sequence_id: SequenceId,
    track_id: TrackId,
) -> Result<SingleTrackExportPlan, ExportError> {
    let sequence = project
        .sequences
        .get(&sequence_id)
        .ok_or(ExportError::SequenceNotFound)?;
    let track = sequence
        .tracks
        .iter()
        .find(|track| track.id == track_id)
        .ok_or(ExportError::TrackNotFound)?;
    if track.kind != TrackKind::Video {
        return Err(ExportError::TrackIsNotVideo);
    }
    if !track.visible {
        return Err(ExportError::TrackHidden);
    }
    let clip_ids = track
        .clips
        .iter()
        .map(|clip| clip.id)
        .collect::<BTreeSet<_>>();
    if sequence.transitions.iter().any(|transition| {
        clip_ids.contains(&transition.outgoing_clip) || clip_ids.contains(&transition.incoming_clip)
    }) {
        return Err(ExportError::TransitionSourceHandlesRequired);
    }
    let mut cursor = RationalTime::ZERO;
    let mut segments = Vec::with_capacity(track.clips.len().saturating_mul(2));
    for clip in &track.clips {
        if clip.timeline_start < cursor || !clip.source_duration.is_positive() {
            return Err(ExportError::InvalidTrackLayout);
        }
        if clip.timeline_start > cursor {
            segments.push(SequenceExportSegment::Gap {
                timeline_start: cursor,
                duration: clip.timeline_start.checked_sub(cursor)?,
            });
        }
        segments.push(SequenceExportSegment::Clip {
            clip_id: clip.id,
            media_id: clip.media_id,
            timeline_start: clip.timeline_start,
            source_start: clip.source_start,
            duration: clip.timeline_duration()?,
            speed: clip.speed,
            gain: 1.0,
        });
        cursor = clip.timeline_end()?;
    }
    Ok(SingleTrackExportPlan {
        sequence_id,
        track_id,
        segments,
        duration: cursor,
    })
}

/// Builds contiguous export timing for one authoritative audio track.
///
/// Audio gaps are explicit silence segments. The plan does not mix samples or
/// launch an encoder; it is the validated timing contract consumed by the
/// future audio render/mix stage.
///
/// # Errors
///
/// Returns [`ExportError`] for missing/wrong-kind/muted objects or exact-time
/// arithmetic overflow.
pub fn plan_single_audio_track(
    project: &Project,
    sequence_id: SequenceId,
    track_id: TrackId,
) -> Result<SingleAudioTrackExportPlan, ExportError> {
    let sequence = project
        .sequences
        .get(&sequence_id)
        .ok_or(ExportError::SequenceNotFound)?;
    let track = sequence
        .tracks
        .iter()
        .find(|track| track.id == track_id)
        .ok_or(ExportError::TrackNotFound)?;
    if track.kind != TrackKind::Audio {
        return Err(ExportError::TrackIsNotAudio);
    }
    if track.muted {
        return Err(ExportError::TrackMuted);
    }
    let mut cursor = RationalTime::ZERO;
    let mut segments = Vec::with_capacity(track.clips.len().saturating_mul(2));
    for clip in &track.clips {
        if clip.timeline_start < cursor || !clip.source_duration.is_positive() {
            return Err(ExportError::InvalidTrackLayout);
        }
        if clip.timeline_start > cursor {
            segments.push(SequenceExportSegment::Gap {
                timeline_start: cursor,
                duration: clip.timeline_start.checked_sub(cursor)?,
            });
        }
        if project
            .clip_keyframes(clip.id)
            .iter()
            .any(|keyframe| keyframe.property == prism_project::AnimatedProperty::AudioGain)
        {
            let frame_duration = project
                .sequence_frame_duration(sequence_id)
                .ok_or(ExportError::InvalidTrackLayout)?;
            let length = clip.timeline_duration()?;
            let mut elapsed = RationalTime::ZERO;
            while elapsed < length {
                let duration = length.checked_sub(elapsed)?.min(frame_duration);
                segments.push(SequenceExportSegment::Clip {
                    clip_id: clip.id,
                    media_id: clip.media_id,
                    timeline_start: clip.timeline_start.checked_add(elapsed)?,
                    source_start: clip.source_start.checked_add(clip.source_span(elapsed)?)?,
                    duration,
                    speed: clip.speed,
                    gain: project.evaluate_clip_property(
                        clip,
                        prism_project::AnimatedProperty::AudioGain,
                        elapsed,
                    ),
                });
                elapsed = elapsed.checked_add(duration)?;
            }
        } else {
            segments.push(SequenceExportSegment::Clip {
                clip_id: clip.id,
                media_id: clip.media_id,
                timeline_start: clip.timeline_start,
                source_start: clip.source_start,
                duration: clip.timeline_duration()?,
                speed: clip.speed,
                gain: 1.0,
            });
        }
        cursor = clip.timeline_end()?;
    }
    Ok(SingleAudioTrackExportPlan {
        sequence_id,
        track_id,
        segments,
        duration: cursor,
    })
}

/// Builds the deterministic `FFmpeg` filter fragment for one audio plan.
///
/// Prism's exporters no longer use it: they render audio through the shared
/// mix renderer. It remains for callers that build their own graphs.
///
/// The caller must provide one audio input for each plan segment in the same
/// order (silence inputs for [`SequenceExportSegment::Gap`] and trimmed media
/// inputs for clips). `input_offset` is the first `FFmpeg` input index reserved
/// for these segments. The returned `[outa]` label is stable for composition
/// with the video graph.
#[must_use]
pub fn build_audio_concat_filter(plan: &SingleAudioTrackExportPlan, input_offset: usize) -> String {
    if plan.segments.is_empty() {
        return "anullsrc=r=48000:cl=stereo,atrim=duration=0[outa]".to_owned();
    }
    let mut filter = String::new();
    for (segment_index, segment) in plan.segments.iter().enumerate() {
        let input_index = input_offset + segment_index;
        match segment {
            SequenceExportSegment::Clip { gain, speed, .. } => {
                let tempo = prism_media::atempo_filter(*speed);
                let tempo = if tempo.is_empty() {
                    tempo
                } else {
                    format!(",{tempo}")
                };
                let _ = write!(
                    filter,
                    "[{input_index}:a:0]aresample=async=1:first_pts=0,volume={gain:.9}{tempo},asetpts=PTS-STARTPTS[a{segment_index}];"
                );
            }
            SequenceExportSegment::Gap { .. } => {
                let _ = write!(
                    filter,
                    "[{input_index}:a:0]aresample=async=1:first_pts=0,asetpts=PTS-STARTPTS[a{segment_index}];"
                );
            }
        }
    }
    for segment_index in 0..plan.segments.len() {
        let _ = write!(filter, "[a{segment_index}]");
    }
    let _ = write!(filter, "concat=n={}:v=0:a=1[outa]", plan.segments.len());
    filter
}

/// Explicit `FFmpeg`/ffprobe adapter for the initial validated MP4 workflow.
#[derive(Clone, Debug)]
pub struct BasicMp4Exporter {
    ffmpeg: PathBuf,
    ffprobe: PathBuf,
    h264: Option<prism_media::H264Encoder>,
}

impl BasicMp4Exporter {
    /// Creates an exporter using explicit executable paths.
    #[must_use]
    pub fn new(ffmpeg: impl Into<PathBuf>, ffprobe: impl Into<PathBuf>) -> Self {
        Self {
            ffmpeg: ffmpeg.into(),
            ffprobe: ffprobe.into(),
            h264: None,
        }
    }

    /// Uses `encoder` for H.264 instead of detecting one from `ffmpeg`.
    #[must_use]
    pub const fn with_h264_encoder(mut self, encoder: prism_media::H264Encoder) -> Self {
        self.h264 = Some(encoder);
        self
    }

    /// The H.264 encoder: the override, else the best one `ffmpeg` offers.
    fn h264(&self) -> Result<prism_media::H264Encoder, ExportError> {
        match self.h264 {
            Some(encoder) => Ok(encoder),
            None => Ok(prism_media::detect_h264_encoder(&self.ffmpeg)?),
        }
    }

    /// Encodes, independently validates, and finalizes a basic MP4 export.
    ///
    /// The temporary file is created beside the destination so no-clobber link
    /// finalization remains on the same filesystem. Existing destinations are
    /// refused, including if one appears during encoding.
    ///
    /// # Errors
    ///
    /// Returns [`ExportError`] for invalid paths/ranges, encoder failure,
    /// validation failure, or atomic finalization failure.
    pub fn export(&self, request: &BasicMp4ExportRequest) -> Result<ExportReport, ExportError> {
        self.export_with_cancellation(request, None)
    }

    /// Encodes an export while polling a cooperative cancellation token.
    ///
    /// # Errors
    ///
    /// Returns [`ExportError::Cancelled`] when cancellation is requested, or
    /// the same errors as [`Self::export`] for all other failures.
    pub fn export_with_cancellation(
        &self,
        request: &BasicMp4ExportRequest,
        cancellation: Option<&ExportCancellation>,
    ) -> Result<ExportReport, ExportError> {
        validate_request(request)?;
        if cancellation.is_some_and(ExportCancellation::is_cancelled) {
            return Err(ExportError::Cancelled);
        }
        let temporary = temporary_output_path(&request.output)?;
        let guard = TemporaryExport::new(temporary);
        let start = format_timestamp(request.source_start)?;
        let duration = format_timestamp(request.duration)?;
        let mut command = Command::new(&self.ffmpeg);
        command
            .args(["-v", "error", "-ss", &start, "-t", &duration, "-i"])
            .arg(&request.source)
            .args(["-map", "0:v:0", "-map", "0:a:0?"])
            .args(self.h264()?.high_quality_arguments())
            .args(["-c:a", "aac", "-movflags", "+faststart", "-f", "mp4", "-y"])
            .arg(guard.path());
        let output = run_encoder(command, cancellation)?;
        if !output.status.success() {
            return Err(ExportError::Encoder {
                status: output.status.code().unwrap_or(-1),
                stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
            });
        }
        let metadata = FfprobeInspector::new(&self.ffprobe).inspect(guard.path())?;
        let byte_length = fs::metadata(guard.path())?.len();
        if byte_length == 0 {
            return Err(ExportError::InvalidOutput("file is empty"));
        }
        let duration = metadata
            .duration
            .ok_or(ExportError::InvalidOutput("duration is missing"))?;
        if !duration.is_positive() {
            return Err(ExportError::InvalidOutput("duration is not positive"));
        }
        let has_video = metadata
            .streams
            .iter()
            .any(|stream| matches!(stream.kind, StreamKind::Video(_)));
        if !has_video {
            return Err(ExportError::InvalidOutput("video stream is missing"));
        }
        let has_audio = metadata
            .streams
            .iter()
            .any(|stream| matches!(stream.kind, StreamKind::Audio(_)));
        guard.finalize(&request.output)?;
        Ok(ExportReport {
            output: request.output.clone(),
            byte_length,
            duration,
            has_video,
            has_audio,
        })
    }

    /// Renders one planned video track, including deterministic black gaps.
    ///
    /// All clips are scaled to the explicitly requested output dimensions and
    /// concatenated in plan order. This initial path emits video only.
    ///
    /// # Errors
    ///
    /// Returns [`ExportError`] for invalid project/layout/settings, missing
    /// media, encoder/probe failure, or finalization failure.
    pub fn export_single_video_track(
        &self,
        project: &Project,
        sequence_id: SequenceId,
        track_id: TrackId,
        request: &SingleTrackMp4ExportRequest,
    ) -> Result<ExportReport, ExportError> {
        self.export_single_video_track_with_cancellation(
            project,
            sequence_id,
            track_id,
            request,
            None,
        )
    }

    /// Renders a video track while polling a cooperative cancellation token.
    ///
    /// # Errors
    ///
    /// Returns [`ExportError::Cancelled`] before encoder launch or while the
    /// encoder is running when cancellation is requested.
    pub fn export_single_video_track_with_cancellation(
        &self,
        project: &Project,
        sequence_id: SequenceId,
        track_id: TrackId,
        request: &SingleTrackMp4ExportRequest,
        cancellation: Option<&ExportCancellation>,
    ) -> Result<ExportReport, ExportError> {
        let plan = plan_single_video_track(project, sequence_id, track_id)?;
        if plan.segments.is_empty() {
            return Err(ExportError::EmptyPlan);
        }
        if request.width == 0
            || request.height == 0
            || !request.frame_rate.is_positive()
            || request.video_bitrate_kbps == 0
            || u64::from(request.width)
                .checked_mul(u64::from(request.height))
                .is_none_or(|pixels| pixels > 134_217_728)
        {
            return Err(ExportError::InvalidVideoSettings);
        }
        validate_output_path(&request.output)?;
        if cancellation.is_some_and(ExportCancellation::is_cancelled) {
            return Err(ExportError::Cancelled);
        }
        let temporary = temporary_output_path(&request.output)?;
        let guard = TemporaryExport::new(temporary);
        let h264 = self.h264()?;
        let mut arguments = build_sequence_ffmpeg_arguments(project, &plan, request)?;
        arguments.extend([
            OsString::from("-r"),
            OsString::from(format!(
                "{}/{}",
                request.frame_rate.value(),
                request.frame_rate.timescale()
            )),
        ]);
        arguments.extend(
            h264.bitrate_arguments(request.video_bitrate_kbps)
                .into_iter()
                .map(OsString::from),
        );
        arguments.extend([
            OsString::from("-movflags"),
            OsString::from("+faststart"),
            OsString::from("-f"),
            OsString::from("mp4"),
            OsString::from("-y"),
            guard.path().as_os_str().to_owned(),
        ]);
        let mut command = Command::new(&self.ffmpeg);
        command.args(arguments);
        let output = run_encoder(command, cancellation)?;
        if !output.status.success() {
            return Err(ExportError::Encoder {
                status: output.status.code().unwrap_or(-1),
                stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
            });
        }
        let report = validate_temporary_output(&self.ffprobe, guard.path(), &request.output)?;
        guard.finalize(&request.output)?;
        Ok(report)
    }

    /// Renders one visible video track and one unmuted audio track into MP4.
    ///
    /// Both plans must cover the same exact duration. Audio gaps become
    /// explicit silence inputs and source ranges remain nondestructive.
    ///
    /// # Errors
    ///
    /// Returns [`ExportError`] for invalid plans/settings, encoder/probe
    /// failure, cancellation, or finalization failure.
    pub fn export_single_video_audio_track(
        &self,
        project: &Project,
        sequence_id: SequenceId,
        video_track_id: TrackId,
        audio_track_id: TrackId,
        request: &VideoAudioMp4ExportRequest,
    ) -> Result<ExportReport, ExportError> {
        self.export_single_video_audio_track_with_cancellation(
            project,
            sequence_id,
            video_track_id,
            audio_track_id,
            request,
            None,
        )
    }

    /// Combined video/audio export with cooperative cancellation.
    ///
    /// # Errors
    ///
    /// Returns [`ExportError`] for invalid plans/settings, encoder/probe
    /// failure, cancellation, or finalization failure.
    pub fn export_single_video_audio_track_with_cancellation(
        &self,
        project: &Project,
        sequence_id: SequenceId,
        video_track_id: TrackId,
        audio_track_id: TrackId,
        request: &VideoAudioMp4ExportRequest,
        cancellation: Option<&ExportCancellation>,
    ) -> Result<ExportReport, ExportError> {
        let video_plan = plan_single_video_track(project, sequence_id, video_track_id)?;
        let audio_plan = plan_single_audio_track(project, sequence_id, audio_track_id)?;
        if video_plan.segments.is_empty() || audio_plan.segments.is_empty() {
            return Err(ExportError::EmptyPlan);
        }
        if video_plan.duration != audio_plan.duration {
            return Err(ExportError::MismatchedPlanDuration);
        }
        if request.width == 0
            || request.height == 0
            || !request.frame_rate.is_positive()
            || request.video_bitrate_kbps == 0
            || request.audio_bitrate_kbps == 0
            || u64::from(request.width)
                .checked_mul(u64::from(request.height))
                .is_none_or(|pixels| pixels > 134_217_728)
        {
            return Err(ExportError::InvalidVideoSettings);
        }
        validate_output_path(&request.output)?;
        if cancellation.is_some_and(ExportCancellation::is_cancelled) {
            return Err(ExportError::Cancelled);
        }
        let temporary = temporary_output_path(&request.output)?;
        let guard = TemporaryExport::new(temporary);
        let mix = mix_export::MixAudioFile::render_track(
            (&self.ffmpeg, &self.ffprobe),
            project,
            (sequence_id, audio_track_id),
            audio_plan.duration,
            guard.path(),
            cancellation,
        )?;
        let arguments = build_video_audio_ffmpeg_arguments(
            project,
            &video_plan,
            mix.path(),
            request,
            guard.path(),
            self.h264()?,
        )?;
        let mut command = Command::new(&self.ffmpeg);
        command.args(arguments);
        let output = run_encoder(command, cancellation)?;
        if !output.status.success() {
            return Err(ExportError::Encoder {
                status: output.status.code().unwrap_or(-1),
                stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
            });
        }
        let report =
            validate_temporary_output_with_audio(&self.ffprobe, guard.path(), &request.output)?;
        guard.finalize(&request.output)?;
        Ok(report)
    }
}

fn run_encoder(
    mut command: Command,
    cancellation: Option<&ExportCancellation>,
) -> Result<Output, ExportError> {
    let Some(cancellation) = cancellation else {
        return Ok(command.output()?);
    };
    command.stderr(Stdio::piped());
    let mut child: Child = command.spawn()?;
    loop {
        if cancellation.is_cancelled() {
            child.kill()?;
            let _ = child.wait();
            return Err(ExportError::Cancelled);
        }
        if child.try_wait()?.is_some() {
            return Ok(child.wait_with_output()?);
        }
        thread::sleep(Duration::from_millis(10));
    }
}

fn build_sequence_ffmpeg_arguments(
    project: &Project,
    plan: &SingleTrackExportPlan,
    request: &SingleTrackMp4ExportRequest,
) -> Result<Vec<OsString>, ExportError> {
    let mut arguments = vec![OsString::from("-v"), OsString::from("error")];
    for segment in &plan.segments {
        match segment {
            SequenceExportSegment::Gap { duration, .. } => arguments.extend([
                OsString::from("-f"),
                OsString::from("lavfi"),
                OsString::from("-t"),
                OsString::from(format_timestamp(*duration)?),
                OsString::from("-i"),
                OsString::from(format!(
                    "color=c=black:s={}x{}:r={}/{}",
                    request.width,
                    request.height,
                    request.frame_rate.value(),
                    request.frame_rate.timescale()
                )),
            ]),
            SequenceExportSegment::Clip {
                media_id,
                source_start,
                duration,
                speed,
                ..
            } => {
                let source = project
                    .media
                    .get(media_id)
                    .ok_or(ExportError::MissingMedia)?;
                let source_path = PathBuf::from(&source.source_path);
                if !source_path.is_file() {
                    return Err(ExportError::InvalidSource(source_path));
                }
                let span = retime::source_span(*duration, *speed)?;
                arguments.extend(inputs::media_input(source_path, *source_start, span)?);
            }
        }
    }
    arguments.extend([
        OsString::from("-filter_complex"),
        OsString::from(build_concat_filter(plan, request)),
        OsString::from("-map"),
        OsString::from("[outv]"),
    ]);
    Ok(arguments)
}

fn build_video_audio_ffmpeg_arguments(
    project: &Project,
    video_plan: &SingleTrackExportPlan,
    mix_audio: &Path,
    request: &VideoAudioMp4ExportRequest,
    output: &Path,
    h264: prism_media::H264Encoder,
) -> Result<Vec<OsString>, ExportError> {
    let mut arguments = vec![OsString::from("-v"), OsString::from("error")];
    append_video_inputs(&mut arguments, project, video_plan, request)?;
    arguments.extend([
        OsString::from("-f"),
        OsString::from("f32le"),
        OsString::from("-ar"),
        OsString::from(prism_audio::MIX_SAMPLE_RATE.to_string()),
        OsString::from("-ch_layout"),
        OsString::from("stereo"),
        OsString::from("-i"),
        mix_audio.as_os_str().to_owned(),
    ]);
    let audio_input = video_plan.segments.len();
    let filter = build_concat_filter(
        video_plan,
        &SingleTrackMp4ExportRequest {
            width: request.width,
            height: request.height,
            frame_rate: request.frame_rate,
            video_bitrate_kbps: request.video_bitrate_kbps,
            output: output.to_path_buf(),
        },
    );
    arguments.extend([
        OsString::from("-filter_complex"),
        OsString::from(filter),
        OsString::from("-map"),
        OsString::from("[outv]"),
        OsString::from("-map"),
        OsString::from(format!("{audio_input}:a:0")),
        OsString::from("-r"),
        OsString::from(format!(
            "{}/{}",
            request.frame_rate.value(),
            request.frame_rate.timescale()
        )),
    ]);
    arguments.extend(
        h264.bitrate_arguments(request.video_bitrate_kbps)
            .into_iter()
            .map(OsString::from),
    );
    arguments.extend([
        OsString::from("-c:a"),
        OsString::from("aac"),
        OsString::from("-b:a"),
        OsString::from(format!("{}k", request.audio_bitrate_kbps)),
        OsString::from("-movflags"),
        OsString::from("+faststart"),
        OsString::from("-f"),
        OsString::from("mp4"),
        OsString::from("-y"),
        output.as_os_str().to_owned(),
    ]);
    Ok(arguments)
}

fn append_video_inputs(
    arguments: &mut Vec<OsString>,
    project: &Project,
    plan: &SingleTrackExportPlan,
    request: &VideoAudioMp4ExportRequest,
) -> Result<(), ExportError> {
    for segment in &plan.segments {
        match segment {
            SequenceExportSegment::Gap { duration, .. } => arguments.extend([
                OsString::from("-f"),
                OsString::from("lavfi"),
                OsString::from("-t"),
                OsString::from(format_timestamp(*duration)?),
                OsString::from("-i"),
                OsString::from(format!(
                    "color=c=black:s={}x{}:r={}/{}",
                    request.width,
                    request.height,
                    request.frame_rate.value(),
                    request.frame_rate.timescale()
                )),
            ]),
            SequenceExportSegment::Clip { .. } => append_source_input(arguments, project, segment)?,
        }
    }
    Ok(())
}

fn append_source_input(
    arguments: &mut Vec<OsString>,
    project: &Project,
    segment: &SequenceExportSegment,
) -> Result<(), ExportError> {
    let SequenceExportSegment::Clip {
        media_id,
        source_start,
        duration,
        speed,
        ..
    } = segment
    else {
        return Ok(());
    };
    let source = project
        .media
        .get(media_id)
        .ok_or(ExportError::MissingMedia)?;
    let source_path = PathBuf::from(&source.source_path);
    if !source_path.is_file() {
        return Err(ExportError::InvalidSource(source_path));
    }
    let span = retime::source_span(*duration, *speed)?;
    arguments.extend(inputs::media_input(source_path, *source_start, span)?);
    Ok(())
}

fn build_concat_filter(
    plan: &SingleTrackExportPlan,
    request: &SingleTrackMp4ExportRequest,
) -> String {
    let mut filter = String::new();
    for (index, segment) in plan.segments.iter().enumerate() {
        let pts = match segment {
            SequenceExportSegment::Clip { speed, .. } => retime::reset_pts(*speed),
            SequenceExportSegment::Gap { .. } => retime::reset_pts(RationalTime::from_integer(1)),
        };
        let _ = write!(
            filter,
            "[{index}:v:0]scale={}:{},setsar=1,{pts}[v{index}];",
            request.width, request.height
        );
    }
    for index in 0..plan.segments.len() {
        let _ = write!(filter, "[v{index}]");
    }
    let _ = write!(filter, "concat=n={}:v=1:a=0[outv]", plan.segments.len());
    filter
}

fn validate_request(request: &BasicMp4ExportRequest) -> Result<(), ExportError> {
    if !request.source.is_file() {
        return Err(ExportError::InvalidSource(request.source.clone()));
    }
    if !request.source_start.is_non_negative() || !request.duration.is_positive() {
        return Err(ExportError::InvalidRange);
    }
    validate_output_path(&request.output)
}

fn validate_output_path(output: &Path) -> Result<(), ExportError> {
    if output.exists() {
        return Err(ExportError::OutputExists(output.to_path_buf()));
    }
    let parent = output
        .parent()
        .filter(|parent| parent.is_dir())
        .ok_or_else(|| ExportError::InvalidOutputParent(output.to_path_buf()))?;
    if parent.as_os_str().is_empty() {
        return Err(ExportError::InvalidOutputParent(output.to_path_buf()));
    }
    Ok(())
}

fn validate_temporary_output(
    ffprobe: &Path,
    temporary: &Path,
    final_output: &Path,
) -> Result<ExportReport, ExportError> {
    let metadata = FfprobeInspector::new(ffprobe).inspect(temporary)?;
    let byte_length = fs::metadata(temporary)?.len();
    if byte_length == 0 {
        return Err(ExportError::InvalidOutput("file is empty"));
    }
    let duration = metadata
        .duration
        .ok_or(ExportError::InvalidOutput("duration is missing"))?;
    if !duration.is_positive() {
        return Err(ExportError::InvalidOutput("duration is not positive"));
    }
    let has_video = metadata
        .streams
        .iter()
        .any(|stream| matches!(stream.kind, StreamKind::Video(_)));
    if !has_video {
        return Err(ExportError::InvalidOutput("video stream is missing"));
    }
    let has_audio = metadata
        .streams
        .iter()
        .any(|stream| matches!(stream.kind, StreamKind::Audio(_)));
    Ok(ExportReport {
        output: final_output.to_path_buf(),
        byte_length,
        duration,
        has_video,
        has_audio,
    })
}

fn validate_temporary_output_with_audio(
    ffprobe: &Path,
    temporary: &Path,
    final_output: &Path,
) -> Result<ExportReport, ExportError> {
    let report = validate_temporary_output(ffprobe, temporary, final_output)?;
    if !report.has_audio {
        return Err(ExportError::InvalidOutput("audio stream is missing"));
    }
    Ok(report)
}

fn format_timestamp(time: RationalTime) -> Result<String, ExportError> {
    let nanoseconds = time.to_ticks(1_000_000_000, RoundingMode::NearestTiesAway)?;
    let seconds = nanoseconds / 1_000_000_000;
    let subsecond = nanoseconds % 1_000_000_000;
    Ok(format!("{seconds}.{subsecond:09}"))
}

fn temporary_output_path(output: &Path) -> Result<PathBuf, ExportError> {
    let parent = output
        .parent()
        .ok_or_else(|| ExportError::InvalidOutputParent(output.to_path_buf()))?;
    let name = output
        .file_name()
        .ok_or_else(|| ExportError::InvalidOutputParent(output.to_path_buf()))?
        .to_string_lossy();
    Ok(parent.join(format!(".{name}.{}.tmp.mp4", Uuid::new_v4())))
}

struct TemporaryExport {
    path: PathBuf,
    finalized: bool,
}

impl TemporaryExport {
    fn new(path: PathBuf) -> Self {
        Self {
            path,
            finalized: false,
        }
    }

    fn path(&self) -> &Path {
        &self.path
    }

    fn finalize(mut self, output: &Path) -> Result<(), std::io::Error> {
        fs::hard_link(&self.path, output)?;
        fs::remove_file(&self.path)?;
        self.finalized = true;
        Ok(())
    }
}

impl Drop for TemporaryExport {
    fn drop(&mut self) {
        if !self.finalized {
            let _ = fs::remove_file(&self.path);
        }
    }
}

#[cfg(test)]
mod tests;
