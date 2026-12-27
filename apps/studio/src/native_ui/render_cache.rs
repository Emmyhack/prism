//! The preview render cache (`docs/QUESTIONS.md`, "Preview render cache";
//! #584), part 1: what identifies a rendered Program frame, and where
//! rendered frames are kept.
//!
//! A frame's identity is a SHA-256 of everything its preview request says
//! the picture is made of: each layer's media, source time, transform,
//! compiled effects, blend mode and transition, the grades and titles over
//! them, the canvas and the playback resolution. Each media file adds its
//! size and modification time, so a replaced file is a new frame, and the
//! running Studio executable adds its own, so a new build never shows
//! frames an older renderer drew. What only says how to deliver the frame
//! (the request's generation, cancellation, read-back and look-ahead) is
//! left out. An edit therefore changes the identity of exactly the frames
//! whose pictures it changes.
//!
//! Rendered frames are kept as PNG files under the project's cache folder,
//! named by identity (never by media path), and the folder is kept under a
//! size limit, least recently written first.

use super::preview::PreviewRequest;
use prism_cache::{CacheError, CacheEvictionPolicy, CacheKey, CacheLayout};
use prism_media::DecodedVideoFrame;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::UNIX_EPOCH;

/// Bumped when a change to the identity's encoding would make old keys
/// name different pictures.
const IDENTITY_VERSION: &str = "render-frame/1";

/// The cache folder's name under the project's cache root.
pub(super) const FOLDER: &str = "render";

/// The default size limit: 4 GiB of rendered frames.
pub(super) const DEFAULT_LIMIT_BYTES: u64 = 4 << 30;

/// Size and modification time of `path`, or `None` when it cannot be read
/// (offline media is never cached).
fn fingerprint(path: &Path) -> Option<(u64, u128)> {
    let metadata = std::fs::metadata(path).ok()?;
    let modified = metadata
        .modified()
        .ok()?
        .duration_since(UNIX_EPOCH)
        .ok()?
        .as_nanos();
    Some((metadata.len(), modified))
}

/// The running executable's fingerprint: every build renders anew.
fn renderer() -> &'static str {
    static RENDERER: OnceLock<String> = OnceLock::new();
    RENDERER.get_or_init(|| {
        let build = std::env::current_exe()
            .ok()
            .and_then(|path| fingerprint(&path))
            .map_or_else(
                || "unknown".to_owned(),
                |(size, time)| format!("{size}:{time}"),
            );
        format!("{}/{build}", env!("CARGO_PKG_VERSION"))
    })
}

/// The media files `request` draws from, each once, in order.
fn media(request: &PreviewRequest) -> Vec<&Path> {
    let mut found: Vec<&Path> = Vec::new();
    if let Some(gpu) = &request.gpu {
        for layer in &gpu.layers {
            found.push(&layer.picture.path);
            if let Some((incoming, ..)) = &layer.transition {
                found.push(&incoming.path);
            }
        }
    } else if request.layers.is_empty() {
        found.push(&request.path);
        if let Some(blend) = &request.blend {
            found.push(&blend.path);
        }
    } else {
        for layer in request.layers.iter().filter(|layer| !layer.adjustment) {
            found.push(&layer.path);
            if let Some(dissolve) = &layer.dissolve {
                found.push(&dissolve.path);
            }
        }
    }
    let mut paths: Vec<&Path> = Vec::new();
    for path in found {
        if !path.as_os_str().is_empty() && !paths.contains(&path) {
            paths.push(path);
        }
    }
    paths
}

/// What `request`'s picture is made of, as text: its fields that change
/// pixels, in a fixed order.
fn description(request: &PreviewRequest) -> String {
    if let Some(gpu) = &request.gpu {
        return format!(
            "gpu {:?} {:?} {:?} {:?} {:?} {:?}",
            gpu.layers, gpu.grades, gpu.titles, gpu.timeline_time, gpu.canvas, request.resolution
        );
    }
    if !request.layers.is_empty() {
        return format!(
            "layers {:?} {} {:?} {:?} {:?}",
            request.layers, request.matte, request.titles, request.canvas, request.resolution
        );
    }
    format!(
        "clip {} {:?} {:?} {:?} {:?} {:?} {:?} {:?} {:?} {:?} {:?} {:?}",
        request.path.display(),
        request.time,
        request.timeline_time,
        request.frame_rate,
        request.transform,
        request.effects,
        request.motion,
        request.sampling,
        request.blend,
        request.titles,
        request.canvas,
        request.resolution
    )
}

/// The identity of the frame `request` asks for, or `None` when one of
/// its media files cannot be read.
pub(super) fn frame_identity(request: &PreviewRequest) -> Option<CacheKey> {
    frame_identity_by(request, renderer())
}

