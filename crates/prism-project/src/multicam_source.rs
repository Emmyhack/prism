//! Multicam (`docs/QUESTIONS.md`, "Multicam (#508)"): a multicam source
//! is 2 to 9 angles, each a media file with a delay that lines it up with
//! the others. A multicam clip is an ordinary clip of one angle's file that
//! also records its source and angle, so switching angle repoints it to
//! another angle's file at the matching time and every renderer and edit
//! works unchanged.

use crate::{Project, ProjectValidationError};
use prism_core::{ClipId, MediaAssetId, MulticamId};
use prism_timeline::RationalTime;
use std::collections::BTreeSet;

/// The most angles a multicam source holds (a 3 × 3 grid).
pub const MAX_ANGLES: usize = 9;

/// One angle: a media file and how late its recording starts.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct MulticamAngle {
    /// The angle's media.
    pub media_id: MediaAssetId,
    /// How far into the source's shared time this file starts: at shared
    /// time `t` the file shows its own time `t - delay`. Never negative;
    /// the angle that starts first has none.
    pub delay: RationalTime,
}

/// A multicam source.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct MulticamSource {
    /// Stable identifier.
    pub id: MulticamId,
    /// What the Project panel shows.
    pub name: String,
    /// The angles, in order: angle 1 first.
    pub angles: Vec<MulticamAngle>,
    /// The angle whose sound plays throughout, or `None` for the sound to
    /// follow the picture's angle.
    pub sound_angle: Option<usize>,
}

impl MulticamSource {
    /// Whether the source is well formed: 2 to 9 distinct angles with
    /// delays of zero or more, and a sound angle among them.
    #[must_use]
    pub fn is_valid(&self) -> bool {
        let distinct: BTreeSet<MediaAssetId> =
            self.angles.iter().map(|angle| angle.media_id).collect();
        (2..=MAX_ANGLES).contains(&self.angles.len())
            && distinct.len() == self.angles.len()
            && self
                .angles
                .iter()
                .all(|angle| angle.delay.is_non_negative())
            && self
                .sound_angle
                .is_none_or(|angle| angle < self.angles.len())
            && !self.name.trim().is_empty()
    }

    /// The source time in angle `to` that shows the moment at `time` of
    /// angle `from`; `None` before `to`'s recording starts or for an angle
    /// it does not have.
    #[must_use]
    pub fn matching_time(
        &self,
        from: usize,
        to: usize,
        time: RationalTime,
    ) -> Option<RationalTime> {
        let (from, to) = (self.angles.get(from)?, self.angles.get(to)?);
        time.checked_add(from.delay)
            .ok()?
            .checked_sub(to.delay)
            .ok()
            .filter(|time| time.is_non_negative())
    }

    /// The angle playing `media_id`, if one does.
    #[must_use]
    pub fn angle_of(&self, media_id: MediaAssetId) -> Option<usize> {
        self.angles
            .iter()
            .position(|angle| angle.media_id == media_id)
    }
}

/// Which multicam source and angle a clip plays.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ClipAngle {
    /// The multicam source.
    pub source: MulticamId,
    /// The angle, from 0.
    pub angle: usize,
}

impl Project {
    /// Every multicam source.
    pub fn multicam_sources(&self) -> impl Iterator<Item = &MulticamSource> {
        self.multicam_sources.values()
    }

    /// A multicam source by ID.
    #[must_use]
    pub fn multicam_source(&self, id: MulticamId) -> Option<&MulticamSource> {
        self.multicam_sources.get(&id)
    }

    /// Adds or replaces a multicam source. Commands validate first.
    pub fn set_multicam_source(&mut self, source: MulticamSource) {
        self.multicam_sources.insert(source.id, source);
    }

    /// Removes a multicam source. Commands refuse one still in use.
    pub fn remove_multicam_source(&mut self, id: MulticamId) -> Option<MulticamSource> {
        self.multicam_sources.remove(&id)
    }

    /// The source and angle a clip plays, if it is a multicam clip.
    #[must_use]
    pub fn clip_angle(&self, clip_id: ClipId) -> Option<ClipAngle> {
        self.clip_angles.get(&clip_id).copied()
    }

    /// Every multicam clip's source and angle.
    #[must_use]
    pub const fn clip_angles(&self) -> &std::collections::BTreeMap<ClipId, ClipAngle> {
        &self.clip_angles
    }

