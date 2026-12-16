//! The output thread: renders the shared mix ahead of the device (Task 8
//! contract item 7).
//!
//! It keeps the ring filled to a target depth with blocks rendered by
//! [`prism_audio::render_mix_metered`] from decoded chunks, asks the buffer
//! worker to decode ahead of the playhead, and waits briefly for chunks a
//! block needs before rendering it. Control changes arrive as new plans
//! between blocks: the first block after a change crossfades from the old
//! plan to the new one, so gain, pan and mute edits do not click. A seek
//! starts a new ring segment that fades in.

use super::clock::{Segment, Shared, queue_segment};
use super::meters::MAX_METERED_TRACKS;
use super::meters::MeterBank;
use prism_audio::{
    LiveLoudness, MixLevels, MixPlan, MixScratch, render_mix_metered, render_mix_tapped,
};
use prism_playback::{
    AudioBufferWorker, AudioChunkKey, AudioChunkRequest, AudioSource, AudioSourceKey, CHUNK_FRAMES,
    CachedMixSource, plan_mix_chunks,
};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::sync::{Arc, PoisonError};
use std::time::{Duration, Instant};

/// Frames rendered per block.
pub const BLOCK_FRAMES: usize = 1_024;

/// [`CHUNK_FRAMES`] as a signed frame count.
const CHUNK: i64 = 48_000;
const _: () = assert!(CHUNK_FRAMES == 48_000);

/// [`BLOCK_FRAMES`] as a signed frame count.
const BLOCK: i64 = 1_024;
const _: () = assert!(BLOCK_FRAMES == 1_024);

/// How far ahead of the playhead chunks are decoded.
const PREFETCH_FRAMES: i64 = 3 * CHUNK;

/// How long a block waits for chunks before rendering with silence.
const CHUNK_WAIT: Duration = Duration::from_secs(2);

/// Frames over which audio fades in after a seek.
const SEEK_FADE_FRAMES: usize = 256;

/// A mix plan with the sources its clips index.
#[derive(Clone, Debug)]
pub struct PlaybackPlan {
    /// The plan from `prism_playback::build_mix_plan`.
    pub plan: MixPlan,
    /// Sources in plan index order.
    pub sources: Vec<AudioSource>,
    /// An identity for each plan track, in plan order, so a track keeps its
    /// loudness reading when a new plan moves it (say, after a mute). Empty
    /// (or short) means tracks are known by position alone.
    pub track_keys: Vec<u128>,
}

impl PlaybackPlan {
    /// A plan that plays silence.
    #[must_use]
    pub fn silent() -> Self {
        Self {
            plan: MixPlan {
                tracks: Vec::new(),
                master_gain: 1.0,
            },
            sources: Vec::new(),
            track_keys: Vec::new(),
        }
    }

    /// The key of plan track `index`: its identity, or its position.
    fn track_key(&self, index: usize) -> u128 {
        self.track_keys
            .get(index)
            .copied()
            .unwrap_or(u128::MAX - index as u128)
    }

    fn keys(&self) -> Vec<AudioSourceKey> {
        self.sources
            .iter()
            .map(|source| source.key.clone())
            .collect()
    }
}

/// Messages from the session to the output thread.
pub(crate) enum Message {
    Plan(PlaybackPlan),
    Seek(i64),
    ResetLoudness,
    Stop,
}

pub(crate) struct Feeder {
    shared: Arc<Shared>,
    meters: Arc<MeterBank>,
    worker: AudioBufferWorker,
    messages: Receiver<Message>,
    target_frames: u64,
    plan: PlaybackPlan,
    keys: Vec<AudioSourceKey>,
    previous: Option<(PlaybackPlan, Vec<AudioSourceKey>)>,
    position: i64,
    generation: u64,
    fade_in_remaining: usize,
    waiting_since: Option<Instant>,
    last_prefetch: Option<(u64, i64)>,
    scratch: MixScratch,
    crossfade_scratch: MixScratch,
    block: Vec<f32>,
    old_block: Vec<f32>,
    levels: MixLevels,
    loudness: LiveLoudness,
    /// Each plan track's loudness, by track key, in plan order.
    track_loudness: Vec<(u128, LiveLoudness)>,
}

