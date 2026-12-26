//! Clip speed in export: source spans, timeline spans and the picture
//! timestamp rescale. Picture uses the nearest source frame (the `fps`
//! filter after the rescale), or frames blended or drawn along the motion
//! when the clip asks for it (#565); audio keeps its pitch through the mix.

use super::ExportError;
use prism_project::FrameSampling;
use prism_timeline::RationalTime;

const NORMAL: RationalTime = RationalTime::from_integer(1);

/// Source time played by `timeline` time at `speed`.
pub(super) fn source_span(
    timeline: RationalTime,
    speed: RationalTime,
) -> Result<RationalTime, ExportError> {
    if speed == NORMAL {
        return Ok(timeline);
    }
    Ok(timeline.checked_mul_ratio(speed, NORMAL)?)
}

/// Timeline time taken by `source` time at `speed`.
pub(super) fn timeline_span(
    source: RationalTime,
    speed: RationalTime,
) -> Result<RationalTime, ExportError> {
    if speed == NORMAL {
        return Ok(source);
    }
    Ok(source.checked_mul_ratio(NORMAL, speed)?)
}

/// Restarts picture timestamps at zero and stretches them by `1 / speed`.
pub(super) fn reset_pts(speed: RationalTime) -> String {
    if speed == NORMAL {
        "setpts=PTS-STARTPTS".to_owned()
    } else {
        format!(
            "setpts=(PTS-STARTPTS)*{}/{}",
            speed.timescale(),
            speed.value()
        )
    }
}

/// The read of a smoothly sampled clip starts at most a tenth of a second
/// of source before its first frame: enough source frames for
/// `minterpolate` to see the motion into that frame.
const PREROLL_PER_SECOND: i64 = 10;

/// The `minterpolate` mode that makes a clip's frames as `sampling` asks,
/// or `None` for the nearest frame (the `fps` filter). Playback uses the
/// same modes as export.
#[must_use]
pub fn frame_sampling_mode(sampling: FrameSampling) -> Option<&'static str> {
    match sampling {
        FrameSampling::Nearest => None,
        FrameSampling::Blend => Some("mi_mode=blend"),
        FrameSampling::OpticalFlow => Some("mi_mode=mci:mc_mode=aobmc:vsbmc=1"),
    }
}

/// How many frames of a smoothly sampled read, stepping through the source
/// at `rate`, are made before the one at source time `start` and dropped,
/// so that one is drawn from the source frames on both sides of it: a
/// tenth of a second of source at most, never before the media starts.
///
/// # Errors
///
/// When the arithmetic overflows.
pub fn frame_sampling_preroll(
    rate: RationalTime,
    start: RationalTime,
) -> Result<i64, prism_timeline::TimeError> {
    let wanted = rate.checked_mul_ratio(NORMAL, RationalTime::from_integer(PREROLL_PER_SECOND))?;
    let timescale = i64::from(wanted.timescale());
    let wanted =
        wanted.value().div_euclid(timescale) + i64::from(wanted.value().rem_euclid(timescale) != 0);
    let available = start.checked_mul_ratio(rate, NORMAL)?;
    let available = available
        .value()
        .div_euclid(i64::from(available.timescale()));
    Ok(wanted.min(available).max(0))
}

/// How a clip's picture is read and retimed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Retimed {
    /// Source time the read starts before the clip's first frame.
    pub(super) preroll: RationalTime,
    /// Source time read after the clip's last frame, so its last frames
    /// are drawn from the motion after it where the media goes on.
    pub(super) tail: RationalTime,
    /// Filters from the decoded source to frames at the sequence rate,
    /// starting at the clip's first frame.
    pub(super) filter: String,
}

