//! The audio master clock and the device-side consumer (Task 8 contract
//! items 7 and 8).
//!
//! The device callback drives an [`OutputConsumer`]: it copies rendered
//! frames from the ring, applies pause and resume ramps, and publishes which
//! timeline frame it just handed to the device. The clock is that frame
//! minus the device's reported output latency, so video presented by it
//! follows what is audible. Frames missing from the ring (an underrun) play
//! as silence and do not advance the clock.
//!
//! The callback never allocates, blocks or logs. It hands over seeks with a
//! non-blocking `try_lock`, and publishes the clock through a sequence lock
//! that readers retry, so the writer never waits.

use super::ring::OutputRing;
use prism_audio::MIX_SAMPLE_RATE;
use std::sync::atomic::{AtomicBool, AtomicI64, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Instant;

/// Frames over which pause and resume ramp, so they do not click (~2.7 ms).
pub const RAMP_FRAMES: u32 = 128;

/// Where a run of ring frames sits on the timeline.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct Segment {
    /// Ring position of the segment's first frame.
    pub ring_start: u64,
    /// Timeline frame of that first frame.
    pub timeline_start: i64,
    /// Timeline frames each ring frame advances: 1 for normal play,
    /// negative backward, 2 or more faster (a J/L shuttle).
    pub rate: i64,
}

/// State shared by the output thread, the device callback and readers.
#[derive(Debug)]
pub(crate) struct Shared {
    pub ring: OutputRing,
    pub pending_segment: Mutex<Option<Segment>>,
    /// Ring position where the latest segment starts (producer-written).
    pub segment_start: AtomicU64,
    pub playing: AtomicBool,
    pub epoch: Instant,
    // Clock publication (sequence lock: odd while being written).
    sequence: AtomicU64,
    timeline_frame: AtomicI64,
    published_at: AtomicU64,
    latency_frames: AtomicU64,
    block_frames: AtomicU64,
    rate: AtomicI64,
    advancing: AtomicBool,
    underrun_frames: AtomicU64,
    callbacks: AtomicU64,
}

impl Shared {
    pub(crate) fn new(ring_frames: usize, start_frame: i64) -> Self {
        Self {
            ring: OutputRing::new(ring_frames),
            pending_segment: Mutex::new(Some(Segment {
                ring_start: 0,
                timeline_start: start_frame,
                rate: 1,
            })),
            segment_start: AtomicU64::new(0),
            playing: AtomicBool::new(false),
            epoch: Instant::now(),
            sequence: AtomicU64::new(0),
            timeline_frame: AtomicI64::new(start_frame),
            published_at: AtomicU64::new(0),
            latency_frames: AtomicU64::new(0),
            block_frames: AtomicU64::new(0),
            rate: AtomicI64::new(1),
            advancing: AtomicBool::new(false),
            underrun_frames: AtomicU64::new(0),
            callbacks: AtomicU64::new(0),
        }
    }

    /// Nanoseconds since this playback session started.
    /// Frames of the latest segment rendered and not yet consumed; audio
    /// buffered before the latest seek does not count.
    pub(crate) fn current_buffered(&self) -> u64 {
        let start = self
            .ring
            .consumed()
            .max(self.segment_start.load(Ordering::Acquire));
        self.ring.written().saturating_sub(start)
    }

    pub(crate) fn now_nanos(&self) -> u64 {
        u64::try_from(self.epoch.elapsed().as_nanos()).unwrap_or(u64::MAX)
    }

    fn publish(&self, sample: ClockSample) {
        let sequence = self.sequence.load(Ordering::Relaxed);
        self.sequence.store(sequence + 1, Ordering::Release);
        self.timeline_frame
            .store(sample.timeline_frame, Ordering::Release);
        self.published_at.store(sample.at_nanos, Ordering::Release);
        self.latency_frames
            .store(sample.latency_frames, Ordering::Release);
        self.block_frames
            .store(sample.block_frames, Ordering::Release);
        self.rate.store(sample.rate, Ordering::Release);
        self.advancing.store(sample.advancing, Ordering::Release);
        self.sequence.store(sequence + 2, Ordering::Release);
    }

