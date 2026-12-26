//! Decoded audio buffers for the shared mix (Task 8 contract item 2).
//!
//! Sources are decoded to the mix format (48 kHz interleaved stereo `f32`) in
//! one-second chunks keyed by source content (SHA-256 fingerprint and size),
//! audio stream and chunk index, so a relinked or renamed file reuses its
//! chunks and a changed file never does. Chunks live in a byte-bounded,
//! least-recently-used in-memory cache. A background worker decodes chunks
//! ahead of the playhead; each new playback generation replaces the pending
//! queue and cancels an in-flight decode the new plan no longer needs.
//!
//! The cache is shared through a mutex. Only the mix renderer's block thread
//! reads it; the realtime device callback never touches it.

use super::EvaluationError;
use prism_core::MediaAssetId;
use prism_media::{
    FfmpegReferenceDecoder, MIX_CHANNELS, MIX_SAMPLE_RATE, MediaProcessControl, MixAudioRequest,
};
use prism_project::Project;
use prism_timeline::{RationalTime, RoundingMode};
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

/// Frames per decoded chunk: one second of the mix format.
pub const CHUNK_FRAMES: usize = MIX_SAMPLE_RATE as usize;

/// Frames decoded before each chunk and discarded, so resampled chunks join
/// without a discontinuity (100 ms).
pub const CHUNK_PREROLL_FRAMES: usize = 4_800;

/// Most recent decode failures kept for reporting.
const MAX_FAILURES: usize = 32;

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Content identity of one audio stream.
#[derive(Clone, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct AudioSourceKey {
    /// Lowercase SHA-256 of the source file.
    pub sha256: String,
    /// Source file size in bytes.
    pub byte_length: u64,
    /// Zero-based index among the file's audio streams.
    pub audio_ordinal: u32,
    /// Playback speed of the stream, pitch kept. Chunks of a re-timed stream
    /// count frames at that speed, so each speed caches separately.
    pub speed: RationalTime,
    /// Whether a re-timed stream keeps its pitch; true at normal speed, so
    /// each stream has one key there (#572).
    pub maintain_pitch: bool,
}

impl AudioSourceKey {
    /// The same stream at normal speed: the key its file is resolved by.
    #[must_use]
    pub fn at_normal_speed(&self) -> Self {
        Self {
            speed: RationalTime::from_integer(1),
            maintain_pitch: true,
            ..self.clone()
        }
    }

    /// The stream as `clip` of `project` plays it: at its speed, with its
    /// pitch kept or following the speed.
    #[must_use]
    pub fn for_clip(&self, project: &Project, clip: &prism_project::Clip) -> Self {
        Self {
            speed: clip.speed,
            maintain_pitch: clip.speed == prism_project::NORMAL_SPEED
                || project.clip_maintains_pitch(clip.id),
            ..self.clone()
        }
    }
}

/// One decoded chunk: `CHUNK_FRAMES` frames starting at
/// `index * CHUNK_FRAMES` of the source stream in the mix format.
#[derive(Clone, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct AudioChunkKey {
    /// Source stream.
    pub source: AudioSourceKey,
    /// Chunk index from source time zero.
    pub index: u64,
}

/// A media asset resolved for audio decoding.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AudioSource {
    /// File to decode.
    pub path: PathBuf,
    /// Content identity.
    pub key: AudioSourceKey,
    /// Source channel count from inspection.
    pub channels: u32,
}

/// One chunk to decode.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AudioChunkRequest {
    /// Chunk identity.
    pub key: AudioChunkKey,
    /// File to decode.
    pub path: PathBuf,
    /// Source channel count.
    pub channels: u32,
}

/// Byte-bounded, least-recently-used store of decoded chunks.
#[derive(Debug)]
pub struct AudioChunkCache {
    capacity_bytes: usize,
    used_bytes: usize,
    tick: u64,
    entries: BTreeMap<AudioChunkKey, (Arc<[f32]>, u64)>,
}

fn chunk_bytes(samples: &[f32]) -> usize {
    samples.len().saturating_mul(std::mem::size_of::<f32>())
}

