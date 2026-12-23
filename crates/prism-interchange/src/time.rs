//! Exact Prism times to and from the frame counts and floating-point rates
//! interchange formats write.

use crate::InterchangeError;
use prism_timeline::RationalTime;

/// Frames per second as a float.
#[allow(clippy::cast_precision_loss)]
pub(crate) fn rate_f64(rate: RationalTime) -> f64 {
    rate.value() as f64 / f64::from(rate.timescale())
}

/// `time` as a count of frames at `rate`, as OTIO writes it.
#[allow(clippy::cast_precision_loss)]
pub(crate) fn to_frames(time: RationalTime, rate: RationalTime) -> f64 {
    // Exact when the time is on a frame: (v / t) * (r / s).
    (time.value() as f64 * rate.value() as f64)
        / (f64::from(time.timescale()) * f64::from(rate.timescale()))
}

/// The exact rate a written rate stands for: the NTSC rates (24000/1001
/// and the like), whole rates, or thousandths.
///
/// # Errors
///
/// Returns [`InterchangeError::Malformed`] for a rate that is not finite or
/// not between 0 and a million (audio times count samples).
pub(crate) fn exact_rate(
    rate: f64,
    format: &'static str,
) -> Result<RationalTime, InterchangeError> {
    if !rate.is_finite() || rate <= 0.0 || rate > 1_000_000.0 {
        return Err(InterchangeError::Malformed {
            format,
            reason: format!("a frame rate of {rate}"),
        });
    }
    for base in [24_i64, 30, 48, 60, 120, 240] {
        #[allow(clippy::cast_precision_loss)]
        let ntsc = (base * 1000) as f64 / 1001.0;
        if (rate - ntsc).abs() < 1e-3 {
            return Ok(RationalTime::new(base * 1000, 1001)?);
        }
    }
    #[allow(clippy::cast_possible_truncation)]
    let whole = rate.round() as i64;
    #[allow(clippy::cast_precision_loss)]
    if (rate - whole as f64).abs() < 1e-6 {
        return Ok(RationalTime::new(whole, 1)?);
    }
    #[allow(clippy::cast_possible_truncation)]
    Ok(RationalTime::new((rate * 1000.0).round() as i64, 1000)?)
}

/// The exact time of `value` frames at `rate`: exact on whole frames,
/// otherwise to the microsecond.
///
/// # Errors
///
/// Returns [`InterchangeError`] for a value that is not finite or a time
/// out of range.
pub(crate) fn from_frames(
    value: f64,
    rate: RationalTime,
    format: &'static str,
) -> Result<RationalTime, InterchangeError> {
    if !value.is_finite() || value.abs() > 1e12 {
        return Err(InterchangeError::Malformed {
            format,
            reason: format!("a time of {value} frames"),
        });
    }
    let frames = value.round();
    let timescale = u32::try_from(rate.value())
        .map_err(|_| InterchangeError::Time(format!("a frame rate of {}", rate_f64(rate))))?;
    if (value - frames).abs() < 1e-6 {
        #[allow(clippy::cast_possible_truncation)]
        let frames = frames as i64;
        return Ok(RationalTime::new(
            frames
                .checked_mul(i64::from(rate.timescale()))
                .ok_or_else(|| InterchangeError::Time(format!("{value} frames")))?,
            timescale,
        )?);
    }
    let seconds = value / rate_f64(rate);
    #[allow(clippy::cast_possible_truncation)]
    Ok(RationalTime::new(
        (seconds * 1e6).round() as i64,
        1_000_000,
    )?)
}

/// A speed as a float.
pub(crate) fn speed_f64(speed: RationalTime) -> f64 {
    rate_f64(speed)
}

/// The exact speed a written factor stands for, to the thousandth.
///
/// # Errors
///
/// Returns [`InterchangeError::Malformed`] for a factor that is not finite.
pub(crate) fn exact_speed(
    speed: f64,
    format: &'static str,
) -> Result<RationalTime, InterchangeError> {
    if !speed.is_finite() || speed.abs() > 1e6 {
        return Err(InterchangeError::Malformed {
            format,
            reason: format!("a speed of {speed}"),
        });
    }
    #[allow(clippy::cast_possible_truncation)]
    Ok(RationalTime::new((speed * 1000.0).round() as i64, 1000)?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rates_and_times_come_back_exact() -> Result<(), Box<dyn std::error::Error>> {
        let ntsc = exact_rate(29.970_029_97, "OTIO")?;
        assert_eq!(ntsc, RationalTime::new(30_000, 1001)?);
        assert_eq!(exact_rate(25.0, "OTIO")?, RationalTime::new(25, 1)?);
        assert_eq!(
            exact_rate(23.976, "OTIO")?,
            RationalTime::new(24_000, 1001)?
        );
        assert!(exact_rate(0.0, "OTIO").is_err());
        // 90 frames at 29.97 is 3.003 seconds exactly, both ways.
        let time = RationalTime::new(3003, 1000)?;
        let frames = to_frames(time, ntsc);
        assert!((frames - 90.0).abs() < 1e-9);
        assert_eq!(from_frames(frames, ntsc, "OTIO")?, time);
        // Between frames, to the microsecond.
        assert_eq!(
            from_frames(12.5, RationalTime::new(25, 1)?, "OTIO")?,
            RationalTime::new(1, 2)?
        );
        assert_eq!(exact_speed(2.0, "OTIO")?, RationalTime::from_integer(2));
        assert!(from_frames(f64::NAN, ntsc, "OTIO").is_err());
        Ok(())
    }
}
