//! Audio input for recording into the Track Mixer (`docs/QUESTIONS.md`,
//! "Track input recording").
//!
//! An input device pushes interleaved stereo frames into an [`OutputRing`],
//! which the recorder drains on its own schedule. It is either the system's
//! default input through `cpal` ([`CpalInput`]) or a [`SimulatedInput`] tone.
//! Mono inputs are copied to both channels. Inputs with more channels give
//! their first two. Frames that find the ring full are counted as dropped,
//! and the callback never blocks or allocates.

use super::cpal_device::DeviceError;
use super::ring::OutputRing;
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{FromSample, InputCallbackInfo, SampleFormat, SizedSample, StreamConfig};
use prism_audio::MIX_SAMPLE_RATE;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

/// The largest device block an input converts at once; longer blocks are
/// taken in pieces.
const BLOCK_FRAMES: usize = 4_096;

/// Converts one device block of `channels` interleaved samples into stereo
/// frames in `stereo` and returns how many frames it holds.
#[must_use]
pub fn to_stereo<T>(data: &[T], channels: usize, stereo: &mut [f32]) -> usize
where
    T: Copy,
    f32: FromSample<T>,
{
    let channels = channels.max(1);
    let mut frames = 0;
    for (frame, out) in data.chunks_exact(channels).zip(stereo.chunks_exact_mut(2)) {
        let left = f32::from_sample_(frame[0]);
        let right = frame
            .get(1)
            .map_or(left, |sample| f32::from_sample_(*sample));
        out[0] = left;
        out[1] = right;
        frames += 1;
    }
    frames
}

/// What a running input shares with its recorder.
#[derive(Clone, Debug)]
pub struct InputTap {
    /// Captured stereo frames, oldest first.
    pub ring: Arc<OutputRing>,
    /// Frames lost because the ring was full.
    pub dropped: Arc<AtomicU64>,
    /// Stream errors the backend reported.
    pub errors: Arc<AtomicU64>,
}

impl InputTap {
    /// A tap whose ring holds `capacity_frames` frames.
    #[must_use]
    pub fn new(capacity_frames: usize) -> Self {
        Self {
            ring: Arc::new(OutputRing::new(capacity_frames)),
            dropped: Arc::new(AtomicU64::new(0)),
            errors: Arc::new(AtomicU64::new(0)),
        }
    }

    fn push(&self, stereo: &[f32]) {
        let frames = stereo.len() / 2;
        let written = self.ring.push(stereo);
        if written < frames {
            self.dropped
                .fetch_add((frames - written) as u64, Ordering::Relaxed);
        }
    }
}

/// A running system input stream. Dropping it stops capture.
pub struct CpalInput {
    _stream: cpal::Stream,
    device_name: String,
    sample_rate: u32,
}

impl CpalInput {
    /// Opens the default input device, at the mix rate when it offers it
    /// and its own default rate otherwise, and starts filling `tap`.
    ///
    /// # Errors
    ///
    /// Returns [`DeviceError`] when no input device or usable stream exists,
    /// including when the system denies microphone access.
    pub fn start(tap: InputTap) -> Result<Self, DeviceError> {
        let host = cpal::default_host();
        let device = host
            .default_input_device()
            .ok_or(DeviceError::NoInputDevice)?;
        let device_name = device.description().map_or_else(
            |_| "default input".to_owned(),
            |description| description.name().to_owned(),
        );
        let usable = |format: SampleFormat| {
            matches!(
                format,
                SampleFormat::F32 | SampleFormat::I16 | SampleFormat::I32
            )
        };
        let at_mix_rate = device
            .supported_input_configs()
            .map_err(|error| DeviceError::Backend(error.to_string()))?
            .filter(|config| {
                config.min_sample_rate() <= MIX_SAMPLE_RATE
                    && config.max_sample_rate() >= MIX_SAMPLE_RATE
                    && usable(config.sample_format())
            })
            .min_by_key(|config| {
                (
                    config.sample_format() != SampleFormat::F32,
                    config.channels() != 2,
                    config.channels(),
                )
            })
            .map(|config| config.with_sample_rate(MIX_SAMPLE_RATE));
        let supported = match at_mix_rate {
            Some(config) => config,
            None => device
                .default_input_config()
                .map_err(|error| DeviceError::Backend(error.to_string()))
                .and_then(|config| {
                    if usable(config.sample_format()) {
                        Ok(config)
                    } else {
                        Err(DeviceError::UnsupportedInput)
                    }
                })?,
        };
        let format = supported.sample_format();
        let config: StreamConfig = supported.config();
        let sample_rate = config.sample_rate;
        let stream = match format {
            SampleFormat::F32 => build::<f32>(&device, &config, tap),
            SampleFormat::I16 => build::<i16>(&device, &config, tap),
            SampleFormat::I32 => build::<i32>(&device, &config, tap),
            _ => Err(DeviceError::UnsupportedInput),
        }?;
        stream
            .play()
            .map_err(|error| DeviceError::Backend(error.to_string()))?;
        Ok(Self {
            _stream: stream,
            device_name,
            sample_rate,
        })
    }

