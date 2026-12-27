//! A playback session: the output thread, the shared ring and the clock.

use super::clock::{AudioMasterClock, OutputConsumer, Shared};
use super::feeder::{Feeder, MAX_RATE, Message, PlaybackPlan};
use super::meters::MeterBank;
use prism_playback::{AudioBufferWorker, AudioChunkDecoder};
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::sync::mpsc::{Sender, channel};
use std::thread::JoinHandle;

/// Session sizing.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct SessionConfig {
    /// Ring capacity in frames.
    pub ring_frames: usize,
    /// Frames the output thread keeps buffered ahead of the device.
    pub target_frames: u64,
    /// Largest device callback, in frames, served without allocating.
    pub max_device_block_frames: usize,
    /// Decoded-chunk cache size in bytes.
    pub cache_bytes: usize,
}

impl Default for SessionConfig {
    fn default() -> Self {
        Self {
            ring_frames: 16_384,
            target_frames: 4_096,
            max_device_block_frames: 8_192,
            cache_bytes: 256 << 20,
        }
    }
}

/// Plays the shared mix of one sequence. Dropping it stops the output
/// thread; the device stream holding the [`OutputConsumer`] should be
/// dropped first.
pub struct PlaybackSession {
    shared: Arc<Shared>,
    meters: Arc<MeterBank>,
    messages: Sender<Message>,
    thread: Option<JoinHandle<()>>,
}

impl PlaybackSession {
    /// Starts a paused session playing `plan` from timeline frame
    /// `start_frame`, decoding with `decoder`. Returns the consumer to hand
    /// to a device.
    #[must_use]
    pub fn start(
        start_frame: i64,
        plan: PlaybackPlan,
        decoder: impl AudioChunkDecoder,
        config: SessionConfig,
    ) -> (Self, OutputConsumer) {
        let shared = Arc::new(Shared::new(config.ring_frames, start_frame));
        let meters = Arc::new(MeterBank::default());
        let (messages, receiver) = channel();
        let feeder = Feeder::new(
            Arc::clone(&shared),
            Arc::clone(&meters),
            AudioBufferWorker::spawn(config.cache_bytes, decoder),
            receiver,
            config.target_frames.min(shared.ring.capacity_frames()),
            start_frame,
            plan,
        );
        let thread = std::thread::Builder::new()
            .name("prism-audio-output".to_owned())
            .spawn(move || feeder.run())
            .ok();
        let consumer = OutputConsumer::new(Arc::clone(&shared), config.max_device_block_frames);
        (
            Self {
                shared,
                meters,
                messages,
                thread,
            },
            consumer,
        )
    }

    /// A new consumer for this session, for a replacement device (for
    /// example after a system device failed to open). Only one consumer
    /// may run at a time.
    #[must_use]
    pub fn consumer(&self, max_device_block_frames: usize) -> OutputConsumer {
        OutputConsumer::new(Arc::clone(&self.shared), max_device_block_frames)
    }

    /// Replaces the mix plan; the change crossfades over one block.
    pub fn set_plan(&self, plan: PlaybackPlan) {
        let _ = self.messages.send(Message::Plan(plan));
    }

    /// Moves playback to timeline frame `frame` at normal speed,
    /// discarding buffered audio.
    pub fn seek(&self, frame: i64) {
        self.seek_at_rate(frame, 1);
    }

    /// Moves playback to timeline frame `frame` and plays on at `rate`
    /// timeline frames per output frame, for a J/L shuttle: negative plays
    /// backward (reversed), and 2 or more plays faster with the pitch
    /// rising. The rate is limited to [`MAX_RATE`] either way; 0 is 1. The
    /// clock follows the rate.
    pub fn seek_at_rate(&self, frame: i64, rate: i64) {
        let _ = self.messages.send(Message::Seek {
            frame,
            rate: valid_rate(rate),
            length: None,
        });
    }

    /// Plays `frames` output frames from timeline frame `frame` at `rate`
    /// (as [`Self::seek_at_rate`]), fading out at the end, then silence
    /// until the next seek: a burst for audio scrubbing. The burst ends
    /// by itself, however late the next call comes.
    pub fn burst(&self, frame: i64, rate: i64, frames: usize) {
        let _ = self.messages.send(Message::Seek {
            frame,
            rate: valid_rate(rate),
            length: Some(frames),
        });
    }

    /// Starts the loudness readings again from silence.
    pub fn reset_loudness(&self) {
        let _ = self.messages.send(Message::ResetLoudness);
    }

    /// Starts or resumes output (ramping in).
    pub fn play(&self) {
        self.shared.playing.store(true, Ordering::Release);
    }

    /// Pauses output (ramping out); the clock stops.
    pub fn pause(&self) {
        self.shared.playing.store(false, Ordering::Release);
    }

    /// Whether output is playing.
    #[must_use]
    pub fn is_playing(&self) -> bool {
        self.shared.playing.load(Ordering::Acquire)
    }

    /// Frames of the current position rendered and waiting for the
    /// device; audio buffered before the latest seek does not count.
    #[must_use]
    pub fn buffered_frames(&self) -> u64 {
        self.shared.current_buffered()
    }

    /// The audio master clock.
    #[must_use]
    pub fn clock(&self) -> AudioMasterClock {
        AudioMasterClock::new(Arc::clone(&self.shared))
    }

    /// Track and master meters.
    #[must_use]
    pub fn meters(&self) -> Arc<MeterBank> {
        Arc::clone(&self.meters)
    }
}

impl Drop for PlaybackSession {
    fn drop(&mut self) {
        self.shared.playing.store(false, Ordering::Release);
        let _ = self.messages.send(Message::Stop);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

/// A rate the feeder plays: 0 is 1, and past [`MAX_RATE`] is [`MAX_RATE`].
const fn valid_rate(rate: i64) -> i64 {
    if rate == 0 {
        1
    } else if rate > MAX_RATE {
        MAX_RATE
    } else if rate < -MAX_RATE {
        -MAX_RATE
    } else {
        rate
    }
}