impl Feeder {
    pub(crate) fn new(
        shared: Arc<Shared>,
        meters: Arc<MeterBank>,
        worker: AudioBufferWorker,
        messages: Receiver<Message>,
        target_frames: u64,
        start_frame: i64,
        plan: PlaybackPlan,
    ) -> Self {
        let keys = plan.keys();
        Self {
            shared,
            meters,
            worker,
            messages,
            target_frames,
            plan,
            keys,
            previous: None,
            position: start_frame,
            generation: 1,
            fade_in_remaining: SEEK_FADE_FRAMES,
            waiting_since: None,
            last_prefetch: None,
            scratch: MixScratch::default(),
            crossfade_scratch: MixScratch::default(),
            block: vec![0.0; BLOCK_FRAMES * 2],
            old_block: vec![0.0; BLOCK_FRAMES * 2],
            levels: MixLevels::default(),
            loudness: LiveLoudness::default(),
            track_loudness: Vec::new(),
        }
        .with_track_meters()
    }

    /// Lines the track meters up with the plan, keeping each track's
    /// readings by key and starting new tracks from silence.
    fn with_track_meters(mut self) -> Self {
        self.match_track_meters();
        self
    }

    fn match_track_meters(&mut self) {
        let mut old = std::mem::take(&mut self.track_loudness);
        self.track_loudness = (0..self.plan.plan.tracks.len().min(MAX_METERED_TRACKS))
            .map(|index| {
                let key = self.plan.track_key(index);
                let meter = old
                    .iter()
                    .position(|(old_key, _)| *old_key == key)
                    .map_or_else(LiveLoudness::default, |at| old.swap_remove(at).1);
                (key, meter)
            })
            .collect();
    }

    fn reset_loudness(&mut self) {
        self.loudness.reset();
        for (_, meter) in &mut self.track_loudness {
            meter.reset();
        }
    }

    /// Runs until a stop message or until the session is dropped.
    pub(crate) fn run(mut self) {
        loop {
            let idle = Duration::from_millis(2);
            let message =
                if self.shared.current_buffered() + BLOCK_FRAMES as u64 <= self.target_frames {
                    self.messages
                        .try_recv()
                        .map_err(|_| RecvTimeoutError::Timeout)
                } else {
                    self.messages.recv_timeout(idle)
                };
            match message {
                Ok(Message::Stop) | Err(RecvTimeoutError::Disconnected) => return,
                Ok(Message::Plan(plan)) => self.set_plan(plan),
                Ok(Message::Seek(frame)) => self.seek(frame),
                Ok(Message::ResetLoudness) => {
                    self.reset_loudness();
                    self.meters.publish_loudness(
                        self.loudness.levels(),
                        self.track_loudness.iter().map(|(_, meter)| meter.levels()),
                    );
                }
                Err(RecvTimeoutError::Timeout) => {}
            }
            self.prefetch();
            if self.shared.current_buffered() + BLOCK_FRAMES as u64 <= self.target_frames
                && !self.render_block()
            {
                std::thread::sleep(idle);
            }
        }
    }

    fn set_plan(&mut self, plan: PlaybackPlan) {
        let keys = plan.keys();
        let old = std::mem::replace(&mut self.plan, plan);
        let old_keys = std::mem::replace(&mut self.keys, keys);
        // Crossfade only from audio that is actually playing.
        if self.fade_in_remaining == 0 {
            self.previous = Some((old, old_keys));
        }
        self.last_prefetch = None;
        self.match_track_meters();
    }

    fn seek(&mut self, frame: i64) {
        self.position = frame;
        self.generation += 1;
        self.previous = None;
        self.fade_in_remaining = SEEK_FADE_FRAMES;
        self.reset_loudness();
        self.waiting_since = None;
        self.last_prefetch = None;
        queue_segment(
            &self.shared,
            Segment {
                ring_start: self.shared.ring.written(),
                timeline_start: frame,
            },
        );
    }

    fn requests(&self, start: i64, frames: i64) -> Vec<AudioChunkRequest> {
        let by_key: BTreeMap<&AudioSourceKey, &AudioSource> = self
            .plan
            .sources
            .iter()
            .map(|source| (&source.key, source))
            .collect();
        plan_mix_chunks(&self.plan.plan, &self.keys, start, frames)
            .into_iter()
            .filter_map(|key| {
                by_key.get(&key.source).map(|source| AudioChunkRequest {
                    path: source.path.clone(),
                    channels: source.channels,
                    key,
                })
            })
            .collect()
    }

