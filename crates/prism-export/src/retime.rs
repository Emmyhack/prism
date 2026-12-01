//! Clip speed in export: source spans, timeline spans and the picture
//! timestamp rescale. Picture uses the nearest source frame (the `fps`
//! filter after the rescale); audio keeps its pitch through the mix.

use super::ExportError;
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

#[cfg(test)]
mod tests {
    use super::{reset_pts, source_span, timeline_span};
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
}
