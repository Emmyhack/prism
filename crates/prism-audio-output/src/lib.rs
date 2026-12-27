//! Realtime audio output for Prism playback (Task 8 contract items 7 to 9).
//!
//! A [`PlaybackSession`] renders the shared mix
//! ([`prism_audio::render_mix_metered`]) on an output thread into a
//! lock-free ring. A device, either the system output through `cpal`
//! ([`CpalOutput`]) or a [`SimulatedDevice`], drives the session's
//! [`OutputConsumer`] from its callback. The [`AudioMasterClock`] reports
//! which timeline frame is audible, and video presentation follows it.
//! Track and master meters come from the [`MeterBank`]. Recording uses an
//! input device ([`CpalInput`] or [`SimulatedInput`]) and a [`WavWriter`].

mod clock;
mod cpal_device;
mod device;
mod feeder;
mod input;
mod meters;
mod ring;
mod session;
mod wav;

pub use clock::{AudioMasterClock, ClockSample, OutputConsumer, RAMP_FRAMES};
pub use cpal_device::{CpalOutput, DeviceError};
pub use device::SimulatedDevice;
pub use feeder::{BLOCK_FRAMES, MAX_RATE, PlaybackPlan};
pub use input::{CpalInput, InputTap, SimulatedInput, to_stereo};
pub use meters::{MAX_METERED_TRACKS, MeterBank, MeterSnapshot, PEAK_HOLD, PeakHold};
pub use ring::OutputRing;
pub use session::{PlaybackSession, SessionConfig};
pub use wav::WavWriter;
