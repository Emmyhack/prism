//! Mix-format audio decoding (Task 8): 48 kHz interleaved stereo `f32`.
//!
//! Every audio source is decoded to this one format before mixing, so
//! playback and export read identical samples. Mono sources feed both
//! channels at full level; other layouts use `FFmpeg`'s stereo downmix.

use super::{
    Command, FfmpegReferenceDecoder, MAX_REFERENCE_AUDIO_BYTES, MediaError, MediaProcessControl,
    Path, supervised_process,
};

/// Sample rate of the shared mix format.
pub const MIX_SAMPLE_RATE: u32 = 48_000;

/// Samples per frame in the shared mix format (interleaved left, right).
pub const MIX_CHANNELS: usize = 2;

/// One bounded window of a source audio stream in the mix format.
#[derive(Clone, Copy, Debug)]
pub struct MixAudioRequest<'a> {
    /// Source media file.
    pub path: &'a Path,
    /// Zero-based index among the file's audio streams.
    pub audio_ordinal: u32,
    /// Source channel count from inspection; 1 selects the mono mapping.
    pub source_channels: u32,
    /// First output frame, counted at [`MIX_SAMPLE_RATE`] from source time zero.
    pub start_frame: u64,
    /// Number of output frames wanted; fewer are returned at end of stream.
    pub frames: usize,
    /// How far before `start_frame` decoding begins, so decoder and
    /// resampler state are warm and adjacent windows join smoothly. The
    /// window is then cut at `start_frame` by source timestamp.
    pub preroll_frames: usize,
}

/// Formats `frame / MIX_SAMPLE_RATE` seconds with nanosecond precision.
fn frame_timestamp(frame: u64) -> String {
    let rate = u64::from(MIX_SAMPLE_RATE);
    let seconds = frame / rate;
    let nanoseconds =
        (u128::from(frame % rate) * 1_000_000_000 + u128::from(rate) / 2) / u128::from(rate);
    format!("{seconds}.{nanoseconds:09}")
}

impl FfmpegReferenceDecoder {
    /// Decodes one window of a source audio stream to interleaved 48 kHz
    /// stereo `f32`, with a deadline and caller cancellation.
    ///
    /// The window starts exactly at `start_frame` and holds at most `frames`
    /// frames. Decoding seeks coarsely to `start_frame - preroll_frames` (or
    /// decodes from the start of the file) and keeps source timestamps, then
    /// cuts at `start_frame` by timestamp. Seeking straight to the start would
    /// misplace windows that begin inside a codec's priming delay (an `-ss`
    /// inside AAC's first 1,024 samples starts output at sample 1,024).
    ///
    /// # Errors
    ///
    /// Returns [`MediaError`] for invalid bounds, cancellation, timeout,
    /// decoder failure, or malformed output.
    pub fn decode_mix_audio_with_control(
        &self,
        request: MixAudioRequest<'_>,
        control: MediaProcessControl<'_>,
    ) -> Result<Vec<f32>, MediaError> {
        let invalid = || MediaError::InvalidAudioDecodeBounds {
            sample_rate: MIX_SAMPLE_RATE,
            max_samples: request.frames,
        };
        let maximum = request
            .frames
            .checked_mul(MIX_CHANNELS * 4)
            .filter(|bytes| *bytes > 0 && *bytes <= MAX_REFERENCE_AUDIO_BYTES)
            .ok_or_else(invalid)?;
        if request.frames == 0 || request.source_channels == 0 {
            return Err(invalid());
        }
        let seek_frame = request
            .start_frame
            .saturating_sub(u64::try_from(request.preroll_frames).map_err(|_| invalid())?);
        let mapping = if request.source_channels == 1 {
            "pan=stereo|c0=c0|c1=c0,"
        } else {
            ""
        };
        let filter = format!(
            "{mapping}aresample={MIX_SAMPLE_RATE},aformat=sample_fmts=flt:channel_layouts=stereo,atrim=start={},asetpts=PTS-STARTPTS,atrim=end_sample={}",
            frame_timestamp(request.start_frame),
            request.frames
        );
        let selection = format!("0:a:{}", request.audio_ordinal);
        let mut command = Command::new(&self.executable);
        command.args(["-v", "error"]);
        if seek_frame > 0 {
            command.args(["-ss", &frame_timestamp(seek_frame)]);
        }
        command
            .args(["-copyts", "-start_at_zero", "-i"])
            .arg(request.path)
            .args(["-map", &selection, "-af", &filter, "-f", "f32le", "pipe:1"]);
        let output = supervised_process::capture(&mut command, maximum, 65_536, control)?;
        if !output.status.success() {
            return Err(MediaError::Decoder {
                status: output.status.code().unwrap_or(-1),
                stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
            });
        }
        if output.stdout.len() > maximum || !output.stdout.len().is_multiple_of(MIX_CHANNELS * 4) {
            return Err(MediaError::InvalidAudioFrameLength {
                maximum,
                actual: output.stdout.len(),
            });
        }
        Ok(output
            .stdout
            .chunks_exact(4)
            .map(|bytes| {
                let mut sample = [0_u8; 4];
                sample.copy_from_slice(bytes);
                f32::from_le_bytes(sample)
            })
            .collect())
    }
}

#[cfg(test)]
mod tests {
    use super::frame_timestamp;

    #[test]
    fn frame_timestamps_are_exact_to_the_nanosecond() {
        assert_eq!(frame_timestamp(0), "0.000000000");
        assert_eq!(frame_timestamp(48_000), "1.000000000");
        assert_eq!(frame_timestamp(72_000), "1.500000000");
        // 1/48000 s = 20833.33 ns, rounded to the nearest nanosecond.
        assert_eq!(frame_timestamp(1), "0.000020833");
        assert_eq!(frame_timestamp(48_002), "1.000041667");
    }
}