impl AudioChunkCache {
    /// An empty cache holding at most `capacity_bytes` of samples.
    #[must_use]
    pub const fn new(capacity_bytes: usize) -> Self {
        Self {
            capacity_bytes,
            used_bytes: 0,
            tick: 0,
            entries: BTreeMap::new(),
        }
    }

    /// The chunk for `key`, marking it most recently used.
    pub fn get(&mut self, key: &AudioChunkKey) -> Option<Arc<[f32]>> {
        self.tick += 1;
        let tick = self.tick;
        self.entries.get_mut(key).map(|(samples, used)| {
            *used = tick;
            Arc::clone(samples)
        })
    }

    /// Whether `key` is cached, without changing recency.
    #[must_use]
    pub fn contains(&self, key: &AudioChunkKey) -> bool {
        self.entries.contains_key(key)
    }

    /// Stores a chunk, evicting least recently used chunks until it fits. A
    /// chunk larger than the whole capacity is not stored.
    pub fn insert(&mut self, key: AudioChunkKey, samples: Vec<f32>) {
        let bytes = chunk_bytes(&samples);
        if bytes > self.capacity_bytes {
            return;
        }
        if let Some((old, _)) = self.entries.remove(&key) {
            self.used_bytes -= chunk_bytes(&old);
        }
        while self.used_bytes + bytes > self.capacity_bytes {
            let Some(oldest) = self
                .entries
                .iter()
                .min_by_key(|(_, (_, used))| *used)
                .map(|(key, _)| key.clone())
            else {
                break;
            };
            if let Some((evicted, _)) = self.entries.remove(&oldest) {
                self.used_bytes -= chunk_bytes(&evicted);
            }
        }
        self.tick += 1;
        self.used_bytes += bytes;
        self.entries.insert(key, (samples.into(), self.tick));
    }

    /// Bytes of samples currently held.
    #[must_use]
    pub const fn used_bytes(&self) -> usize {
        self.used_bytes
    }

    /// Number of chunks currently held.
    #[must_use]
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// Whether the cache holds no chunks.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
}

fn frames(time: RationalTime, rounding: RoundingMode) -> Result<i64, EvaluationError> {
    Ok(time.to_ticks(MIX_SAMPLE_RATE, rounding)?)
}

/// Chunks the timeline needs in [`from`, `from + horizon`), ordered by when
/// playback first needs them, without duplicates. Only audible tracks count
/// (see [`super::audible_tracks`]: mute, then solo); media missing from
/// `sources` (offline) is skipped.
///
/// # Errors
///
/// Returns [`EvaluationError`] for a missing sequence, a negative `from`, or
/// unrepresentable time arithmetic.
pub fn plan_audio_chunks(
    project: &Project,
    sequence_id: prism_core::SequenceId,
    from: RationalTime,
    horizon: RationalTime,
    sources: &BTreeMap<MediaAssetId, AudioSource>,
) -> Result<Vec<AudioChunkRequest>, EvaluationError> {
    if !from.is_non_negative() {
        return Err(EvaluationError::NegativeTimestamp);
    }
    let sequence = project
        .sequences
        .get(&sequence_id)
        .ok_or(EvaluationError::SequenceNotFound)?;
    let until = from.checked_add(horizon)?;
    let chunk = i64::try_from(CHUNK_FRAMES).map_err(|_| prism_timeline::TimeError::Overflow)?;
    let mut needed: Vec<(i64, AudioChunkRequest)> = Vec::new();
    for track in super::mix_plan::audible_tracks(project, sequence) {
        for clip in &track.clips {
            let Some(source) = sources.get(&clip.media_id) else {
                continue;
            };
            let clip_end = clip.timeline_end()?;
            let visible_start = clip.timeline_start.max(from);
            let visible_end = clip_end.min(until);
            if visible_start >= visible_end {
                continue;
            }
            // Frames of the clip's stream at its own speed (see `build_mix_plan`).
            let stream_start = if clip.speed == prism_project::NORMAL_SPEED {
                clip.source_start
            } else {
                clip.source_start
                    .checked_mul_ratio(prism_project::NORMAL_SPEED, clip.speed)?
            };
            let source_start =
                stream_start.checked_add(visible_start.checked_sub(clip.timeline_start)?)?;
            let source_end =
                stream_start.checked_add(visible_end.checked_sub(clip.timeline_start)?)?;
            let first_frame = frames(source_start, RoundingMode::Floor)?;
            let end_frame = frames(source_end, RoundingMode::Ceil)?;
            let visible_frame = frames(visible_start, RoundingMode::Floor)?;
            for index in first_frame.div_euclid(chunk)..=(end_frame - 1).div_euclid(chunk) {
                let Ok(chunk_index) = u64::try_from(index) else {
                    continue;
                };
                let needed_at = visible_frame + (index * chunk - first_frame).max(0);
                needed.push((
                    needed_at,
                    AudioChunkRequest {
                        key: AudioChunkKey {
                            source: source.key.for_clip(project, clip),
                            index: chunk_index,
                        },
                        path: source.path.clone(),
                        channels: source.channels,
                    },
                ));
            }
        }
    }
    needed.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.key.cmp(&b.1.key)));
    let mut seen = BTreeSet::new();
    Ok(needed
        .into_iter()
        .filter(|(_, request)| seen.insert(request.key.clone()))
        .map(|(_, request)| request)
        .collect())
}

