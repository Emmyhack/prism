//! Lining up multicam angles (`docs/QUESTIONS.md`, "Multicam (#508)"):
//! by the timecode each camera recorded, by an in point marked on the same
//! moment in every angle, or by sound.
//!
//! Each method finds when every file starts on a shared clock; the delays
//! are those starts measured from the earliest, so the first camera to
//! roll has none.

use crate::{FfmpegReferenceDecoder, MediaError, MediaMetadata, MediaProcessControl, StreamKind};
use prism_audio::{SyncError, find_offset};
use prism_timeline::{RationalTime, TimeError};
use std::path::Path;
use thiserror::Error;

/// Sound is compared at this rate.
const SYNC_RATE: u32 = 8_000;
/// How much of each file's sound is compared.
const SYNC_SECONDS: usize = 600;
/// The furthest apart two cameras' starts may be when synced by sound.
pub const MAX_SOUND_OFFSET_SECONDS: usize = 60;

/// Why angles could not be lined up. Angles are numbered from 1, as the
/// user sees them.
#[derive(Debug, Error)]
pub enum MulticamSyncError {
    /// A file has no timecode to sync by.
    #[error("Angle {0} has no timecode: sync by in points or sound instead")]
    NoTimecode(usize),
    /// A timecode could not be read.
    #[error("Angle {angle}'s timecode {timecode} is not hours:minutes:seconds:frames")]
    BadTimecode {
        /// The angle.
        angle: usize,
        /// What it holds.
        timecode: String,
    },
    /// A file's sound does not match the first angle's.
    #[error("Angle {angle}'s sound does not clearly match angle 1's within a minute: {reason}")]
    Sound {
        /// The angle.
        angle: usize,
        /// Why.
        reason: SyncError,
    },
    /// A file could not be read.
    #[error("Angle {angle} could not be read: {reason}")]
    Media {
        /// The angle.
        angle: usize,
        /// Why.
        reason: MediaError,
    },
    /// The in points do not match the angles.
    #[error("Give one in point for each angle")]
    InPoints,
    /// Times out of range.
    #[error("{0}")]
    Time(#[from] TimeError),
}

/// Delays that put files starting at `starts` on one clock: each start
/// less the earliest.
///
/// # Errors
///
/// [`TimeError`] when a difference cannot be represented.
pub fn delays_from_starts(starts: &[RationalTime]) -> Result<Vec<RationalTime>, TimeError> {
    let Some(first) = starts.iter().min().copied() else {
        return Ok(Vec::new());
    };
    starts
        .iter()
        .map(|start| start.checked_sub(first))
        .collect()
}

/// Delays from an in point marked on the same moment in every angle: the
/// angle whose in point is latest started first.
///
/// # Errors
///
/// [`MulticamSyncError`] when a time cannot be represented.
pub fn delays_from_in_points(
    in_points: &[RationalTime],
) -> Result<Vec<RationalTime>, MulticamSyncError> {
    let starts = in_points
        .iter()
        .map(|point| RationalTime::ZERO.checked_sub(*point))
        .collect::<Result<Vec<_>, _>>()?;
    Ok(delays_from_starts(&starts)?)
}

/// The time of day a timecode names, at `rate` frames a second. A `;` or
/// `.` before the frames marks drop-frame timecode, which skips frame
/// numbers 0 and 1 (0 to 3 at 59.94) each minute but every tenth.
#[must_use]
pub fn timecode_time(timecode: &str, rate: RationalTime) -> Option<RationalTime> {
    if !rate.is_positive() {
        return None;
    }
    let drop = timecode.contains(';') || timecode.contains('.');
    let fields: Vec<i64> = timecode
        .trim()
        .split([':', ';', '.'])
        .map(|field| field.parse().ok().filter(|value| *value >= 0))
        .collect::<Option<_>>()?;
    let [hours, minutes, seconds, frames] = fields[..] else {
        return None;
    };
    let base = (rate.value() + i64::from(rate.timescale()) - 1) / i64::from(rate.timescale());
    if minutes > 59 || seconds > 59 || frames >= base {
        return None;
    }
    let mut count = ((hours * 60 + minutes) * 60 + seconds) * base + frames;
    if drop {
        let dropped = match base {
            30 => 2,
            60 => 4,
            _ => return None,
        };
        let total_minutes = hours * 60 + minutes;
        count -= dropped * (total_minutes - total_minutes / 10);
    }
    // count frames last 1 / rate each.
    RationalTime::new(
        count.checked_mul(i64::from(rate.timescale()))?,
        u32::try_from(rate.value()).ok()?,
    )
    .ok()
}

/// Delays from the timecode each file's picture recorded.
///
/// # Errors
///
/// [`MulticamSyncError`] for a file with no picture timecode, or one that
/// cannot be read.
pub fn delays_from_timecode(
    files: &[MediaMetadata],
) -> Result<Vec<RationalTime>, MulticamSyncError> {
    let mut starts = Vec::with_capacity(files.len());
    for (index, metadata) in files.iter().enumerate() {
        let angle = index + 1;
        let video = metadata
            .streams
            .iter()
            .find_map(|stream| match &stream.kind {
                StreamKind::Video(video) => Some(video),
                _ => None,
            });
        let timecode = video
            .and_then(|video| video.timecode.clone())
            .or_else(|| metadata.tags.get("timecode").cloned())
            .ok_or(MulticamSyncError::NoTimecode(angle))?;
        let rate = video
            .and_then(|video| video.nominal_frame_rate.or(video.average_frame_rate))
            .ok_or(MulticamSyncError::NoTimecode(angle))?;
        starts.push(
            timecode_time(&timecode, rate)
                .ok_or(MulticamSyncError::BadTimecode { angle, timecode })?,
        );
    }
    Ok(delays_from_starts(&starts)?)
}

/// Delays from each file's sound, matched against the first file's within
/// a minute either way.
///
/// # Errors
///
/// [`MulticamSyncError`] for a file that cannot be decoded or whose sound
/// does not clearly match.
pub fn delays_from_sound(
    decoder: &FfmpegReferenceDecoder,
    files: &[&Path],
    control: MediaProcessControl<'_>,
) -> Result<Vec<RationalTime>, MulticamSyncError> {
    let decode = |index: usize, path: &Path| {
        decoder
            .decode_audio_mono_f32_with_control(
                path,
                0,
                SYNC_RATE,
                SYNC_SECONDS * SYNC_RATE as usize,
                MediaProcessControl {
                    timeout: control.timeout,
                    cancelled: control.cancelled,
                },
            )
            .map_err(|reason| MulticamSyncError::Media {
                angle: index + 1,
                reason,
            })
    };
    let Some(first) = files.first() else {
        return Ok(Vec::new());
    };
    let reference = decode(0, first)?;
    let mut starts = vec![RationalTime::ZERO];
    for (index, path) in files.iter().enumerate().skip(1) {
        let samples = decode(index, path)?;
        let found = find_offset(
            &reference,
            &samples,
            SYNC_RATE,
            MAX_SOUND_OFFSET_SECONDS * 1_000,
        )
        .map_err(|reason| MulticamSyncError::Sound {
            angle: index + 1,
            reason,
        })?;
        starts.push(RationalTime::new(found.offset_ms, 1_000)?);
    }
    Ok(delays_from_starts(&starts)?)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(value: i64, scale: u32) -> RationalTime {
        RationalTime::new(value, scale).unwrap_or(RationalTime::ZERO)
    }

    #[test]
    fn timecode_counts_frames_and_drops_them() {
        let pal = s(25, 1);
        assert_eq!(
            timecode_time("10:00:01:05", pal),
            Some(s(36_001 * 25 + 5, 25))
        );
        assert_eq!(timecode_time("00:00:00:25", pal), None, "no 25th frame");
        assert_eq!(timecode_time("00:00:61:00", pal), None);
        assert_eq!(timecode_time("1:2:3", pal), None);
        let ntsc = s(30_000, 1_001);
        // Non-drop counts 30 a second; each frame lasts 1001/30000 s.
        assert_eq!(
            timecode_time("00:01:00:00", ntsc),
            Some(s(1_800 * 1_001, 30_000))
        );
        // Drop-frame 00:01:00;02 is frame 1800: numbers 0 and 1 are skipped.
        assert_eq!(
            timecode_time("00:01:00;02", ntsc),
            Some(s(1_800 * 1_001, 30_000))
        );
        // Ten minutes drop 18 numbers, an hour 108: 01:00:00;00 is about an
        // hour of real time.
        assert_eq!(
            timecode_time("01:00:00;00", ntsc),
            Some(s((108_000 - 108) * 1_001, 30_000))
        );
        assert_eq!(
            timecode_time("00:00:00;00", pal),
            None,
            "no drop-frame at 25"
        );
    }

    #[test]
    fn delays_count_from_the_first_camera_to_roll() -> Result<(), MulticamSyncError> {
        assert_eq!(
            delays_from_starts(&[s(5, 1), s(3, 1), s(7, 2)])?,
            vec![s(2, 1), RationalTime::ZERO, s(1, 2)]
        );
        // A clap at 4 s in angle 1 and 1 s in angle 2: angle 2 rolled 3 s
        // later.
        assert_eq!(
            delays_from_in_points(&[s(4, 1), s(1, 1)])?,
            vec![RationalTime::ZERO, s(3, 1)]
        );
        Ok(())
    }
}
