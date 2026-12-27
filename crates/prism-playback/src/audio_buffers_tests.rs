//! Decoded audio buffers: cache bounds, read-ahead planning and the worker.

use super::audio_buffers::{
    AudioBufferWorker, AudioChunkCache, AudioChunkDecoder, AudioChunkKey, AudioChunkRequest,
    AudioSource, AudioSourceKey, plan_audio_chunks,
};
use prism_core::{ClipId, MediaAssetId, SequenceId, TrackId};
use prism_project::{Clip, ClipTransform, MediaAsset, Project, Sequence, Track, TrackKind};
use prism_timeline::RationalTime;
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::time::Duration;

type TestResult<T = ()> = Result<T, Box<dyn std::error::Error>>;

const WAIT: Duration = Duration::from_secs(5);

fn source(sha: &str) -> AudioSourceKey {
    AudioSourceKey {
        sha256: sha.repeat(64),
        byte_length: 1_000,
        audio_ordinal: 0,
        speed: prism_timeline::RationalTime::from_integer(1),
        maintain_pitch: true,
    }
}

fn key(sha: &str, index: u64) -> AudioChunkKey {
    AudioChunkKey {
        source: source(sha),
        index,
    }
}

fn request(sha: &str, index: u64) -> AudioChunkRequest {
    AudioChunkRequest {
        key: key(sha, index),
        path: PathBuf::from(format!("/media/{sha}.wav")),
        channels: 2,
    }
}

#[test]
fn cache_evicts_least_recently_used_chunks_within_its_byte_bound() {
    // Room for three 4-sample chunks (16 bytes each).
    let mut cache = AudioChunkCache::new(48);
    for index in 0..3 {
        cache.insert(key("a", index), vec![0.0; 4]);
    }
    assert_eq!((cache.len(), cache.used_bytes()), (3, 48));
    // Touch chunk 0 so chunk 1 is now the oldest.
    assert!(cache.get(&key("a", 0)).is_some());
    cache.insert(key("a", 3), vec![1.0; 4]);
    assert!(cache.contains(&key("a", 0)));
    assert!(
        !cache.contains(&key("a", 1)),
        "least recently used is evicted"
    );
    assert_eq!(cache.used_bytes(), 48);
    // Replacing a chunk does not double count; an oversized chunk is refused.
    cache.insert(key("a", 3), vec![2.0; 4]);
    assert_eq!(cache.used_bytes(), 48);
    cache.insert(key("b", 0), vec![0.0; 13]);
    assert!(!cache.contains(&key("b", 0)));
    assert_eq!(cache.get(&key("a", 3)).as_deref(), Some(&[2.0; 4][..]));
}

fn s(seconds: i64) -> RationalTime {
    RationalTime::from_integer(seconds)
}

fn clip(
    media_id: MediaAssetId,
    start: RationalTime,
    source_start: RationalTime,
    duration: RationalTime,
) -> Clip {
    Clip {
        speed: prism_project::NORMAL_SPEED,
        id: ClipId::new(),
        media_id,
        timeline_start: start,
        source_start,
        source_duration: duration,
        transform: ClipTransform::default(),
    }
}

fn track(clips: Vec<Clip>, muted: bool) -> Track {
    Track {
        id: TrackId::new(),
        kind: TrackKind::Audio,
        clips,
        locked: false,
        visible: true,
        muted,
    }
}