fn frame_identity_by(request: &PreviewRequest, renderer: &str) -> Option<CacheKey> {
    let mut sources = String::new();
    for path in media(request) {
        let (size, modified) = fingerprint(path)?;
        let _ = write!(sources, "{}\0{size}\0{modified}\0", path.display());
    }
    Some(CacheKey::from_parts(
        IDENTITY_VERSION,
        sources.as_bytes(),
        renderer,
        description(request).as_bytes(),
    ))
}

/// Whether the frame `request` asks for has effects, layers or a
/// transition a render would help with: anything but one clip streamed
/// as it is (titles over it are cheap).
pub(super) fn needs_render(request: &PreviewRequest) -> bool {
    if let Some(gpu) = &request.gpu {
        return gpu.layers.len() > 1
            || !gpu.grades.is_empty()
            || gpu.layers.iter().any(|layer| {
                layer.transition.is_some()
                    || layer.picture.still
                    || layer.picture.look.motion.is_some()
                    || layer.picture.look.pin.is_some()
                    || layer.picture.look.sampling.is_some()
                    || !layer.picture.look.effects.is_empty()
            });
    }
    !request.layers.is_empty()
        || !request.playback
        || !request.effects.is_empty()
        || request.blend.is_some()
        || request.motion.is_some()
        || request.sampling.is_some()
}

/// Rendered Program frames on disk, by identity.
#[derive(Clone, Debug)]
pub(super) struct RenderCache {
    layout: CacheLayout,
    limit_bytes: u64,
}

impl RenderCache {
    /// The render cache in `cache_root` (the project's cache folder).
    pub(super) fn new(cache_root: &Path, limit_bytes: u64) -> Self {
        Self {
            layout: CacheLayout::new(cache_root.join(FOLDER)),
            limit_bytes,
        }
    }

    /// The folder frames are kept in.
    pub(super) fn folder(&self) -> &Path {
        self.layout.root()
    }

    /// The frame `key`, when it has been rendered and reads back whole.
    pub(super) fn get(&self, key: CacheKey) -> Option<DecodedVideoFrame> {
        let bytes = self.layout.read(key, "png").ok()??;
        let image = image::load_from_memory_with_format(&bytes, image::ImageFormat::Png)
            .ok()?
            .into_rgba8();
        Some(DecodedVideoFrame {
            width: image.width(),
            height: image.height(),
            rgba: image.into_raw(),
        })
    }

    /// Whether the frame `key` has been rendered.
    pub(super) fn contains(&self, key: CacheKey) -> bool {
        matches!(self.layout.lookup(key, "png"), Ok(Some(_)))
    }

    /// Keeps `frame` as the frame `key`. A frame already kept is left as
    /// it is.
    ///
    /// # Errors
    ///
    /// When the frame cannot be encoded or written.
    pub(super) fn put(&self, key: CacheKey, frame: &DecodedVideoFrame) -> Result<PathBuf, String> {
        if let Ok(Some(path)) = self.layout.lookup(key, "png") {
            return Ok(path);
        }
        let mut bytes = Vec::new();
        let encoder = image::codecs::png::PngEncoder::new_with_quality(
            &mut bytes,
            image::codecs::png::CompressionType::Fast,
            image::codecs::png::FilterType::Sub,
        );
        image::ImageEncoder::write_image(
            encoder,
            &frame.rgba,
            frame.width,
            frame.height,
            image::ExtendedColorType::Rgba8,
        )
        .map_err(|error| error.to_string())?;
        match self.layout.write_atomic(key, "png", &bytes) {
            // Another render may have kept it first.
            Ok(path) | Err(CacheError::AlreadyExists(path)) => Ok(path),
            Err(error) => Err(error.to_string()),
        }
    }

    /// Removes the oldest frames until the cache is within its limit, and
    /// returns how many bytes were freed.
    pub(super) fn trim(&self) -> u64 {
        if !self.layout.root_exists() {
            return 0;
        }
        self.layout
            .evict(CacheEvictionPolicy {
                max_bytes: Some(self.limit_bytes),
                max_age: None,
            })
            .map_or(0, |report| report.removed_bytes)
    }

    /// Removes every frame, and returns how many and how many bytes.
    ///
    /// # Errors
    ///
    /// When the folder cannot be read or a frame cannot be removed.
    pub(super) fn clear(&self) -> Result<(usize, u64), String> {
        if !self.layout.root_exists() {
            return Ok((0, 0));
        }
        self.layout
            .evict(CacheEvictionPolicy {
                max_bytes: Some(0),
                max_age: None,
            })
            .map(|report| (report.removed_files, report.removed_bytes))
            .map_err(|error| error.to_string())
    }

    /// The number of frames kept and their size in bytes.
    pub(super) fn size(&self) -> (usize, u64) {
        if !self.layout.root_exists() {
            return (0, 0);
        }
        self.layout.inventory().map_or((0, 0), |inventory| {
            (inventory.artifact_count, inventory.total_bytes)
        })
    }
}

#[cfg(test)]
#[path = "render_cache_tests.rs"]
mod tests;