/// Decodes one chunk; implemented over `FFmpeg` and by test doubles.
pub trait AudioChunkDecoder: Send + 'static {
    /// Decodes `request`, giving up promptly once `cancelled` is set.
    ///
    /// # Errors
    ///
    /// Returns stable diagnostic text on failure or cancellation.
    fn decode(
        &mut self,
        request: &AudioChunkRequest,
        cancelled: &AtomicBool,
    ) -> Result<Vec<f32>, String>;
}

/// The production decoder: one bounded `FFmpeg` process per chunk.
#[derive(Clone, Debug)]
pub struct FfmpegChunkDecoder {
    decoder: FfmpegReferenceDecoder,
    timeout: Duration,
}

impl FfmpegChunkDecoder {
    /// A decoder using `decoder` with a per-chunk deadline.
    #[must_use]
    pub const fn new(decoder: FfmpegReferenceDecoder, timeout: Duration) -> Self {
        Self { decoder, timeout }
    }
}

impl AudioChunkDecoder for FfmpegChunkDecoder {
    fn decode(
        &mut self,
        request: &AudioChunkRequest,
        cancelled: &AtomicBool,
    ) -> Result<Vec<f32>, String> {
        let start_frame = request
            .key
            .index
            .checked_mul(CHUNK_FRAMES as u64)
            .ok_or("chunk index overflows")?;
        self.decoder
            .decode_mix_audio_with_control(
                MixAudioRequest {
                    path: &request.path,
                    audio_ordinal: request.key.source.audio_ordinal,
                    source_channels: request.channels,
                    start_frame,
                    frames: CHUNK_FRAMES,
                    preroll_frames: CHUNK_PREROLL_FRAMES,
                    speed: request.key.source.speed,
                    maintain_pitch: request.key.source.maintain_pitch,
                },
                MediaProcessControl {
                    timeout: self.timeout,
                    cancelled,
                },
            )
            .map_err(|error| error.to_string())
    }
}

#[derive(Default)]
struct WorkerState {
    generation: u64,
    queue: VecDeque<AudioChunkRequest>,
    in_flight: Option<(AudioChunkKey, Arc<AtomicBool>)>,
    failures: Vec<(AudioChunkKey, String)>,
    stopping: bool,
}

struct Shared {
    state: Mutex<WorkerState>,
    wake: Condvar,
    idle: Condvar,
}

/// Background decoder filling an [`AudioChunkCache`] ahead of playback.
pub struct AudioBufferWorker {
    shared: Arc<Shared>,
    cache: Arc<Mutex<AudioChunkCache>>,
    thread: Option<JoinHandle<()>>,
}

impl AudioBufferWorker {
    /// Starts the worker with a cache of `cache_bytes`.
    #[must_use]
    pub fn spawn(cache_bytes: usize, decoder: impl AudioChunkDecoder) -> Self {
        let shared = Arc::new(Shared {
            state: Mutex::new(WorkerState::default()),
            wake: Condvar::new(),
            idle: Condvar::new(),
        });
        let cache = Arc::new(Mutex::new(AudioChunkCache::new(cache_bytes)));
        let thread = {
            let shared = Arc::clone(&shared);
            let cache = Arc::clone(&cache);
            thread::spawn(move || run(&shared, &cache, decoder))
        };
        Self {
            shared,
            cache,
            thread: Some(thread),
        }
    }