    fn read_clock(&self) -> ClockSample {
        loop {
            let before = self.sequence.load(Ordering::Acquire);
            let sample = ClockSample {
                timeline_frame: self.timeline_frame.load(Ordering::Acquire),
                at_nanos: self.published_at.load(Ordering::Acquire),
                latency_frames: self.latency_frames.load(Ordering::Acquire),
                block_frames: self.block_frames.load(Ordering::Acquire),
                rate: self.rate.load(Ordering::Acquire),
                advancing: self.advancing.load(Ordering::Acquire),
            };
            if before.is_multiple_of(2) && self.sequence.load(Ordering::Acquire) == before {
                return sample;
            }
            std::hint::spin_loop();
        }
    }
}

/// One published clock observation.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct ClockSample {
    /// Timeline frame of the first frame handed to the device in the most
    /// recent callback.
    pub timeline_frame: i64,
    /// When that callback ran, in nanoseconds since the session started.
    pub at_nanos: u64,
    /// Device-reported delay from callback to audible output, in frames.
    pub latency_frames: u64,
    /// Frames in that callback.
    pub block_frames: u64,
    /// Timeline frames each of those frames advanced (see the segment's
    /// rate); 0 in a default sample is read as 1.
    pub rate: i64,
    /// Whether the callback consumed rendered audio (playing, no underrun).
    pub advancing: bool,
}

/// The device side of a playback session; driven by the device callback.
pub struct OutputConsumer {
    shared: Arc<Shared>,
    segment: Segment,
    gain: u32,
    scratch: Vec<f32>,
    /// Whether audio has flowed since the last play or seek; before that,
    /// an empty ring is start-up buffering rather than an underrun.
    primed: bool,
    was_playing: bool,
}

impl OutputConsumer {
    pub(crate) fn new(shared: Arc<Shared>, max_block_frames: usize) -> Self {
        Self {
            shared,
            segment: Segment {
                ring_start: 0,
                timeline_start: 0,
                rate: 1,
            },
            gain: 0,
            scratch: vec![0.0; max_block_frames * 2],
            primed: false,
            was_playing: false,
        }
    }

    /// Fills `out` (interleaved stereo) for the device. `latency_frames` is
    /// the device's callback-to-audible delay; `now_nanos` comes from the
    /// session clock ([`AudioMasterClock::now_nanos`]).
    pub fn fill(&mut self, out: &mut [f32], latency_frames: u64, now_nanos: u64) {
        let shared = Arc::clone(&self.shared);
        if let Ok(mut pending) = shared.pending_segment.try_lock()
            && let Some(segment) = pending.take()
        {
            shared.ring.discard_until(segment.ring_start);
            self.segment = segment;
            self.primed = false;
        }
        let frames = out.len() / 2;
        let playing = shared.playing.load(Ordering::Acquire);
        if playing && !self.was_playing {
            self.primed = false;
        }
        self.was_playing = playing;
        let position = shared.ring.consumed();
        let timeline_frame = self.segment.timeline_start.saturating_add(
            i64::try_from(position.saturating_sub(self.segment.ring_start))
                .unwrap_or(i64::MAX)
                .saturating_mul(self.segment.rate),
        );
        let mut consumed = 0;
        if playing || self.gain > 0 {
            // While ramping out after a pause, only the ramp's frames are read.
            let wanted = if playing {
                frames
            } else {
                frames.min(self.gain as usize)
            };
            if self.scratch.len() < wanted * 2 {
                // Only reached if a device exceeds its announced block size.
                self.scratch.resize(wanted * 2, 0.0);
            }
            consumed = shared.ring.pop(&mut self.scratch[..wanted * 2]);
            self.primed |= consumed > 0;
            if playing && self.primed && consumed < frames {
                shared
                    .underrun_frames
                    .fetch_add((frames - consumed) as u64, Ordering::Relaxed);
            }
        }
        for (index, frame) in out.chunks_exact_mut(2).enumerate() {
            if index < consumed {
                self.gain = if playing {
                    (self.gain + 1).min(RAMP_FRAMES)
                } else {
                    self.gain.saturating_sub(1)
                };
                #[allow(clippy::cast_precision_loss)]
                let ramp = self.gain as f32 / RAMP_FRAMES as f32;
                frame[0] = self.scratch[index * 2] * ramp;
                frame[1] = self.scratch[index * 2 + 1] * ramp;
            } else {
                frame.fill(0.0);
            }
        }
        if consumed < frames && !playing {
            self.gain = 0;
        }
        shared.callbacks.fetch_add(1, Ordering::Relaxed);
        shared.publish(ClockSample {
            timeline_frame,
            at_nanos: now_nanos,
            latency_frames,
            block_frames: consumed as u64,
            rate: self.segment.rate,
            advancing: playing && consumed == frames,
        });
    }
}