/// Reads a clip at `speed` into frames at `frame_rate` (`rate` is that
/// rate as the graph writes it), sampled as `sampling` asks.
///
/// Nearest, or any clip at 100%, is today's nearest frame. Frame Blend and
/// Optical Flow run `minterpolate` (LGPL, and unlike `framerate` it keeps
/// alpha). Its frames depend on the source frames around them, so the read
/// starts a whole number of output frames early (at most a tenth of a
/// second of source, never before the media) and those frames are trimmed:
/// a clip read in pieces, as keyframed clips are, then matches one read
/// whole. `minterpolate` stops at the last source frame where the nearest
/// frame lasts its whole length, so the last frame is repeated, and the
/// result is trimmed to `length`, the timeline time the frames fill.
pub(super) fn retimed(
    (sampling, speed): (FrameSampling, RationalTime),
    (frame_rate, rate): (RationalTime, &str),
    source_start: RationalTime,
    length: RationalTime,
) -> Result<Retimed, ExportError> {
    let mode = if speed == NORMAL {
        None
    } else {
        frame_sampling_mode(sampling)
    };
    let Some(mode) = mode else {
        return Ok(Retimed {
            preroll: RationalTime::ZERO,
            tail: RationalTime::ZERO,
            filter: format!("{},fps={rate}:round=near", reset_pts(speed)),
        });
    };
    // Output frames step through the source at the frame rate over speed.
    let early = frame_sampling_preroll(frame_rate.checked_mul_ratio(NORMAL, speed)?, source_start)?;
    let skipped = RationalTime::from_integer(early).checked_mul_ratio(NORMAL, frame_rate)?;
    Ok(Retimed {
        preroll: source_span(skipped, speed)?,
        tail: NORMAL,
        filter: format!(
            "setpts=PTS*{}/{},minterpolate=fps={rate}:{mode},tpad=stop_mode=clone:stop_duration={},trim=start={},setpts=PTS-STARTPTS,{},setpts=PTS-STARTPTS",
            speed.timescale(),
            speed.value(),
            // One second of source covers the last source frame's length.
            super::format_timestamp(timeline_span(NORMAL, speed)?)?,
            super::format_timestamp(skipped)?,
            super::trim_to(length, frame_rate)?,
        ),
    })
}

#[cfg(test)]
mod tests {
    use super::{FrameSampling, Retimed, reset_pts, retimed, source_span, timeline_span};
    use prism_timeline::RationalTime;

    #[test]
    fn spans_and_timestamps_follow_speed() -> Result<(), Box<dyn std::error::Error>> {
        let half = RationalTime::new(1, 2)?;
        assert_eq!(
            source_span(RationalTime::from_integer(4), half)?,
            RationalTime::from_integer(2)
        );
        assert_eq!(
            timeline_span(RationalTime::from_integer(2), half)?,
            RationalTime::from_integer(4)
        );
        assert_eq!(
            reset_pts(RationalTime::from_integer(1)),
            "setpts=PTS-STARTPTS"
        );
        assert_eq!(
            reset_pts(RationalTime::from_integer(2)),
            "setpts=(PTS-STARTPTS)*1/2"
        );
        assert_eq!(reset_pts(half), "setpts=(PTS-STARTPTS)*2/1");
        Ok(())
    }

    #[test]
    fn smooth_sampling_reads_early_and_trims_to_the_clip() -> Result<(), Box<dyn std::error::Error>>
    {
        let quarter = RationalTime::new(1, 4)?;
        let thirty = RationalTime::from_integer(30);
        let two = RationalTime::from_integer(2);
        // Nearest, or any clip at 100%, keeps today's filter.
        for (sampling, speed) in [
            (FrameSampling::Nearest, quarter),
            (FrameSampling::OpticalFlow, RationalTime::from_integer(1)),
        ] {
            assert_eq!(
                retimed((sampling, speed), (thirty, "30/1"), two, two)?,
                Retimed {
                    preroll: RationalTime::ZERO,
                    tail: RationalTime::ZERO,
                    filter: format!("{},fps=30/1:round=near", reset_pts(speed)),
                }
            );
        }
        // A tenth of a second of source at a quarter speed is 12 frames at
        // 30 fps: the read starts 12 frames (a tenth of a second) early.
        let blend = retimed((FrameSampling::Blend, quarter), (thirty, "30/1"), two, two)?;
        assert_eq!(blend.preroll, RationalTime::new(1, 10)?);
        assert_eq!(
            blend.filter,
            "setpts=PTS*4/1,minterpolate=fps=30/1:mi_mode=blend,\
             tpad=stop_mode=clone:stop_duration=4.000000000,\
             trim=start=0.400000000,setpts=PTS-STARTPTS,trim=duration=2.000000000,\
             setpts=PTS-STARTPTS"
        );
        // Never before the media: 0.05 s in, 6 frames are there.
        let flow = retimed(
            (FrameSampling::OpticalFlow, quarter),
            (thirty, "30/1"),
            RationalTime::new(1, 20)?,
            two,
        )?;
        assert_eq!(flow.preroll, RationalTime::new(1, 20)?);
        assert!(
            flow.filter.contains("mi_mode=mci") && flow.filter.contains("trim=start=0.200000000,")
        );
        // At the media's start there is nothing to read early.
        let first = retimed(
            (FrameSampling::OpticalFlow, quarter),
            (thirty, "30/1"),
            RationalTime::ZERO,
            two,
        )?;
        assert_eq!(first.preroll, RationalTime::ZERO);
        Ok(())
    }
}
