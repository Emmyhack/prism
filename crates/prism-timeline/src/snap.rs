//! Exact snapping to timeline targets.
//!
//! Snapping is presentation behaviour: a pointer position, converted once to
//! exact time, is pulled to the nearest target within a tolerance. Scripts
//! never snap; they pass exact times.

use super::{RationalTime, TimeError};

/// Returns the target nearest to `candidate` whose distance is at most
/// `tolerance`, or `None` when no target is that close.
///
/// Ties between equally near targets resolve to the earlier target, so the
/// result does not depend on target order. Targets may repeat.
///
/// # Errors
///
/// Returns [`TimeError::InvalidSnapGrid`] for a negative tolerance, or
/// [`TimeError::Overflow`] when a distance is not representable.
pub fn snap_to_nearest(
    candidate: RationalTime,
    targets: &[RationalTime],
    tolerance: RationalTime,
) -> Result<Option<RationalTime>, TimeError> {
    if tolerance.is_negative() {
        return Err(TimeError::InvalidSnapGrid);
    }
    let mut best: Option<(RationalTime, RationalTime)> = None;
    for &target in targets {
        let distance = if target >= candidate {
            target.checked_sub(candidate)?
        } else {
            candidate.checked_sub(target)?
        };
        if distance > tolerance {
            continue;
        }
        let better = best.is_none_or(|(best_distance, best_target)| {
            distance < best_distance || (distance == best_distance && target < best_target)
        });
        if better {
            best = Some((distance, target));
        }
    }
    Ok(best.map(|(_, target)| target))
}

#[cfg(test)]
mod tests {
    use super::{RationalTime, TimeError, snap_to_nearest};

    fn t(value: i64, timescale: u32) -> Result<RationalTime, TimeError> {
        RationalTime::new(value, timescale)
    }

    #[test]
    fn snaps_to_nearest_target_within_inclusive_tolerance() -> Result<(), TimeError> {
        let targets = [t(0, 1)?, t(2, 1)?, t(5, 1)?];
        let tolerance = t(1, 4)?;
        assert_eq!(
            snap_to_nearest(t(9, 4)?, &targets, tolerance)?,
            Some(t(2, 1)?)
        );
        assert_eq!(
            snap_to_nearest(t(19, 10)?, &targets, tolerance)?,
            Some(t(2, 1)?)
        );
        assert_eq!(snap_to_nearest(t(3, 1)?, &targets, tolerance)?, None);
        assert_eq!(
            snap_to_nearest(t(5, 1)?, &targets, RationalTime::ZERO)?,
            Some(t(5, 1)?)
        );
        assert_eq!(snap_to_nearest(t(1, 1)?, &[], tolerance)?, None);
        Ok(())
    }

    #[test]
    fn ties_resolve_to_the_earlier_target_regardless_of_order() -> Result<(), TimeError> {
        let tolerance = t(1, 1)?;
        let candidate = t(3, 2)?;
        assert_eq!(
            snap_to_nearest(candidate, &[t(2, 1)?, t(1, 1)?], tolerance)?,
            Some(t(1, 1)?)
        );
        assert_eq!(
            snap_to_nearest(candidate, &[t(1, 1)?, t(2, 1)?], tolerance)?,
            Some(t(1, 1)?)
        );
        Ok(())
    }

    #[test]
    fn rejects_negative_tolerance() -> Result<(), TimeError> {
        assert_eq!(
            snap_to_nearest(t(1, 1)?, &[t(1, 1)?], t(-1, 30)?),
            Err(TimeError::InvalidSnapGrid)
        );
        Ok(())
    }
}
