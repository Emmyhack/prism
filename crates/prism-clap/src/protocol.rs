//! What Prism and the plugin host process say to each other over the host's
//! standard input and output.
//!
//! Every message is a frame: a little-endian `u32` length, then that many
//! bytes. A request or reply is a JSON frame. Audio follows its `Process`
//! request or `Processed` reply as one more frame of little-endian `f32`
//! samples, channel after channel (planar).

use serde::{Deserialize, Serialize};
use std::io::{self, Read, Write};
use std::path::PathBuf;

/// The largest frame either side accepts: 64 MiB.
pub const MAX_FRAME: usize = 64 << 20;

/// One plugin parameter, as the plugin describes it.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct ParamInfo {
    /// The plugin's stable id for it, which projects save.
    pub id: u32,
    /// Its name.
    pub name: String,
    /// Its range and default.
    pub min: f64,
    /// Its largest value.
    pub max: f64,
    /// Its value until set.
    pub default: f64,
    /// Whether it takes whole numbers only.
    pub stepped: bool,
}

/// One plugin a CLAP file offers.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct PluginInfo {
    /// Its reverse-domain id, such as `com.vendor.reverb`.
    pub id: String,
    /// Its name.
    pub name: String,
    /// Who makes it.
    pub vendor: String,
    /// Its version, as the vendor writes it.
    pub version: String,
    /// Its CLAP features, such as `audio-effect` and `stereo`.
    pub features: Vec<String>,
    /// Its parameters.
    pub params: Vec<ParamInfo>,
}

impl PluginInfo {
    /// Whether it processes audio rather than making it.
    #[must_use]
    pub fn is_audio_effect(&self) -> bool {
        self.features
            .iter()
            .any(|feature| feature == "audio-effect")
    }
}

/// A request to the host process.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(tag = "request", rename_all = "kebab-case")]
pub enum Request {
    /// Lists the plugins in the CLAP file at `path`.
    Describe {
        /// The `.clap` file or bundle.
        path: PathBuf,
    },
    /// Makes plugin `plugin_id` of `path` ready to process `channels`
    /// channels at `sample_rate`, at most `max_frames` frames at a time.
    Open {
        /// The `.clap` file or bundle.
        path: PathBuf,
        /// Which of its plugins.
        plugin_id: String,
        /// Samples per second.
        sample_rate: f64,
        /// Channels in and out.
        channels: u32,
        /// The most frames one `Process` carries.
        max_frames: u32,
    },
    /// Sets a parameter of the open plugin from the next block on.
    SetParam {
        /// The parameter's id.
        id: u32,
        /// Its new value.
        value: f64,
    },
    /// Clears the open plugin's state (delay lines, envelopes, tails) as
    /// if it had just been activated; its parameters stay as set.
    Reset,
    /// Processes the audio frame that follows: `frames` frames of every
    /// channel.
    Process {
        /// Frames per channel.
        frames: u32,
    },
    /// Closes the plugin and ends the host process.
    Close,
}

/// The host process's answer to one request.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(tag = "reply", rename_all = "kebab-case")]
pub enum Reply {
    /// The plugins in a CLAP file.
    Described {
        /// Each plugin it offers.
        plugins: Vec<PluginInfo>,
    },
    /// The plugin is ready; its parameters.
    Opened {
        /// Its parameters.
        params: Vec<ParamInfo>,
    },
    /// Done; nothing to return.
    Done,
    /// The processed audio follows, as many samples as were sent.
    Processed,
    /// The request failed.
    Failed {
        /// Why.
        message: String,
    },
}

/// Writes one frame.
///
/// # Errors
///
/// When `bytes` is larger than [`MAX_FRAME`] or the writer fails.
pub fn write_frame(writer: &mut impl Write, bytes: &[u8]) -> io::Result<()> {
    if bytes.len() > MAX_FRAME {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "frame too large",
        ));
    }
    let length = u32::try_from(bytes.len())
        .map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "frame too large"))?;
    writer.write_all(&length.to_le_bytes())?;
    writer.write_all(bytes)?;
    writer.flush()
}

/// Reads one frame.
///
/// # Errors
///
/// When the reader ends or fails, or the frame is larger than
/// [`MAX_FRAME`].
pub fn read_frame(reader: &mut impl Read) -> io::Result<Vec<u8>> {
    let mut length = [0_u8; 4];
    reader.read_exact(&mut length)?;
    let length = usize::try_from(u32::from_le_bytes(length)).unwrap_or(usize::MAX);
    if length > MAX_FRAME {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "frame too large",
        ));
    }
    let mut bytes = vec![0_u8; length];
    reader.read_exact(&mut bytes)?;
    Ok(bytes)
}

/// Writes `message` as a JSON frame.
///
/// # Errors
///
/// When it cannot be encoded or written.
pub fn write_json(writer: &mut impl Write, message: &impl Serialize) -> io::Result<()> {
    let bytes = serde_json::to_vec(message).map_err(io::Error::other)?;
    write_frame(writer, &bytes)
}

/// Reads a JSON frame as `T`.
///
/// # Errors
///
/// When the frame cannot be read or is not a `T`.
pub fn read_json<T: for<'de> Deserialize<'de>>(reader: &mut impl Read) -> io::Result<T> {
    let bytes = read_frame(reader)?;
    serde_json::from_slice(&bytes)
        .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))
}

/// Samples as a frame's bytes.
#[must_use]
pub fn samples_to_bytes(samples: &[f32]) -> Vec<u8> {
    samples
        .iter()
        .flat_map(|sample| sample.to_le_bytes())
        .collect()
}

/// A frame's bytes as samples.
///
/// # Errors
///
/// When the length is not a whole number of samples.
pub fn bytes_to_samples(bytes: &[u8]) -> io::Result<Vec<f32>> {
    if !bytes.len().is_multiple_of(4) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "audio is not whole samples",
        ));
    }
    Ok(bytes
        .chunks_exact(4)
        .map(|chunk| f32::from_le_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]))
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frames_and_messages_round_trip() -> io::Result<()> {
        let mut wire = Vec::new();
        let request = Request::Open {
            path: PathBuf::from("/plugins/gain.clap"),
            plugin_id: "dev.prism.test-gain".to_owned(),
            sample_rate: 48_000.0,
            channels: 2,
            max_frames: 512,
        };
        write_json(&mut wire, &request)?;
        let samples = [0.0, -1.0, 0.5, f32::MIN_POSITIVE];
        write_frame(&mut wire, &samples_to_bytes(&samples))?;
        let mut reader = wire.as_slice();
        assert_eq!(read_json::<Request>(&mut reader)?, request);
        assert_eq!(bytes_to_samples(&read_frame(&mut reader)?)?, samples);
        assert!(read_frame(&mut reader).is_err(), "the stream has ended");
        Ok(())
    }

    #[test]
    fn oversized_and_partial_frames_are_refused() {
        let mut wire = u32::MAX.to_le_bytes().to_vec();
        wire.extend([0; 8]);
        assert!(read_frame(&mut wire.as_slice()).is_err());
        assert!(bytes_to_samples(&[0, 0, 0]).is_err());
    }
}