/// Media `a` and `c` are online, `b` is offline. Tracks:
/// - A (media a): 0-2.5 s from source 1 s
/// - muted (media a): 0-10 s from source 50 s
/// - offline (media b): 0-10 s
/// - D (media c): 0.5-1.5 s from source 1.5 s
fn planning_project() -> TestResult<(Project, SequenceId, BTreeMap<MediaAssetId, AudioSource>)> {
    let mut project = Project::new("Planning");
    let sequence_id = SequenceId::new();
    let media = ["a", "b", "c"].map(|name| (name, MediaAssetId::new()));
    for (name, id) in media {
        project.media.insert(
            id,
            MediaAsset {
                id,
                source_path: format!("/media/{name}.wav"),
                proxy_path: None,
                proxy_source_fingerprint: None,
            },
        );
    }
    let [(_, a), (_, b), (_, c)] = media;
    let half = RationalTime::new(1, 2)?;
    project.sequences.insert(
        sequence_id,
        Sequence {
            id: sequence_id,
            name: "Main".to_owned(),
            markers: Vec::new(),
            transitions: Vec::new(),
            titles: Vec::new(),
            tracks: vec![
                track(vec![clip(a, s(0), s(1), RationalTime::new(5, 2)?)], false),
                track(vec![clip(a, s(0), s(50), s(10))], true),
                track(vec![clip(b, s(0), s(0), s(10))], false),
                track(vec![clip(c, half, RationalTime::new(3, 2)?, s(1))], false),
            ],
        },
    );
    let sources = [("a", a), ("c", c)]
        .into_iter()
        .map(|(name, id)| {
            (
                id,
                AudioSource {
                    path: PathBuf::from(format!("/media/{name}.wav")),
                    key: source(name),
                    channels: 2,
                },
            )
        })
        .collect();
    Ok((project, sequence_id, sources))
}

#[test]
fn plan_orders_chunks_by_need_and_skips_muted_and_offline_audio() -> TestResult {
    let (project, sequence_id, sources) = planning_project()?;
    let plan = plan_audio_chunks(&project, sequence_id, s(0), s(10), &sources)?;
    let keys: Vec<AudioChunkKey> = plan.into_iter().map(|request| request.key).collect();
    // A needs source 1-3.5 s (chunks 1, 2, 3 at timeline 0, 1, 2 s); D needs
    // source 1.5-2.5 s (chunks 1, 2 at timeline 0.5, 1 s).
    assert_eq!(
        keys,
        vec![
            key("a", 1),
            key("c", 1),
            key("a", 2),
            key("c", 2),
            key("a", 3)
        ]
    );

    // A short window late in A's clip needs only its last chunk.
    let plan = plan_audio_chunks(
        &project,
        sequence_id,
        s(2),
        RationalTime::new(1, 4)?,
        &sources,
    )?;
    assert_eq!(
        plan.into_iter()
            .map(|request| request.key)
            .collect::<Vec<_>>(),
        vec![key("a", 3)]
    );
    assert!(plan_audio_chunks(&project, SequenceId::new(), s(0), s(1), &sources).is_err());
    assert!(plan_audio_chunks(&project, sequence_id, s(-1), s(1), &sources).is_err());
    Ok(())
}

/// Records every decode; blocks while `hold` is set until cancelled.
struct FakeDecoder {
    calls: Arc<Mutex<Vec<AudioChunkKey>>>,
    started: mpsc::Sender<AudioChunkKey>,
    hold: Arc<AtomicBool>,
}

impl AudioChunkDecoder for FakeDecoder {
    fn decode(
        &mut self,
        request: &AudioChunkRequest,
        cancelled: &AtomicBool,
    ) -> Result<Vec<f32>, String> {
        if let Ok(mut calls) = self.calls.lock() {
            calls.push(request.key.clone());
        }
        let _ = self.started.send(request.key.clone());
        while self.hold.load(Ordering::Acquire) {
            if cancelled.load(Ordering::Acquire) {
                return Err("cancelled".to_owned());
            }
            std::thread::sleep(Duration::from_millis(1));
        }
        if request.key.index == 99 {
            return Err("unreadable".to_owned());
        }
        #[allow(clippy::cast_precision_loss)]
        Ok(vec![request.key.index as f32; 4])
    }
}

struct Harness {
    worker: AudioBufferWorker,
    calls: Arc<Mutex<Vec<AudioChunkKey>>>,
    started: mpsc::Receiver<AudioChunkKey>,
    hold: Arc<AtomicBool>,
}

fn harness(cache_bytes: usize) -> Harness {
    let calls = Arc::new(Mutex::new(Vec::new()));
    let hold = Arc::new(AtomicBool::new(false));
    let (sender, started) = mpsc::channel();
    let worker = AudioBufferWorker::spawn(
        cache_bytes,
        FakeDecoder {
            calls: Arc::clone(&calls),
            started: sender,
            hold: Arc::clone(&hold),
        },
    );
    Harness {
        worker,
        calls,
        started,
        hold,
    }
}

