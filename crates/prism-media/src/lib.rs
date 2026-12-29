//! Typed media capability and metadata inspection boundaries.
//!
//! The initial adapter invokes `ffprobe` as a reference implementation. Decode,
//! playback, and export will use a separate library-backed worker architecture.

mod supervised_process;
pub use supervised_process::MediaProcessControl;

use prism_cache::{
    CacheError, CacheLayout, CacheSubmitError, CacheWorker, CacheWriteRequest, CacheWriteResult,
};
use prism_timeline::{RationalTime, RoundingMode, TimeError};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeSet,
    fs::{self, File},
    io::Read,
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::atomic::{AtomicBool, Ordering},
    thread,
    time::Duration,
};
use thiserror::Error;

/// Failures while discovering or inspecting media capabilities.
#[derive(Debug, Error)]
pub enum MediaError {
    /// A caller cancelled a supervised media subprocess.
    #[error("media operation cancelled")]
    OperationCancelled,
    /// A supervised media subprocess exceeded its deadline.
    #[error("media operation timed out")]
    OperationTimedOut,
    /// A supervised tool produced more output than the caller permits.
    #[error("media {stream} exceeded its {maximum}-byte output limit")]
    ProcessOutputLimit {
        /// Output stream that exceeded its limit.
        stream: &'static str,
        /// Maximum permitted capture size.
        maximum: usize,
    },
    /// The configured inspector process could not start.
    #[error("failed to start media inspector: {0}")]
    Process(#[from] std::io::Error),
    /// The inspector rejected or could not parse the input.
    #[error("media inspector failed with status {status}: {stderr}")]
    Inspector {
        /// Process exit status when available.
        status: i32,
        /// Diagnostic output with lossy UTF-8 conversion.
        stderr: String,
    },
    /// A reference decoder rejected the input or failed while decoding.
    #[error("reference decoder failed with status {status}: {stderr}")]
    Decoder {
        /// Process exit status when available.
        status: i32,
        /// Diagnostic output with lossy UTF-8 conversion.
        stderr: String,
    },
    /// Inspector output did not match the pinned JSON contract.
    #[error("invalid inspector JSON: {0}")]
    Json(#[from] serde_json::Error),
    /// A rational metadata field was malformed.
    #[error("invalid rational value for {field}: {value}")]
    InvalidRational {
        /// Metadata field name.
        field: &'static str,
        /// Invalid raw value.
        value: String,
    },
    /// Exact time conversion failed.
    #[error("invalid exact time: {0}")]
    Time(#[from] TimeError),
    /// Inspector version output was not valid UTF-8.
    #[error("inspector version output was not UTF-8")]
    InvalidVersionOutput,
    /// Reference decoding only accepts nonnegative sequence timestamps.
    #[error("decode timestamp must not be negative")]
    NegativeDecodeTimestamp,
    /// Requested decoded-frame dimensions were invalid or exceeded the limit.
    #[error("invalid decoded frame dimensions: {width}x{height}")]
    InvalidFrameDimensions {
        /// Requested width in pixels.
        width: u32,
        /// Requested height in pixels.
        height: u32,
    },
    /// The decoder returned a truncated or unexpectedly large frame.
    #[error("decoded RGBA frame had {actual} bytes; expected {expected}")]
    InvalidFrameLength {
        /// Expected byte count for tightly packed RGBA pixels.
        expected: usize,
        /// Actual byte count returned by the process.
        actual: usize,
    },
    /// Audio decode bounds were zero or could not be represented safely.
    #[error("invalid audio decode bounds: {sample_rate} Hz, {max_samples} samples")]
    InvalidAudioDecodeBounds {
        /// Requested output sample rate.
        sample_rate: u32,
        /// Maximum decoded mono samples.
        max_samples: usize,
    },
    /// The decoder returned malformed or excessive mono `f32` PCM bytes.
    #[error("decoded mono audio had {actual} bytes; maximum valid length is {maximum}")]
    InvalidAudioFrameLength {
        /// Maximum permitted byte count.
        maximum: usize,
        /// Actual byte count returned by the process.
        actual: usize,
    },
    /// A proxy profile contained invalid dimensions or codec identifiers.
    #[error("invalid proxy profile: {reason}")]
    InvalidProxyProfile {
        /// Validation failure description.
        reason: &'static str,
    },
    /// Proxy source is not a regular file.
    #[error("proxy source is not a regular file: {0}")]
    InvalidProxySource(PathBuf),
    /// Proxy destination already exists and is never overwritten.
    #[error("proxy destination already exists: {0}")]
    ProxyDestinationExists(PathBuf),
    /// Proxy output parent is unavailable.
    #[error("proxy output parent is unavailable: {0}")]
    InvalidProxyOutputParent(PathBuf),
    /// A picture is not part of a numbered sequence, or rendering one failed.
    #[error("image sequence: {reason}")]
    ImageSequence {
        /// Why.
        reason: String,
    },
    /// Conforming to a constant frame rate failed.
    #[error("conforming failed: {stderr}")]
    Conform {
        /// What `FFmpeg` or the file system reported.
        stderr: String,
    },
    /// A reversed render failed.
    #[error("reversed render failed: {stderr}")]
    ReverseRender {
        /// What `FFmpeg` or the file system reported.
        stderr: String,
    },
    /// Speech recognition failed.
    #[error("transcription failed: {message}")]
    Transcription {
        /// What whisper.cpp or the file system reported.
        message: String,
    },
    /// Proxy generation was cancelled.
    #[error("proxy generation cancelled")]
    ProxyCancelled,
    /// Proxy encoder failed.
    #[error("proxy encoder failed with status {status}: {stderr}")]
    ProxyEncoder {
        /// Process exit status when available.
        status: i32,
        /// Captured diagnostic output.
        stderr: String,
    },
    /// Proxy process succeeded but did not produce a file.
    #[error("proxy encoder produced no output")]
    ProxyOutputMissing,
    /// Proxy playback was requested without an available relinked proxy.
    #[error("proxy media is unavailable")]
    ProxyUnavailable,
    /// The configured `FFmpeg` offers no H.264 encoder Prism can drive.
    #[error("FFmpeg has no usable H.264 encoder (wanted one of: {wanted})")]
    NoH264Encoder {
        /// Encoder names that were acceptable.
        wanted: String,
    },
    /// Reading, joining or copying a camera card failed.
    #[error("camera card: {reason}")]
    CameraCard {
        /// Why.
        reason: String,
    },
    /// Project Manager could not copy or trim a media file.
    #[error("trimming failed: {reason}")]
    Trim {
        /// Why.
        reason: String,
    },
}

const MAX_REFERENCE_FRAME_BYTES: usize = 512 * 1024 * 1024;
const MAX_REFERENCE_AUDIO_BYTES: usize = 512 * 1024 * 1024;

/// Runtime discovery report. This is not proof that a codec workflow works.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RuntimeCapabilities {
    /// First version-output line.
    pub ffprobe_version: String,
    /// Build configuration reported by `FFmpeg`, if present.
    pub build_configuration: Option<String>,
}

/// Metadata extracted from one media source without decoding full streams.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct MediaMetadata {
    /// Container/demuxer names reported by the inspector.
    pub format_names: Vec<String>,
    /// Exact container duration when available.
    pub duration: Option<RationalTime>,
    /// Ordered media streams.
    pub streams: Vec<StreamMetadata>,
    /// Camera and recording details from the container's tags, when present.
    pub camera: CameraMetadata,
    /// Raw format-level metadata tags, including XMP fields exposed by the container.
    pub tags: std::collections::BTreeMap<String, String>,
}

/// Camera and recording details a container may carry (phones and cameras
/// write some of them); each is absent when the file does not say.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct CameraMetadata {
    /// Device maker.
    pub make: Option<String>,
    /// Device model.
    pub model: Option<String>,
    /// Device software or firmware version.
    pub software: Option<String>,
    /// When the recording was made, as the file states it (usually ISO 8601).
    pub recorded: Option<String>,
    /// Where it was made, as latitude, longitude (and altitude when given).
    pub location: Option<String>,
    /// The program that wrote the file.
    pub encoder: Option<String>,
}