/// Reads the audio master clock of a playback session.
#[derive(Clone, Debug)]
pub struct AudioMasterClock {
    shared: Arc<Shared>,
}

impl AudioMasterClock {
    pub(crate) const fn new(shared: Arc<Shared>) -> Self {
        Self { shared }
    }

    /// Nanoseconds since the session started, on the clock devices use.
    #[must_use]
    pub fn now_nanos(&self) -> u64 {
        self.shared.now_nanos()
    }

    /// The most recent published observation.
    #[must_use]
    pub fn sample(&self) -> ClockSample {
        self.shared.read_clock()
    }

    /// The timeline frame audible at `now_nanos`: the last callback's first
    /// frame minus output latency, plus time elapsed since that callback
    /// while audio is advancing (at most one callback's worth, so a stalled
    /// device stops the clock instead of letting it run ahead). When audio
    /// is not advancing (paused, or an underrun) the clock holds at the end
    /// of what the last callback played. Each output frame counts as the
    /// segment's rate in timeline frames, so a shuttle's clock runs
    /// backward or faster.
    #[must_use]
    pub fn position_frames_at(&self, now_nanos: u64) -> i64 {
        let sample = self.sample();
        let rate = if sample.rate == 0 { 1 } else { sample.rate };
        let latency = i64::try_from(sample.latency_frames).unwrap_or(i64::MAX);
        let mut output_frames = -latency;
        if sample.advancing {
            let elapsed = now_nanos.saturating_sub(sample.at_nanos);
            let frames = u128::from(elapsed) * u128::from(MIX_SAMPLE_RATE) / 1_000_000_000;
            let frames = u64::try_from(frames)
                .unwrap_or(u64::MAX)
                .min(sample.block_frames);
            output_frames += i64::try_from(frames).unwrap_or(0);
        } else {
            output_frames += i64::try_from(sample.block_frames).unwrap_or(0);
        }
        sample
            .timeline_frame
            .saturating_add(output_frames.saturating_mul(rate))
    }

    /// The timeline frame audible now.
    #[must_use]
    pub fn position_frames(&self) -> i64 {
        self.position_frames_at(self.now_nanos())
    }

    /// Frames the device wanted while playing but the ring could not supply,
    /// once audio had started flowing after the latest play or seek.
    #[must_use]
    pub fn underrun_frames(&self) -> u64 {
        self.shared.underrun_frames.load(Ordering::Relaxed)
    }

    /// Device callbacks so far.
    #[must_use]
    pub fn callbacks(&self) -> u64 {
        self.shared.callbacks.load(Ordering::Relaxed)
    }
}

/// Queues a seek for the consumer: frames written from `ring_start` play at
/// `timeline_start` onward, and older buffered frames are discarded.
pub(crate) fn queue_segment(shared: &Shared, segment: Segment) {
    shared
        .segment_start
        .store(segment.ring_start, Ordering::Release);
    *shared
        .pending_segment
        .lock()
        .unwrap_or_else(PoisonError::into_inner) = Some(segment);
}