fn calls(harness: &Harness) -> Vec<AudioChunkKey> {
    harness
        .calls
        .lock()
        .map(|calls| calls.clone())
        .unwrap_or_default()
}

#[test]
fn worker_decodes_each_planned_chunk_once_in_order() -> TestResult {
    let harness = harness(1 << 20);
    harness
        .worker
        .prefetch(1, vec![request("a", 0), request("a", 1), request("b", 0)]);
    assert!(harness.worker.wait_idle(WAIT));
    assert_eq!(calls(&harness), vec![key("a", 0), key("a", 1), key("b", 0)]);
    let cache = harness.worker.cache();
    assert_eq!(
        cache
            .lock()
            .map_err(|_| "poisoned")?
            .get(&key("a", 1))
            .as_deref(),
        Some(&[1.0; 4][..])
    );
    // Cached chunks are not decoded again.
    harness
        .worker
        .prefetch(1, vec![request("a", 1), request("a", 2)]);
    assert!(harness.worker.wait_idle(WAIT));
    assert_eq!(calls(&harness).len(), 4);
    assert!(harness.worker.take_failures().is_empty());
    Ok(())
}

#[test]
fn a_new_generation_cancels_unneeded_work_and_ignores_older_plans() -> TestResult {
    let harness = harness(1 << 20);
    harness.hold.store(true, Ordering::Release);
    harness
        .worker
        .prefetch(1, vec![request("a", 0), request("a", 1)]);
    assert_eq!(harness.started.recv_timeout(WAIT)?, key("a", 0));
    // A seek: the new plan needs neither old chunk.
    harness.worker.prefetch(2, vec![request("b", 5)]);
    assert_eq!(
        harness.started.recv_timeout(WAIT)?,
        key("b", 5),
        "cancelled promptly"
    );
    // A late plan from the old generation is ignored.
    harness.worker.prefetch(1, vec![request("a", 7)]);
    harness.hold.store(false, Ordering::Release);
    assert!(harness.worker.wait_idle(WAIT));
    assert_eq!(calls(&harness), vec![key("a", 0), key("b", 5)]);
    let cache = harness.worker.cache();
    let cache = cache.lock().map_err(|_| "poisoned")?;
    assert!(
        !cache.contains(&key("a", 0)),
        "a cancelled decode is not cached"
    );
    assert!(cache.contains(&key("b", 5)));
    drop(cache);
    assert!(
        harness.worker.take_failures().is_empty(),
        "cancellation is not a failure"
    );
    Ok(())
}

#[test]
fn an_in_flight_decode_the_new_plan_still_needs_keeps_running() -> TestResult {
    let harness = harness(1 << 20);
    harness.hold.store(true, Ordering::Release);
    harness
        .worker
        .prefetch(1, vec![request("a", 0), request("a", 1)]);
    assert_eq!(harness.started.recv_timeout(WAIT)?, key("a", 0));
    harness
        .worker
        .prefetch(2, vec![request("a", 0), request("a", 2)]);
    harness.hold.store(false, Ordering::Release);
    assert!(harness.worker.wait_idle(WAIT));
    assert_eq!(calls(&harness), vec![key("a", 0), key("a", 2)]);
    let cache = harness.worker.cache();
    assert!(cache.lock().map_err(|_| "poisoned")?.contains(&key("a", 0)));
    Ok(())
}

#[test]
fn decode_failures_are_reported_and_drop_stops_the_worker() {
    let harness = harness(1 << 20);
    harness
        .worker
        .prefetch(1, vec![request("a", 99), request("a", 0)]);
    assert!(harness.worker.wait_idle(WAIT));
    let failures = harness.worker.take_failures();
    assert_eq!(failures, vec![(key("a", 99), "unreadable".to_owned())]);
    assert!(harness.worker.take_failures().is_empty());
    // Dropping while a decode is held cancels it and joins the thread.
    harness.hold.store(true, Ordering::Release);
    harness.worker.prefetch(2, vec![request("a", 4)]);
    drop(harness);
}
