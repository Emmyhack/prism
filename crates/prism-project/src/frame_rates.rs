//! Interpret Footage: frame rate (`docs/QUESTIONS.md`, "Interpret
//! Footage: frame rate (#668)"). A source can be read as if it ran at an
//! assumed rate instead of the rate the file states, as for slow motion
//! from high-frame-rate footage. Source time is then interpreted time:
//! frame `i` sits at `i / assumed`, which is file time `i / native`.
//! Sources read at their own rate are not stored.

use super::{Project, ProjectError, ProjectValidationError};
use prism_core::MediaAssetId;
use prism_timeline::{RationalTime, TimeError};
use std::collections::BTreeMap;

/// The lowest and highest rate, in frames per second, a source can be read
/// at or state.
const RATES: std::ops::RangeInclusive<i64> = 1..=240;

/// A source's frame rate set by hand: the rate it is read at, and the rate
/// its file states.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash)]
pub struct MediaFrameRate {
    assumed: RationalTime,
    native: RationalTime,
}

impl MediaFrameRate {
    /// Reads a source stating `native` frames a second at `assumed`; `None`
    /// unless both are from 1 to 240.
    #[must_use]
    pub fn new(assumed: RationalTime, native: RationalTime) -> Option<Self> {
        let valid = |rate: RationalTime| {
            rate >= RationalTime::from_integer(*RATES.start())
                && rate <= RationalTime::from_integer(*RATES.end())
        };
        (valid(assumed) && valid(native)).then_some(Self { assumed, native })
    }

    /// The rate the source is read at.
    #[must_use]
    pub const fn assumed(self) -> RationalTime {
        self.assumed
    }

    /// The rate the file states.
    #[must_use]
    pub const fn native(self) -> RationalTime {
        self.native
    }

    /// The file time that source time `time` reads: `time × assumed /
    /// native`.
    ///
    /// # Errors
    ///
    /// When the result cannot be represented.
    pub fn file_time(self, time: RationalTime) -> Result<RationalTime, TimeError> {
        time.checked_mul_ratio(self.assumed, self.native)
    }

    /// The source time at which file time `time` is read.
    ///
    /// # Errors
    ///
    /// When the result cannot be represented.
    pub fn source_time(self, time: RationalTime) -> Result<RationalTime, TimeError> {
        time.checked_mul_ratio(self.native, self.assumed)
    }
}

/// The file time source time `time` reads under `rate`, or `time` itself
/// for a source read at its own rate.
fn to_file(rate: Option<MediaFrameRate>, time: RationalTime) -> Result<RationalTime, TimeError> {
    rate.map_or(Ok(time), |rate| rate.file_time(time))
}

/// The source time file time `time` is read at under `rate`.
fn from_file(rate: Option<MediaFrameRate>, time: RationalTime) -> Result<RationalTime, TimeError> {
    rate.map_or(Ok(time), |rate| rate.source_time(time))
}

impl Project {
    /// The frame rate set by hand for `media_id`, if any.
    #[must_use]
    pub fn media_frame_rate(&self, media_id: MediaAssetId) -> Option<MediaFrameRate> {
        self.media_frame_rates.get(&media_id).copied()
    }

    /// Every frame rate set by hand.
    #[must_use]
    pub const fn media_frame_rates(&self) -> &BTreeMap<MediaAssetId, MediaFrameRate> {
        &self.media_frame_rates
    }

    /// Reads `media_id` at `rate`, or at its own rate for `None`. Each
    /// clip of it keeps its first frame and its length on the timeline:
    /// its source start, frame hold and time-remap source times are moved
    /// so they read the same file time as before. Commands validate first.
    ///
    /// # Errors
    ///
    /// When a time cannot be represented; nothing changes then.
    pub fn reinterpret_media_frame_rate(
        &mut self,
        media_id: MediaAssetId,
        rate: Option<MediaFrameRate>,
    ) -> Result<(), TimeError> {
        let old = self.media_frame_rate(media_id);
        let rebase = |time| from_file(rate, to_file(old, time)?);
        let mut starts = Vec::new();
        let mut holds = Vec::new();
        let mut remaps = Vec::new();
        for clip in self
            .sequences
            .values()
            .flat_map(|sequence| &sequence.tracks)
            .flat_map(|track| &track.clips)
            .filter(|clip| clip.media_id == media_id)
        {
            starts.push((clip.id, rebase(clip.source_start)?));
            if let Some(hold) = self.clip_hold(clip.id) {
                holds.push((clip.id, rebase(hold)?));
            }
            if let Some(points) = self.clip_time_remap(clip.id) {
                let mut moved = points.to_vec();
                for point in &mut moved {
                    point.source_time = rebase(point.source_time)?;
                }
                remaps.push((clip.id, moved));
            }
        }
        for clip in self
            .sequences
            .values_mut()
            .flat_map(|sequence| &mut sequence.tracks)
            .flat_map(|track| &mut track.clips)
        {
            if let Some((_, start)) = starts.iter().find(|(id, _)| *id == clip.id) {
                clip.source_start = *start;
            }
        }
        for (clip_id, hold) in holds {
            self.set_clip_hold(clip_id, Some(hold));
        }
        for (clip_id, points) in remaps {
            self.set_clip_time_remap(clip_id, Some(points));
        }
        match rate {
            Some(rate) => self.media_frame_rates.insert(media_id, rate),
            None => self.media_frame_rates.remove(&media_id),
        };
        Ok(())
    }