    /// The shared chunk cache.
    #[must_use]
    pub fn cache(&self) -> Arc<Mutex<AudioChunkCache>> {
        Arc::clone(&self.cache)
    }

    /// Replaces pending work with `requests` (nearest first) for
    /// `generation`. Requests from an older generation are ignored. Cached
    /// chunks are skipped; an in-flight decode continues only if the new
    /// plan still needs it, otherwise it is cancelled.
    pub fn prefetch(&self, generation: u64, requests: Vec<AudioChunkRequest>) {
        let requests: Vec<AudioChunkRequest> = {
            let cache = lock(&self.cache);
            requests
                .into_iter()
                .filter(|request| !cache.contains(&request.key))
                .collect()
        };
        let mut state = lock(&self.shared.state);
        if generation < state.generation {
            return;
        }
        state.generation = generation;
        let mut queue = VecDeque::with_capacity(requests.len());
        let mut in_flight_needed = false;
        for request in requests {
            if state
                .in_flight
                .as_ref()
                .is_some_and(|(key, _)| *key == request.key)
            {
                in_flight_needed = true;
            } else {
                queue.push_back(request);
            }
        }
        if let Some((_, flag)) = &state.in_flight
            && !in_flight_needed
        {
            flag.store(true, Ordering::Release);
        }
        state.queue = queue;
        self.shared.wake.notify_all();
    }

    /// Removes and returns recent decode failures (cancellations excluded).
    #[must_use]
    pub fn take_failures(&self) -> Vec<(AudioChunkKey, String)> {
        std::mem::take(&mut lock(&self.shared.state).failures)
    }

    /// Waits up to `timeout` for the queue to drain and the worker to go
    /// idle. Returns whether it did. For tests and offline export.
    pub fn wait_idle(&self, timeout: Duration) -> bool {
        let deadline = Instant::now() + timeout;
        let mut state = lock(&self.shared.state);
        while !state.queue.is_empty() || state.in_flight.is_some() {
            let remaining = deadline.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                return false;
            }
            state = self
                .shared
                .idle
                .wait_timeout(state, remaining)
                .unwrap_or_else(PoisonError::into_inner)
                .0;
        }
        true
    }
}

fn run(shared: &Shared, cache: &Mutex<AudioChunkCache>, mut decoder: impl AudioChunkDecoder) {
    loop {
        let (request, cancelled) = {
            let mut state = lock(&shared.state);
            loop {
                if state.stopping {
                    return;
                }
                if let Some(request) = state.queue.pop_front() {
                    let flag = Arc::new(AtomicBool::new(false));
                    state.in_flight = Some((request.key.clone(), Arc::clone(&flag)));
                    break (request, flag);
                }
                shared.idle.notify_all();
                state = shared
                    .wake
                    .wait(state)
                    .unwrap_or_else(PoisonError::into_inner);
            }
        };
        let result = if lock(cache).contains(&request.key) {
            None
        } else {
            Some(decoder.decode(&request, &cancelled))
        };
        let was_cancelled = cancelled.load(Ordering::Acquire);
        let failure = match result {
            Some(Ok(samples)) if !was_cancelled => {
                lock(cache).insert(request.key.clone(), samples);
                None
            }
            Some(Err(message)) if !was_cancelled => Some(message),
            _ => None,
        };
        let mut state = lock(&shared.state);
        state.in_flight = None;
        if let Some(message) = failure {
            if state.failures.len() == MAX_FAILURES {
                state.failures.remove(0);
            }
            state.failures.push((request.key, message));
        }
        shared.idle.notify_all();
    }
}

impl Drop for AudioBufferWorker {
    fn drop(&mut self) {
        {
            let mut state = lock(&self.shared.state);
            state.stopping = true;
            state.queue.clear();
            if let Some((_, flag)) = &state.in_flight {
                flag.store(true, Ordering::Release);
            }
            self.shared.wake.notify_all();
        }
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

const _: () = assert!(MIX_CHANNELS == 2);