    /// Makes a clip a multicam clip at `angle`, or an ordinary one with
    /// `None`. Commands validate first.
    pub fn set_clip_angle(&mut self, clip_id: ClipId, angle: Option<ClipAngle>) {
        match angle {
            Some(angle) => self.clip_angles.insert(clip_id, angle),
            None => self.clip_angles.remove(&clip_id),
        };
    }

    /// Gives `to` the source and angle of `from`, as when a clip is split
    /// or copied.
    pub fn copy_clip_angle(&mut self, from: ClipId, to: ClipId) {
        let angle = self.clip_angle(from);
        self.set_clip_angle(to, angle);
    }

    /// Forgets the angles of clips no sequence holds any more.
    pub fn retain_live_clip_angles(&mut self) {
        let live: BTreeSet<ClipId> = self
            .sequences
            .values()
            .flat_map(|sequence| &sequence.tracks)
            .flat_map(|track| &track.clips)
            .map(|clip| clip.id)
            .collect();
        self.clip_angles.retain(|clip_id, _| live.contains(clip_id));
    }

    /// Every multicam source is well formed with its media present, and
    /// every multicam clip plays its angle's file (its sound angle's, for
    /// sound that does not follow the picture).
    pub(crate) fn validate_multicam(&self) -> Result<(), ProjectValidationError> {
        for source in self.multicam_sources.values() {
            if !source.is_valid() {
                return Err(ProjectValidationError::InvalidMulticam(
                    "a source needs 2 to 9 different angles",
                ));
            }
            if source.angles.iter().any(|angle| {
                self.media
                    .get(&angle.media_id)
                    .is_none_or(|media| media.is_nested_sequence() || media.is_adjustment_layer())
            }) {
                return Err(ProjectValidationError::InvalidMulticam(
                    "every angle must be a media file in the project",
                ));
            }
        }
        for sequence in self.sequences.values() {
            for track in &sequence.tracks {
                for clip in &track.clips {
                    let Some(angle) = self.clip_angles.get(&clip.id) else {
                        continue;
                    };
                    let plays = self
                        .multicam_sources
                        .get(&angle.source)
                        .and_then(|source| source.angles.get(angle.angle))
                        .map(|played| played.media_id);
                    if plays != Some(clip.media_id) {
                        return Err(ProjectValidationError::InvalidMulticam(
                            "a multicam clip must play its angle's file",
                        ));
                    }
                }
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn source(delays: &[i64]) -> MulticamSource {
        MulticamSource {
            id: MulticamId::new(),
            name: "Interview".to_owned(),
            angles: delays
                .iter()
                .map(|delay| MulticamAngle {
                    media_id: MediaAssetId::new(),
                    delay: RationalTime::from_integer(*delay),
                })
                .collect(),
            sound_angle: None,
        }
    }

    #[test]
    fn angles_line_up_by_their_delays() {
        let multicam = source(&[0, 3]);
        assert!(multicam.is_valid());
        // Five seconds into angle 1 is two seconds into angle 2, which
        // started three seconds later; and back.
        assert_eq!(
            multicam.matching_time(0, 1, RationalTime::from_integer(5)),
            Some(RationalTime::from_integer(2))
        );
        assert_eq!(
            multicam.matching_time(1, 0, RationalTime::from_integer(2)),
            Some(RationalTime::from_integer(5))
        );
        // Angle 2 has nothing before it started.
        assert_eq!(
            multicam.matching_time(0, 1, RationalTime::from_integer(1)),
            None
        );
        assert_eq!(multicam.matching_time(0, 2, RationalTime::ZERO), None);
        assert_eq!(multicam.angle_of(multicam.angles[1].media_id), Some(1));
    }

    #[test]
    fn malformed_sources_are_invalid() {
        assert!(!source(&[0]).is_valid());
        assert!(!source(&[0; 10]).is_valid());
        assert!(!source(&[0, -1]).is_valid());
        let mut twice = source(&[0, 1]);
        twice.angles[1].media_id = twice.angles[0].media_id;
        assert!(!twice.is_valid());
        let mut sound = source(&[0, 1]);
        sound.sound_angle = Some(2);
        assert!(!sound.is_valid());
        sound.sound_angle = Some(1);
        assert!(sound.is_valid());
        sound.name = " ".to_owned();
        assert!(!sound.is_valid());
    }
}