    /// Asks the worker to decode the next few seconds, at most once per
    /// chunk advance.
    fn prefetch(&mut self) {
        let chunk = self.position.div_euclid(CHUNK);
        if self.last_prefetch == Some((self.generation, chunk)) {
            return;
        }
        self.last_prefetch = Some((self.generation, chunk));
        let requests = self.requests(self.position, PREFETCH_FRAMES);
        self.worker.prefetch(self.generation, requests);
    }

    /// Whether every chunk the next block reads is decoded (or failed, or
    /// the wait gave up).
    fn ready(&mut self, needed: &[AudioChunkKey]) -> bool {
        let failed: BTreeSet<AudioChunkKey> = self
            .worker
            .take_failures()
            .into_iter()
            .map(|(key, _)| key)
            .collect();
        let cache = self.worker.cache();
        let cache = cache.lock().unwrap_or_else(PoisonError::into_inner);
        let missing = needed
            .iter()
            .any(|key| !cache.contains(key) && !failed.contains(key));
        drop(cache);
        if !missing {
            self.waiting_since = None;
            return true;
        }
        let since = *self.waiting_since.get_or_insert_with(Instant::now);
        since.elapsed() >= CHUNK_WAIT
    }

    /// Renders and queues one block. Returns false when it had to wait.
    fn render_block(&mut self) -> bool {
        // Stale frames from before a seek still occupy the ring until the
        // device discards them; only render when the block fits physically.
        let ring = &self.shared.ring;
        if ring.capacity_frames() - ring.buffered_frames() < BLOCK_FRAMES as u64 {
            return false;
        }
        let frames = BLOCK;
        let needed = plan_mix_chunks(&self.plan.plan, &self.keys, self.position, frames);
        if !self.ready(&needed) {
            return false;
        }
        self.waiting_since = None;
        let cache = self.worker.cache();
        let mut cache = cache.lock().unwrap_or_else(PoisonError::into_inner);
        let track_loudness = &mut self.track_loudness;
        let rendered = render_mix_tapped(
            &self.plan.plan,
            &mut CachedMixSource::new(&self.keys, &mut cache),
            self.position,
            &mut self.block,
            &mut self.scratch,
            &mut self.levels,
            &mut |index, samples: &[f32], left, right| {
                if let Some((_, meter)) = track_loudness.get_mut(index) {
                    meter.push_scaled(samples, left, right);
                }
            },
        );
        if rendered.is_err() {
            self.block.fill(0.0);
        }
        if let Some((old_plan, old_keys)) = self.previous.take() {
            let old = render_mix_metered(
                &old_plan.plan,
                &mut CachedMixSource::new(&old_keys, &mut cache),
                self.position,
                &mut self.old_block,
                &mut self.crossfade_scratch,
                &mut MixLevels::default(),
            );
            if old.is_ok() {
                crossfade(&self.old_block, &mut self.block);
            }
        }
        drop(cache);
        for frame in self.block.chunks_exact_mut(2) {
            if self.fade_in_remaining == 0 {
                break;
            }
            #[allow(clippy::cast_precision_loss)]
            let gain = (SEEK_FADE_FRAMES - self.fade_in_remaining) as f32 / SEEK_FADE_FRAMES as f32;
            frame[0] *= gain;
            frame[1] *= gain;
            self.fade_in_remaining -= 1;
        }
        // Only this thread writes, so the space checked above remains.
        let _ = self.shared.ring.push(&self.block);
        self.loudness.push(&self.block);
        self.meters.publish(
            &self.levels,
            (
                self.loudness.levels(),
                self.track_loudness.iter().map(|(_, meter)| meter.levels()),
            ),
            self.position,
        );
        self.position += frames;
        true
    }
}

/// Crossfades `new` in place from `old` linearly over the block.
#[allow(clippy::cast_precision_loss)]
fn crossfade(old: &[f32], new: &mut [f32]) {
    let frames = (new.len() / 2).max(1) as f32;
    for (index, (frame, old_frame)) in new.chunks_exact_mut(2).zip(old.chunks_exact(2)).enumerate()
    {
        let gain = index as f32 / frames;
        frame[0] = old_frame[0] * (1.0 - gain) + frame[0] * gain;
        frame[1] = old_frame[1] * (1.0 - gain) + frame[1] * gain;
    }
}
