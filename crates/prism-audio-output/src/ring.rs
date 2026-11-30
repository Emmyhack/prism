//! A lock-free single-producer, single-consumer ring of interleaved stereo
//! frames.
//!
//! The output thread writes rendered blocks; the device callback reads them.
//! Samples are stored as `f32` bit patterns in atomics, so the ring needs no
//! `unsafe` and neither side ever blocks or allocates after construction.

use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};

/// Interleaved stereo frames in flight between the output thread and the
/// device callback.
#[derive(Debug)]
pub struct OutputRing {
    samples: Box<[AtomicU32]>,
    capacity: u64,
    /// Frames ever written; only the producer stores it.
    write: AtomicU64,
    /// Frames ever consumed or discarded; only the consumer stores it.
    read: AtomicU64,
}

impl OutputRing {
    /// A ring holding up to `capacity_frames` stereo frames (at least 1).
    #[must_use]
    pub fn new(capacity_frames: usize) -> Self {
        let capacity_frames = capacity_frames.max(1);
        Self {
            samples: (0..capacity_frames * 2)
                .map(|_| AtomicU32::new(0))
                .collect(),
            capacity: capacity_frames as u64,
            write: AtomicU64::new(0),
            read: AtomicU64::new(0),
        }
    }

    /// Capacity in frames.
    #[must_use]
    pub const fn capacity_frames(&self) -> u64 {
        self.capacity
    }

    /// Frames written so far (the producer's position).
    #[must_use]
    pub fn written(&self) -> u64 {
        self.write.load(Ordering::Acquire)
    }

    /// Frames consumed so far (the consumer's position).
    #[must_use]
    pub fn consumed(&self) -> u64 {
        self.read.load(Ordering::Acquire)
    }

    /// Frames buffered and not yet consumed.
    #[must_use]
    pub fn buffered_frames(&self) -> u64 {
        self.written().saturating_sub(self.consumed())
    }

    fn slot(&self, frame: u64, channel: usize) -> &AtomicU32 {
        // `frame % capacity` is below `capacity`, which came from a usize.
        let index = usize::try_from(frame % self.capacity).unwrap_or(0);
        &self.samples[index * 2 + channel]
    }

    /// Producer: appends whole frames from `samples` (interleaved stereo)
    /// while space remains. Returns the frames written.
    pub fn push(&self, samples: &[f32]) -> usize {
        let write = self.write.load(Ordering::Relaxed);
        let free = self.capacity - write.saturating_sub(self.read.load(Ordering::Acquire));
        let frames = (samples.len() / 2).min(usize::try_from(free).unwrap_or(usize::MAX));
        for (offset, frame) in samples.chunks_exact(2).take(frames).enumerate() {
            let at = write + offset as u64;
            self.slot(at, 0)
                .store(frame[0].to_bits(), Ordering::Relaxed);
            self.slot(at, 1)
                .store(frame[1].to_bits(), Ordering::Relaxed);
        }
        self.write.store(write + frames as u64, Ordering::Release);
        frames
    }

    /// Consumer: fills `out` (interleaved stereo) from the oldest frames and
    /// returns how many frames were read. Unfilled frames are left as they
    /// are for the caller to silence.
    pub fn pop(&self, out: &mut [f32]) -> usize {
        let read = self.read.load(Ordering::Relaxed);
        let available = self.write.load(Ordering::Acquire).saturating_sub(read);
        let frames = (out.len() / 2).min(usize::try_from(available).unwrap_or(usize::MAX));
        for (offset, frame) in out.chunks_exact_mut(2).take(frames).enumerate() {
            let at = read + offset as u64;
            frame[0] = f32::from_bits(self.slot(at, 0).load(Ordering::Relaxed));
            frame[1] = f32::from_bits(self.slot(at, 1).load(Ordering::Relaxed));
        }
        self.read.store(read + frames as u64, Ordering::Release);
        frames
    }

    /// Consumer: drops every frame written before `position`, used when a
    /// seek makes buffered audio stale.
    pub fn discard_until(&self, position: u64) {
        let read = self.read.load(Ordering::Relaxed);
        let target = position.min(self.write.load(Ordering::Acquire));
        if target > read {
            self.read.store(target, Ordering::Release);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::OutputRing;
    use std::sync::Arc;

    #[test]
    #[allow(clippy::float_cmp)]
    fn pushes_and_pops_frames_in_order_within_capacity() {
        let ring = OutputRing::new(4);
        assert_eq!(ring.push(&[1.0, -1.0, 2.0, -2.0, 3.0, -3.0]), 3);
        assert_eq!(ring.push(&[4.0, -4.0, 5.0, -5.0]), 1, "only one frame free");
        let mut out = [0.0; 6];
        assert_eq!(ring.pop(&mut out), 3);
        assert_eq!(out, [1.0, -1.0, 2.0, -2.0, 3.0, -3.0]);
        assert_eq!(ring.push(&[6.0, -6.0, 7.0, -7.0]), 2, "wraps around");
        let mut out = [9.0; 8];
        assert_eq!(ring.pop(&mut out), 3);
        assert_eq!(&out[..6], &[4.0, -4.0, 6.0, -6.0, 7.0, -7.0]);
        assert_eq!(
            out[6].to_bits(),
            9.0_f32.to_bits(),
            "unfilled frames untouched"
        );
        assert_eq!(ring.buffered_frames(), 0);
    }

    #[test]
    fn discarding_skips_stale_frames_but_never_past_written() {
        let ring = OutputRing::new(8);
        ring.push(&[1.0; 10]);
        ring.discard_until(3);
        let mut out = [0.0; 4];
        assert_eq!(ring.pop(&mut out), 2);
        ring.discard_until(100);
        assert_eq!(ring.consumed(), 5);
        assert_eq!(ring.buffered_frames(), 0);
    }

    #[test]
    fn concurrent_producer_and_consumer_preserve_every_frame() -> Result<(), String> {
        let ring = Arc::new(OutputRing::new(64));
        let total = 100_000_u32;
        let producer = {
            let ring = Arc::clone(&ring);
            std::thread::spawn(move || {
                let mut next = 0_u32;
                while next < total {
                    #[allow(clippy::cast_precision_loss)]
                    let frame = [next as f32, -(next as f32)];
                    if ring.push(&frame) == 1 {
                        next += 1;
                    } else {
                        std::thread::yield_now();
                    }
                }
            })
        };
        let mut expected = 0_u32;
        let mut out = [0.0_f32; 32];
        while expected < total {
            let frames = ring.pop(&mut out);
            for frame in out.chunks_exact(2).take(frames) {
                #[allow(clippy::cast_precision_loss)]
                let want = expected as f32;
                if frame[0].to_bits() != want.to_bits() || frame[1].to_bits() != (-want).to_bits() {
                    return Err(format!("frame {expected} corrupted: {frame:?}"));
                }
                expected += 1;
            }
            if frames == 0 {
                std::thread::yield_now();
            }
        }
        producer.join().map_err(|_| "producer panicked".to_owned())
    }
}
