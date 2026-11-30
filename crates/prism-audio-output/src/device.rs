//! Devices that drive an [`OutputConsumer`].

use super::clock::OutputConsumer;
use prism_audio::MIX_SAMPLE_RATE;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

/// A stand-in device that consumes fixed blocks at the mix rate on its own
/// thread and discards them. Used where no audio hardware is available and
/// by tests; its clock advances exactly like a real device's.
pub struct SimulatedDevice {
    running: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl SimulatedDevice {
    /// Starts consuming `block_frames` per period with `latency_frames` of
    /// reported output delay.
    #[must_use]
    pub fn start(
        mut consumer: OutputConsumer,
        block_frames: usize,
        latency_frames: u64,
        now_nanos: impl Fn() -> u64 + Send + 'static,
    ) -> Self {
        let running = Arc::new(AtomicBool::new(true));
        let thread = {
            let running = Arc::clone(&running);
            std::thread::Builder::new()
                .name("prism-simulated-audio".to_owned())
                .spawn(move || {
                    let block_frames = block_frames.max(1);
                    let period = Duration::from_nanos(
                        u64::try_from(block_frames).unwrap_or(u64::MAX) * 1_000_000_000
                            / u64::from(MIX_SAMPLE_RATE),
                    );
                    let mut buffer = vec![0.0_f32; block_frames * 2];
                    let started = Instant::now();
                    let mut blocks = 0_u32;
                    while running.load(Ordering::Acquire) {
                        consumer.fill(&mut buffer, latency_frames, now_nanos());
                        blocks = blocks.saturating_add(1);
                        // Schedule against the start so periods do not drift.
                        let due = started + period * blocks;
                        if let Some(wait) = due.checked_duration_since(Instant::now()) {
                            std::thread::sleep(wait);
                        }
                    }
                })
                .ok()
        };
        Self { running, thread }
    }
}

impl Drop for SimulatedDevice {
    fn drop(&mut self) {
        self.running.store(false, Ordering::Release);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}
