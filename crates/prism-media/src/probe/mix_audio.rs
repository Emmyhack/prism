//! Mix-format audio decoding (Task 8): 48 kHz interleaved stereo `f32`.
//!
//! Every audio source is decoded to this one format before mixing, so
//! playback and export read identical samples. Mono sources feed both
//! channels at full level; other layouts use `FFmpeg`'s stereo downmix.

use prism_timeline::RationalTime;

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
    /// Playback speed, kept in pitch with `atempo`. At any speed other than
    /// 1, `start_frame`, `frames` and `preroll_frames` count frames of the
    /// re-timed stream, whose frame `n` plays source frame `n * speed`.
    pub speed: RationalTime,
    /// Whether a re-timed stream keeps its pitch (`atempo`) or lets it
    /// follow the speed like tape (#572). Ignored at normal speed.
    pub maintain_pitch: bool,
}

/// The `atempo` chain that plays audio at `speed` with its pitch kept, or
/// an empty string at normal speed. Each stage stays within 0.5 to 2, which
/// every `FFmpeg` build accepts, so 1/10 becomes `0.5,0.5,0.5,0.8`.
#[must_use]
pub fn atempo_filter(speed: RationalTime) -> String {
    if speed == RationalTime::from_integer(1) || !speed.is_positive() {
        return String::new();
    }
    let mut remaining = speed.as_seconds_f64();
    let mut stages = Vec::new();
    while remaining > 2.0 {
        stages.push(2.0);
        remaining /= 2.0;
    }
    while remaining < 0.5 {
        stages.push(0.5);
        remaining /= 0.5;
    }
    stages.push(remaining);
    stages
        .iter()
        .map(|stage| format!("atempo={stage:.9}"))
        .collect::<Vec<_>>()
        .join(",")
}

/// The chain that plays mix-format audio at `speed`: with its pitch kept
/// ([`atempo_filter`]), or with its pitch following the speed like tape.
/// Empty at normal speed.
///
/// Tape relabels the samples at `MIX_SAMPLE_RATE × speed` and resamples
/// back. `asetrate` takes whole rates only, so it uses the nearest one and
/// a pitch-kept `atempo` finishes the remainder (under 0.01% from 10% speed
/// up), which keeps the length exact.
#[must_use]
pub fn retime_audio_filter(speed: RationalTime, maintain_pitch: bool) -> String {
    if maintain_pitch || speed == RationalTime::from_integer(1) || !speed.is_positive() {
        return atempo_filter(speed);
    }
    let wanted = f64::from(MIX_SAMPLE_RATE) * speed.as_seconds_f64();
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let rate = (wanted.round() as u32).max(1);
    let remainder = wanted / f64::from(rate);
    let tape = format!("asetrate={rate},aresample={MIX_SAMPLE_RATE}");
    if (remainder - 1.0).abs() > 1e-12 {
        format!("{tape},atempo={remainder:.12}")
    } else {
        tape
    }
}

/// `frame * numerator / denominator`, rounded to the nearest frame.
fn scale_frame(frame: u64, numerator: u64, denominator: u64) -> u64 {
    let denominator = u128::from(denominator.max(1));
    let scaled = (u128::from(frame) * u128::from(numerator) + denominator / 2) / denominator;
    u64::try_from(scaled).unwrap_or(u64::MAX)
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
        let preroll = u64::try_from(request.preroll_frames).map_err(|_| invalid())?;
        let mapping = if request.source_channels == 1 {
            "pan=stereo|c0=c0|c1=c0,"
        } else {
            ""
        };
        let tempo = retime_audio_filter(request.speed, request.maintain_pitch);
        let (seek_frame, filter) = if tempo.is_empty() {
            let filter = format!(
                "{mapping}aresample={MIX_SAMPLE_RATE},aformat=sample_fmts=flt:channel_layouts=stereo,atrim=start={},asetpts=PTS-STARTPTS,atrim=end_sample={}",
                frame_timestamp(request.start_frame),
                request.frames
            );
            (request.start_frame.saturating_sub(preroll), filter)
        } else {
            // Stretch from the preroll point so the stretch is warm at the
            // window start, then cut the stretched preroll away.
            let numerator = request.speed.value().unsigned_abs();
            let denominator = u64::from(request.speed.timescale());
            let source_start = scale_frame(request.start_frame, numerator, denominator);
            let seek_frame =
                source_start.saturating_sub(scale_frame(preroll, numerator, denominator));
            let skip = scale_frame(source_start - seek_frame, denominator, numerator);
            let filter = format!(
                "{mapping}aresample={MIX_SAMPLE_RATE},aformat=sample_fmts=flt:channel_layouts=stereo,atrim=start={},asetpts=PTS-STARTPTS,{tempo},atrim=start_sample={skip},asetpts=PTS-STARTPTS,atrim=end_sample={}",
                frame_timestamp(seek_frame),
                request.frames
            );
            (seek_frame, filter)
        };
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
    use super::{atempo_filter, frame_timestamp, retime_audio_filter};
    use prism_timeline::RationalTime;

    #[test]
    fn tape_speed_relabels_the_rate_and_finishes_the_remainder()
    -> Result<(), Box<dyn std::error::Error>> {
        let speed = |value, scale| prism_timeline::RationalTime::new(value, scale);
        assert_eq!(
            retime_audio_filter(speed(1, 2)?, false),
            "asetrate=24000,aresample=48000"
        );
        assert_eq!(
            retime_audio_filter(speed(2, 1)?, false),
            "asetrate=96000,aresample=48000"
        );
        // 33.33% is 15,998.4 Hz: 15,998 and a pitch-kept remainder.
        assert_eq!(
            retime_audio_filter(speed(3333, 10_000)?, false),
            "asetrate=15998,aresample=48000,atempo=1.000025003125"
        );
        // Kept pitch, and normal speed, are as before.
        assert_eq!(
            retime_audio_filter(speed(1, 2)?, true),
            atempo_filter(speed(1, 2)?)
        );
        assert_eq!(retime_audio_filter(speed(1, 1)?, false), "");
        Ok(())
    }

    #[test]
    fn atempo_chains_keep_each_stage_between_half_and_double()
    -> Result<(), prism_timeline::TimeError> {
        assert_eq!(atempo_filter(RationalTime::from_integer(1)), "");
        assert_eq!(
            atempo_filter(RationalTime::from_integer(2)),
            "atempo=2.000000000"
        );
        assert_eq!(
            atempo_filter(RationalTime::from_integer(10)),
            "atempo=2.000000000,atempo=2.000000000,atempo=2.000000000,atempo=1.250000000"
        );
        assert_eq!(
            atempo_filter(RationalTime::new(1, 10)?),
            "atempo=0.500000000,atempo=0.500000000,atempo=0.500000000,atempo=0.800000000"
        );
        Ok(())
    }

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