    /// The device's display name.
    #[must_use]
    pub fn device_name(&self) -> &str {
        &self.device_name
    }

    /// Frames per second the device captures.
    #[must_use]
    pub const fn sample_rate(&self) -> u32 {
        self.sample_rate
    }
}

fn build<T>(
    device: &cpal::Device,
    config: &StreamConfig,
    tap: InputTap,
) -> Result<cpal::Stream, DeviceError>
where
    T: SizedSample,
    f32: FromSample<T>,
{
    let channels = usize::from(config.channels).max(1);
    let mut stereo = vec![0.0_f32; BLOCK_FRAMES * 2];
    let errors = Arc::clone(&tap.errors);
    device
        .build_input_stream(
            *config,
            move |data: &[T], _: &InputCallbackInfo| {
                for block in data.chunks(BLOCK_FRAMES * channels) {
                    let frames = to_stereo(block, channels, &mut stereo);
                    tap.push(&stereo[..frames * 2]);
                }
            },
            move |_| {
                errors.fetch_add(1, Ordering::Relaxed);
            },
            None,
        )
        .map_err(|error| DeviceError::Backend(error.to_string()))
}

/// A stand-in input that captures a steady sine tone at the mix rate on its
/// own thread, in real time. Used where no microphone is available and by
/// tests.
pub struct SimulatedInput {
    running: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl SimulatedInput {
    /// Starts capturing a `frequency` Hz tone at `amplitude` into `tap` in
    /// blocks of `block_frames`.
    #[must_use]
    pub fn start(tap: InputTap, block_frames: usize, frequency: f32, amplitude: f32) -> Self {
        let running = Arc::new(AtomicBool::new(true));
        let thread = {
            let running = Arc::clone(&running);
            std::thread::Builder::new()
                .name("prism-simulated-input".to_owned())
                .spawn(move || {
                    let block_frames = block_frames.max(1);
                    let period = Duration::from_nanos(
                        u64::try_from(block_frames).unwrap_or(u64::MAX) * 1_000_000_000
                            / u64::from(MIX_SAMPLE_RATE),
                    );
                    let mut block = vec![0.0_f32; block_frames * 2];
                    // 48 000 is exact in f32.
                    #[allow(clippy::cast_precision_loss)]
                    let step = std::f32::consts::TAU * frequency / MIX_SAMPLE_RATE as f32;
                    let mut phase = 0.0_f32;
                    let started = Instant::now();
                    let mut blocks = 0_u32;
                    while running.load(Ordering::Acquire) {
                        // Schedule against the start so periods do not drift.
                        blocks = blocks.saturating_add(1);
                        let due = started + period * blocks;
                        if let Some(wait) = due.checked_duration_since(Instant::now()) {
                            std::thread::sleep(wait);
                        }
                        for frame in block.chunks_exact_mut(2) {
                            let sample = amplitude * phase.sin();
                            frame[0] = sample;
                            frame[1] = sample;
                            phase = (phase + step) % std::f32::consts::TAU;
                        }
                        tap.push(&block);
                    }
                })
                .ok()
        };
        Self { running, thread }
    }

    /// Frames per second the simulated input captures.
    #[must_use]
    pub const fn sample_rate(&self) -> u32 {
        MIX_SAMPLE_RATE
    }
}

impl Drop for SimulatedInput {
    fn drop(&mut self) {
        self.running.store(false, Ordering::Release);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{InputTap, SimulatedInput, to_stereo};
    use std::sync::atomic::Ordering;
    use std::time::{Duration, Instant};

    #[test]
    fn mono_is_copied_and_extra_channels_are_dropped() {
        let mut stereo = [0.0_f32; 8];
        assert_eq!(to_stereo(&[0.25_f32, -0.5], 1, &mut stereo), 2);
        assert_eq!(&stereo[..4], &[0.25, 0.25, -0.5, -0.5]);
        let quad = [1_i16 << 14, -(1 << 14), 0, 0, 0, 1 << 14, 0, 0];
        assert_eq!(to_stereo(&quad, 4, &mut stereo), 2);
        assert_eq!(&stereo[..4], &[0.5, -0.5, 0.0, 0.5]);
    }

    #[test]
    fn the_simulated_input_fills_its_tap_in_real_time_and_counts_overflow() {
        let tap = InputTap::new(48_000);
        let input = SimulatedInput::start(tap.clone(), 480, 440.0, 0.5);
        let started = Instant::now();
        while tap.ring.written() < 4_800 && started.elapsed() < Duration::from_secs(5) {
            std::thread::sleep(Duration::from_millis(5));
        }
        drop(input);
        let mut frames = vec![0.0_f32; 9_600];
        assert_eq!(tap.ring.pop(&mut frames), 4_800);
        let peak = frames
            .iter()
            .fold(0.0_f32, |peak, sample| peak.max(sample.abs()));
        assert!((0.45..=0.5).contains(&peak), "{peak}");
        assert_eq!(tap.dropped.load(Ordering::Relaxed), 0);
        // A full ring counts what it could not keep.
        let small = InputTap::new(4);
        small.push(&[0.0; 12]);
        assert_eq!(small.dropped.load(Ordering::Relaxed), 2);
    }
}