    /// The file time that source time `time` of `media_id` reads: itself
    /// unless the source is read at an assumed rate.
    ///
    /// # Errors
    ///
    /// When the result cannot be represented.
    pub fn file_time(
        &self,
        media_id: MediaAssetId,
        time: RationalTime,
    ) -> Result<RationalTime, TimeError> {
        to_file(self.media_frame_rate(media_id), time)
    }

    /// The source time of `media_id` at which file time `time` is read:
    /// itself unless the source is read at an assumed rate. A file's
    /// length becomes the source's length this way.
    ///
    /// # Errors
    ///
    /// When the result cannot be represented.
    pub fn source_time_of_file(
        &self,
        media_id: MediaAssetId,
        time: RationalTime,
    ) -> Result<RationalTime, TimeError> {
        from_file(self.media_frame_rate(media_id), time)
    }

    /// The speed through its file of a clip of `media_id` playing at
    /// `speed` (#668): `speed × assumed / native`.
    #[must_use]
    pub fn file_speed(&self, media_id: MediaAssetId, speed: RationalTime) -> RationalTime {
        to_file(self.media_frame_rate(media_id), speed).unwrap_or(speed)
    }

    /// This project with every clip of a source read at an assumed rate
    /// scaled to file time: source times and speed multiplied by `assumed
    /// / native`, so it plays as speed and keeps its length on the
    /// timeline. `None` when no source is interpreted. Export and playback
    /// read clips through it.
    ///
    /// # Errors
    ///
    /// When a time cannot be represented.
    pub fn at_file_rates(&self) -> Result<Option<Self>, TimeError> {
        if self.media_frame_rates.is_empty() {
            return Ok(None);
        }
        let mut conformed = self.clone();
        for clip in conformed
            .sequences
            .values_mut()
            .flat_map(|sequence| &mut sequence.tracks)
            .flat_map(|track| &mut track.clips)
        {
            let Some(rate) = self.media_frame_rates.get(&clip.media_id).copied() else {
                continue;
            };
            clip.source_start = rate.file_time(clip.source_start)?;
            clip.source_duration = rate.file_time(clip.source_duration)?;
            clip.speed = rate.file_time(clip.speed)?;
            if let Some(hold) = self.clip_holds.get(&clip.id) {
                conformed.clip_holds.insert(clip.id, rate.file_time(*hold)?);
            }
            if let Some(points) = self.clip_time_remaps.get(&clip.id) {
                let mut scaled = points.clone();
                for point in &mut scaled {
                    point.source_time = rate.file_time(point.source_time)?;
                }
                conformed.clip_time_remaps.insert(clip.id, scaled);
            }
        }
        Ok(Some(conformed))
    }

    /// Frame rates set by hand refer only to media the project holds.
    pub(super) fn validate_media_frame_rates(&self) -> Result<(), ProjectError> {
        if self
            .media_frame_rates
            .keys()
            .any(|id| !self.media.contains_key(id))
        {
            return Err(ProjectValidationError::OrphanMediaFrameRate.into());
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::MediaFrameRate;
    use prism_timeline::RationalTime;

    #[test]
    fn interpreted_time_maps_to_file_time() -> Result<(), Box<dyn std::error::Error>> {
        let fps = RationalTime::from_integer;
        // 60 fps read at 24: two seconds of source are 0.8 s of file.
        let slow = MediaFrameRate::new(fps(24), fps(60)).ok_or("rate")?;
        assert_eq!(slow.file_time(fps(2))?, RationalTime::new(4, 5)?);
        assert_eq!(slow.source_time(RationalTime::new(4, 5)?)?, fps(2));
        assert!(MediaFrameRate::new(fps(0), fps(30)).is_none());
        assert!(MediaFrameRate::new(fps(24), fps(241)).is_none());
        Ok(())
    }
}