/// File extensions `FFmpeg`'s still-image demuxer opens. Such a file is one
/// frame with no duration: callers must loop it rather than seek into it.
const STILL_IMAGE_EXTENSIONS: [&str; 8] =
    ["png", "jpg", "jpeg", "bmp", "tif", "tiff", "webp", "jxl"];

/// Whether `path` is a still image by `FFmpeg`'s extension rules (case-insensitive).
#[must_use]
pub fn is_still_image(path: &Path) -> bool {
    path.extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| {
            STILL_IMAGE_EXTENSIONS
                .iter()
                .any(|still| extension.eq_ignore_ascii_case(still))
        })
}

mod camera_card;
mod catalog;
mod collect;
mod conform;
mod encoder_listing;
mod h264;
mod hardware_decode;
mod image_sequence;
mod insight;
mod interlace;
mod multicam_sync;
mod pixel_aspect;
mod probe;
mod proxy;
mod reverse;
mod speakers;
mod speech;

pub use camera_card::{
    CameraCard, CardDetails, CardLayout, IngestOutcome, IngestRequest, PartTiming, Recording,
    find_card_root, ingest_card, join_recording, probe_part, read_card, settle_card, utc_stamp,
};
pub use catalog::{
    AudioMetadata, FrameRateEvidence, MediaArtifactError, MediaArtifactKind, MediaArtifactWorker,
    MediaCatalog, MediaCatalogEntry, MediaItemKind, PacketTimingEvidence, PacketTimingReport,
    StreamKind, StreamMetadata, VideoMetadata, decode_stereo_waveform_artifact,
    decode_thumbnail_artifact, decode_waveform_artifact,
};
pub use collect::{TrimCodec, TrimRequest, copy_file_verified, shifted_timecode, trim_media};
pub use conform::{ConformRequest, FfmpegConformer, conform_rate, nearest_standard_rate};
pub use encoder_listing::{ffmpeg_encoder_listing, lists_encoder};
pub use h264::{H264Encoder, detect_h264_encoder, select_h264_encoder};
pub use hardware_decode::{
    HARDWARE_DECODE_VARIABLE, HardwareDecode, choose_method, configure_hardware_decode,
    decode_in_software, effective_choice, hardware_decode_arguments, hardware_decode_method,
    parse_hwaccels, platform_methods,
};
pub use image_sequence::{
    FfmpegImageSequenceRenderer, ImageSequence, ImageSequenceRequest, find_image_sequence,
};
pub use insight::{
    INSIGHT_VERSION, InsightRequest, MediaInsight, SIGNATURE_BYTES, analyse as analyse_media,
    visual_distance, visual_tags,
};
pub use interlace::{
    FieldOrder, deinterlace_filter, deinterlace_graph, inspected_field_order, known_field_order,
    set_field_order_overrides,
};
pub use multicam_sync::{
    MAX_SOUND_OFFSET_SECONDS, MulticamSyncError, delays_from_in_points, delays_from_sound,
    delays_from_starts, delays_from_timecode, timecode_time,
};
pub use pixel_aspect::{
    PixelAspect, input_filter, inspected_pixel_aspect, known_pixel_aspect,
    set_pixel_aspect_overrides,
};
pub use probe::{
    DecodedVideoFrame, FfmpegReferenceDecoder, FfprobeInspector, MIX_CHANNELS, MIX_SAMPLE_RATE,
    MixAudioRequest, atempo_filter, fingerprint, fingerprint_with_control, retime_audio_filter,
};
pub use proxy::{
    FfmpegProxyGenerator, MediaFingerprint, MediaSourceSelection, ProxyProfile, ProxyRequest,
    ProxyStatus, proxy_status, select_media_source,
};
pub use reverse::{FfmpegReverseRenderer, ReverseRequest};
pub use speakers::{identify_speakers, speakers_of};
pub use speech::{
    MAX_TRANSCRIPT_BYTES, RecognisedWord, SpeechActivity, WhisperTranscriber, parse_words,
    recognised_words,
};

use probe::checked_rgba_length;

#[cfg(test)]
use probe::{
    ProbeOutput, ProbePacket, analyze_packet_timing, format_seek_timestamp, parse_decimal_time,
};

#[cfg(test)]
mod tests;
