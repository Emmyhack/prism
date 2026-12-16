//! The system audio device through `cpal`.
//!
//! The stream runs at the mix rate (48 kHz). Mix stereo goes to the first
//! two device channels; any further channels are silent. The callback's
//! output latency is the gap between the callback and the playback instant
//! `cpal` reports for its data.

use super::clock::{AudioMasterClock, OutputConsumer};
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{FromSample, OutputCallbackInfo, SampleFormat, SizedSample, StreamConfig};
use prism_audio::MIX_SAMPLE_RATE;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use thiserror::Error;

/// Why the system device could not be opened.
#[derive(Debug, Error)]
pub enum DeviceError {
    /// No default output device exists.
    #[error("no audio output device is available")]
    NoDevice,
    /// The device offers no 48 kHz stereo configuration Prism can feed.
    #[error("the audio output device does not support 48 kHz stereo output")]
    UnsupportedConfig,
    /// No default input device exists.
    #[error("no audio input device is available")]
    NoInputDevice,
    /// The input device offers no sample format Prism can record.
    #[error("the audio input device does not offer a format Prism can record")]
    UnsupportedInput,
    /// The audio backend refused the request.
    #[error("audio output failed: {0}")]
    Backend(String),
}

/// A running system output stream. Dropping it stops output.
pub struct CpalOutput {
    _stream: cpal::Stream,
    errors: Arc<AtomicU64>,
    device_name: String,
    channels: u16,
}

impl CpalOutput {
    /// Opens the default output device and starts feeding it from
    /// `consumer`, timing callbacks with `clock`.
    ///
    /// # Errors
    ///
    /// Returns [`DeviceError`] when no suitable device or stream exists.
    pub fn start(consumer: OutputConsumer, clock: AudioMasterClock) -> Result<Self, DeviceError> {
        let host = cpal::default_host();
        let device = host.default_output_device().ok_or(DeviceError::NoDevice)?;
        let device_name = device.description().map_or_else(
            |_| "default output".to_owned(),
            |description| description.name().to_owned(),
        );
        let supported = device
            .supported_output_configs()
            .map_err(|error| DeviceError::Backend(error.to_string()))?
            .filter(|config| {
                config.channels() >= 2
                    && config.min_sample_rate() <= MIX_SAMPLE_RATE
                    && config.max_sample_rate() >= MIX_SAMPLE_RATE
                    && matches!(
                        config.sample_format(),
                        SampleFormat::F32 | SampleFormat::I16 | SampleFormat::I32
                    )
            })
            .min_by_key(|config| {
                (
                    config.sample_format() != SampleFormat::F32,
                    config.channels(),
                )
            })
            .ok_or(DeviceError::UnsupportedConfig)?
            .with_sample_rate(MIX_SAMPLE_RATE);
        let format = supported.sample_format();
        let config: StreamConfig = supported.config();
        let channels = config.channels;
        let errors = Arc::new(AtomicU64::new(0));
        let stream = match format {
            SampleFormat::F32 => build::<f32>(&device, &config, consumer, clock, &errors),
            SampleFormat::I16 => build::<i16>(&device, &config, consumer, clock, &errors),
            SampleFormat::I32 => build::<i32>(&device, &config, consumer, clock, &errors),
            _ => Err(DeviceError::UnsupportedConfig),
        }?;
        stream
            .play()
            .map_err(|error| DeviceError::Backend(error.to_string()))?;
        Ok(Self {
            _stream: stream,
            errors,
            device_name,
            channels,
        })
    }

    /// Stream errors reported by the backend (including xruns) so far.
    #[must_use]
    pub fn errors(&self) -> u64 {
        self.errors.load(Ordering::Relaxed)
    }

    /// The device's display name.
    #[must_use]
    pub fn device_name(&self) -> &str {
        &self.device_name
    }

    /// Device channels; the mix uses the first two.
    #[must_use]
    pub const fn channels(&self) -> u16 {
        self.channels
    }
}

fn build<T>(
    device: &cpal::Device,
    config: &StreamConfig,
    mut consumer: OutputConsumer,
    clock: AudioMasterClock,
    errors: &Arc<AtomicU64>,
) -> Result<cpal::Stream, DeviceError>
where
    T: SizedSample + FromSample<f32>,
{
    let channels = usize::from(config.channels).max(1);
    let mut stereo = vec![0.0_f32; 8_192 * 2];
    let error_count = Arc::clone(errors);
    device
        .build_output_stream(
            *config,
            move |data: &mut [T], info: &OutputCallbackInfo| {
                let frames = data.len() / channels;
                if stereo.len() < frames * 2 {
                    // Only if the device exceeds every block size seen so far.
                    stereo.resize(frames * 2, 0.0);
                }
                let timestamp = info.timestamp();
                let delay = timestamp.playback.duration_since(timestamp.callback);
                let latency =
                    u64::try_from(delay.as_nanos() * u128::from(MIX_SAMPLE_RATE) / 1_000_000_000)
                        .unwrap_or(0);
                consumer.fill(&mut stereo[..frames * 2], latency, clock.now_nanos());
                for (frame, mixed) in data.chunks_exact_mut(channels).zip(stereo.chunks_exact(2)) {
                    for (channel, sample) in frame.iter_mut().enumerate() {
                        let value = if channel < 2 { mixed[channel] } else { 0.0 };
                        *sample = T::from_sample(value);
                    }
                }
            },
            move |_| {
                error_count.fetch_add(1, Ordering::Relaxed);
            },
            None,
        )
        .map_err(|error| DeviceError::Backend(error.to_string()))
}
