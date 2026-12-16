//! Persisted audio mix controls (Task 8): track gain, pan and solo, clip
//! fades and sequence master gain.
//!
//! Controls live beside the timeline, keyed by the object they modify, like
//! keyframes and link groups. Neutral values are never stored, so projects
//! without audio edits are unchanged. Gains are linear amplitude factors.

use super::{Project, ProjectError, ProjectValidationError, TrackKind};
use prism_core::{ClipId, SequenceId, TrackId};
use prism_effects::KeyframeInterpolation;
use prism_timeline::RationalTime;
use std::collections::{BTreeMap, BTreeSet};

/// Largest accepted linear gain (about +12 dB).
pub const MAX_AUDIO_GAIN: f32 = 4.0;

/// Mix controls for one audio track.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TrackAudio {
    /// Linear gain from 0 to [`MAX_AUDIO_GAIN`].
    pub gain: f32,
    /// Stereo pan from -1 (left) to 1 (right).
    pub pan: f32,
    /// Whether the track is soloed.
    pub solo: bool,
    /// Stereo side-channel gain. Zero folds to mono, one is neutral.
    pub stereo_width: f32,
    /// Inverts both channels without exchanging them.
    pub invert_polarity: bool,
    /// Peak limiter ceiling in dBFS. None bypasses the limiter.
    pub limiter_db: Option<f32>,
    /// Whether the track carries speech that other tracks duck under.
    pub voice: bool,
    /// Turns this track down while a voice track is speaking. A voice track
    /// cannot duck.
    pub ducking: Option<Ducking>,
}

/// How far and how quickly a track ducks under voice tracks
/// (`docs/QUESTIONS.md`, "Auto-ducking").
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Ducking {
    /// Attenuation while speech plays, in dB.
    pub depth_db: f32,
    /// Voice level, in dBFS RMS over 10 ms, that counts as speech.
    pub threshold_db: f32,
    /// Time the level takes to fall before speech and to rise after it, in
    /// milliseconds.
    pub fade_ms: f32,
}

impl Ducking {
    /// Accepted depth range in dB.
    pub const DEPTH_DB: std::ops::RangeInclusive<f32> = 1.0..=40.0;
    /// Accepted threshold range in dBFS.
    pub const THRESHOLD_DB: std::ops::RangeInclusive<f32> = -70.0..=-10.0;
    /// Accepted fade range in milliseconds.
    pub const FADE_MS: std::ops::RangeInclusive<f32> = 10.0..=2_000.0;

    /// Returns whether every setting is in range.
    #[must_use]
    pub fn is_valid(self) -> bool {
        Self::DEPTH_DB.contains(&self.depth_db)
            && Self::THRESHOLD_DB.contains(&self.threshold_db)
            && Self::FADE_MS.contains(&self.fade_ms)
    }
}

impl Default for Ducking {
    fn default() -> Self {
        Self {
            depth_db: 12.0,
            threshold_db: -40.0,
            fade_ms: 250.0,
        }
    }
}

impl Default for TrackAudio {
    fn default() -> Self {
        Self {
            gain: 1.0,
            pan: 0.0,
            solo: false,
            stereo_width: 1.0,
            invert_polarity: false,
            limiter_db: None,
            voice: false,
            ducking: None,
        }
    }
}

impl TrackAudio {
    /// Returns whether the numeric controls are finite and in range.
    #[must_use]
    pub fn is_valid(self) -> bool {
        is_valid_gain(self.gain)
            && (-1.0..=1.0).contains(&self.pan)
            && (0.0..=2.0).contains(&self.stereo_width)
            && self.limiter_db.is_none_or(|db| (-40.0..=0.0).contains(&db))
            && self.ducking.is_none_or(Ducking::is_valid)
            && !(self.voice && self.ducking.is_some())
    }
}

/// Linear amplitude fades at a clip's start and end.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ClipFades {
    /// Fade-in length from the clip start.
    pub fade_in: RationalTime,
    /// Fade-out length ending at the clip end.
    pub fade_out: RationalTime,
}

impl Default for ClipFades {
    fn default() -> Self {
        Self {
            fade_in: RationalTime::ZERO,
            fade_out: RationalTime::ZERO,
        }
    }
}

impl ClipFades {
    /// Returns whether both fades are non-negative.
    #[must_use]
    pub fn is_valid(self) -> bool {
        self.fade_in.is_non_negative() && self.fade_out.is_non_negative()
    }

    /// Returns whether both fades fit inside a clip of `duration`.
    #[must_use]
    pub fn fits(self, duration: RationalTime) -> bool {
        self.is_valid()
            && self
                .fade_in
                .checked_add(self.fade_out)
                .is_ok_and(|total| total <= duration)
    }
}

/// Returns whether `gain` is a finite linear gain in the accepted range.
#[must_use]
pub fn is_valid_gain(gain: f32) -> bool {
    gain.is_finite() && (0.0..=MAX_AUDIO_GAIN).contains(&gain)
}

/// Most insert effects one audio track may carry.
pub const MAX_TRACK_AUDIO_EFFECTS: usize = 5;

/// Every stored audio control of a project.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ProjectAudio {
    /// Non-neutral track controls.
    pub tracks: BTreeMap<TrackId, TrackAudio>,
    /// Named submix buses. Bus zero is the implicit master bus.
    pub submixes: BTreeMap<u8, AudioSubmix>,
    /// Audio track routing; tracks absent from this map feed the master bus.
    pub track_submixes: BTreeMap<TrackId, u8>,
    /// Non-default fader automation modes.
    pub track_automation_modes: BTreeMap<TrackId, TrackAutomationMode>,
    /// Absolute-time fader automation points.
    pub track_gain_keyframes: BTreeMap<TrackId, Vec<TrackGainKeyframe>>,
    /// Each audio track's insert effects, in the order they apply
    /// (`docs/QUESTIONS.md`, "Track inserts"); tracks without are absent.
    pub track_effects: BTreeMap<TrackId, Vec<crate::AudioEffect>>,
    /// Non-zero clip fades.
    pub clip_fades: BTreeMap<ClipId, ClipFades>,
    /// Non-unity sequence master gains.
    pub master_gains: BTreeMap<SequenceId, f32>,
}

/// Track fader automation behavior while playback is running.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum TrackAutomationMode {
    /// Play saved automation and edit the static fader value.
    #[default]
    Read,
    /// Save fader changes with linear interpolation.
    Touch,
    /// Save fader changes as held values until another point is written.
    Latch,
    /// Save fader changes with linear interpolation.
    Write,
}

/// One absolute-time track gain automation point.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TrackGainKeyframe {
    /// Sequence time of this point.
    pub time: RationalTime,
    /// Linear gain from 0 to [`MAX_AUDIO_GAIN`].
    pub value: f32,
    /// Interpolation toward the next point.
    pub interpolation: KeyframeInterpolation,
}

/// Persisted controls for a named audio submix.
#[derive(Clone, Debug, PartialEq)]
pub struct AudioSubmix {
    /// User-visible bus name.
    pub name: String,
    /// Linear gain from 0 to [`MAX_AUDIO_GAIN`].
    pub gain: f32,
    /// Stereo pan from -1 (left) to 1 (right).
    pub pan: f32,
}

impl Default for AudioSubmix {
    fn default() -> Self {
        Self {
            name: "Submix".to_owned(),
            gain: 1.0,
            pan: 0.0,
        }
    }
}

impl AudioSubmix {
    /// Returns whether the bus name and controls are valid.
    #[must_use]
    pub fn is_valid(&self) -> bool {
        !self.name.trim().is_empty()
            && self.name.len() <= 80
            && is_valid_gain(self.gain)
            && (-1.0..=1.0).contains(&self.pan)
    }
}

impl Project {
    /// Every stored audio control, for persistence and inspection.
    #[must_use]
    pub const fn audio(&self) -> &ProjectAudio {
        &self.audio
    }

    /// Mix controls of one track; neutral when none are stored.
    #[must_use]
    pub fn track_audio(&self, track_id: TrackId) -> TrackAudio {
        self.audio
            .tracks
            .get(&track_id)
            .copied()
            .unwrap_or_default()
    }

    /// Replaces one track's mix controls. Commands validate before commit.
    pub fn set_track_audio(&mut self, track_id: TrackId, controls: TrackAudio) {
        if controls == TrackAudio::default() {
            self.audio.tracks.remove(&track_id);
        } else {
            self.audio.tracks.insert(track_id, controls);
        }
    }

    /// Creates or replaces one submix bus.
    pub fn set_audio_submix(&mut self, id: u8, bus: Option<AudioSubmix>) {
        if let Some(bus) = bus {
            self.audio.submixes.insert(id, bus);
        } else {
            self.audio.submixes.remove(&id);
            self.audio.track_submixes.retain(|_, routed| *routed != id);
        }
    }

    /// Routes an audio track to a submix, or to master when `None`.
    pub fn set_track_submix(&mut self, track_id: TrackId, submix: Option<u8>) {
        if let Some(submix) = submix {
            if self.audio.submixes.contains_key(&submix) {
                self.audio.track_submixes.insert(track_id, submix);
            }
        } else {
            self.audio.track_submixes.remove(&track_id);
        }
    }

    /// Submix assigned to `track_id`, if any.
    #[must_use]
    pub fn track_submix(&self, track_id: TrackId) -> Option<u8> {
        self.audio.track_submixes.get(&track_id).copied()
    }

    /// Automation mode of `track_id`, defaulting to Read.
    #[must_use]
    pub fn track_automation_mode(&self, track_id: TrackId) -> TrackAutomationMode {
        self.audio
            .track_automation_modes
            .get(&track_id)
            .copied()
            .unwrap_or_default()
    }

    /// Sets a track's automation mode, omitting the default value.
    pub fn set_track_automation_mode(&mut self, track_id: TrackId, mode: TrackAutomationMode) {
        if mode == TrackAutomationMode::Read {
            self.audio.track_automation_modes.remove(&track_id);
        } else {
            self.audio.track_automation_modes.insert(track_id, mode);
        }
    }

    /// Clears track-scoped audio settings when a track is deleted.
    pub fn clear_track_audio_state(&mut self, track_id: TrackId) {
        self.audio.tracks.remove(&track_id);
        self.audio.track_submixes.remove(&track_id);
        self.audio.track_automation_modes.remove(&track_id);
        self.audio.track_gain_keyframes.remove(&track_id);
        self.audio.track_effects.remove(&track_id);
    }

    /// An audio track's insert effects in the order they apply; empty when
    /// none.
    #[must_use]
    pub fn track_audio_effects(&self, track_id: TrackId) -> &[crate::AudioEffect] {
        self.audio
            .track_effects
            .get(&track_id)
            .map_or(&[], Vec::as_slice)
    }

    /// Replaces a track's insert effects; an empty list removes them.
    /// Commands validate first.
    pub fn set_track_audio_effects(&mut self, track_id: TrackId, effects: Vec<crate::AudioEffect>) {
        if effects.is_empty() {
            self.audio.track_effects.remove(&track_id);
        } else {
            self.audio.track_effects.insert(track_id, effects);
        }
    }

    /// Ordered gain automation points for one track.
    #[must_use]
    pub fn track_gain_keyframes(&self, track_id: TrackId) -> &[TrackGainKeyframe] {
        self.audio
            .track_gain_keyframes
            .get(&track_id)
            .map_or(&[], Vec::as_slice)
    }

    /// Replaces or inserts one track gain point at its exact time.
    pub fn set_track_gain_keyframe(&mut self, track_id: TrackId, keyframe: TrackGainKeyframe) {
        let points = self.audio.track_gain_keyframes.entry(track_id).or_default();
        if let Some(existing) = points.iter_mut().find(|point| point.time == keyframe.time) {
            *existing = keyframe;
        } else {
            points.push(keyframe);
            points.sort_by_key(|point| point.time);
        }
    }

    /// Replaces a track's gain points from `start` to `end`, both included,
    /// with `points`, which commands check lie in that range in time order.
    /// Points outside the range are kept.
    pub fn replace_track_gain_range(
        &mut self,
        track_id: TrackId,
        (start, end): (RationalTime, RationalTime),
        points: &[TrackGainKeyframe],
    ) {
        let mut kept: Vec<TrackGainKeyframe> = self
            .track_gain_keyframes(track_id)
            .iter()
            .copied()
            .filter(|point| point.time < start || point.time > end)
            .chain(points.iter().copied())
            .collect();
        kept.sort_by_key(|point| point.time);
        if kept.is_empty() {
            self.audio.track_gain_keyframes.remove(&track_id);
        } else {
            self.audio.track_gain_keyframes.insert(track_id, kept);
        }
    }

    /// Removes all recorded gain automation from one track.
    pub fn clear_track_gain_keyframes(&mut self, track_id: TrackId) {
        self.audio.track_gain_keyframes.remove(&track_id);
    }

    /// Fades of one clip; zero when none are stored.
    #[must_use]
    pub fn clip_fades(&self, clip_id: ClipId) -> ClipFades {
        self.audio
            .clip_fades
            .get(&clip_id)
            .copied()
            .unwrap_or_default()
    }

    /// Replaces one clip's fades. Commands validate before commit.
    pub fn set_clip_fades(&mut self, clip_id: ClipId, fades: ClipFades) {
        if fades == ClipFades::default() {
            self.audio.clip_fades.remove(&clip_id);
        } else {
            self.audio.clip_fades.insert(clip_id, fades);
        }
    }

    /// Moves a clip's fades onto the parts an edit leaves: the part keeping
    /// the original start keeps the fade-in, the part keeping the original
    /// end keeps the fade-out. A fade whose edge was cut away is dropped.
    pub fn partition_clip_fades(
        &mut self,
        original: ClipId,
        head: Option<ClipId>,
        tail: Option<ClipId>,
    ) {
        let fades = self.clip_fades(original);
        self.audio.clip_fades.remove(&original);
        if let Some(head) = head {
            self.set_clip_fades(
                head,
                ClipFades {
                    fade_out: RationalTime::ZERO,
                    ..fades
                },
            );
        }
        if let Some(tail) = tail {
            let tail_fades = ClipFades {
                fade_in: RationalTime::ZERO,
                ..fades
            };
            if head == Some(tail) {
                self.set_clip_fades(tail, fades);
            } else {
                self.set_clip_fades(tail, tail_fades);
            }
        }
    }

    /// Master gain of one sequence; unity when none is stored.
    #[must_use]
    pub fn master_gain(&self, sequence_id: SequenceId) -> f32 {
        self.audio
            .master_gains
            .get(&sequence_id)
            .copied()
            .unwrap_or(1.0)
    }

    /// Replaces one sequence's master gain. Commands validate before commit.
    pub fn set_master_gain(&mut self, sequence_id: SequenceId, gain: f32) {
        if (gain - 1.0).abs() <= f32::EPSILON {
            self.audio.master_gains.remove(&sequence_id);
        } else {
            self.audio.master_gains.insert(sequence_id, gain);
        }
    }

    /// Drops fades of clips no longer on any timeline. The command engine
    /// calls this before validating each transaction.
    pub fn retain_live_clip_audio(&mut self) {
        let live: BTreeSet<ClipId> = self
            .sequences
            .values()
            .flat_map(|sequence| &sequence.tracks)
            .flat_map(|track| &track.clips)
            .map(|clip| clip.id)
            .collect();
        self.audio
            .clip_fades
            .retain(|clip_id, _| live.contains(clip_id));
    }

    pub(super) fn validate_audio(&self) -> Result<(), ProjectError> {
        let fail =
            |reason| -> ProjectError { ProjectValidationError::InvalidAudio { reason }.into() };
        let tracks: BTreeSet<TrackId> = self
            .sequences
            .values()
            .flat_map(|sequence| &sequence.tracks)
            .map(|track| track.id)
            .collect();
        for (track_id, controls) in &self.audio.tracks {
            if !tracks.contains(track_id) {
                return Err(fail("track audio controls reference a missing track"));
            }
            if !controls.is_valid() {
                return Err(fail(
                    "track gain, pan, stereo width, limiter or ducking is out of range",
                ));
            }
        }
        for (clip_id, fades) in &self.audio.clip_fades {
            let exists = self
                .sequences
                .values()
                .flat_map(|sequence| &sequence.tracks)
                .any(|track| track.clips.iter().any(|clip| clip.id == *clip_id));
            if !exists {
                return Err(fail("clip fades reference a missing clip"));
            }
            if !fades.is_valid() {
                return Err(fail("clip fades must not be negative"));
            }
        }
        for (sequence_id, gain) in &self.audio.master_gains {
            if !self.sequences.contains_key(sequence_id) {
                return Err(fail("master gain references a missing sequence"));
            }
            if !is_valid_gain(*gain) {
                return Err(fail("master gain is out of range"));
            }
        }
        Ok(())
    }
}

impl Project {
    /// Submix buses are numbered 1 to 8 with unique names and valid
    /// controls, routes, automation modes and recorded gain keyframes belong
    /// to audio tracks, and the keyframes are in time order with valid gains.
    pub(crate) fn validate_track_automation(&self) -> Result<(), ProjectError> {
        if self
            .audio
            .submixes
            .iter()
            .any(|(id, bus)| !(1..=8).contains(id) || !bus.is_valid())
            || self
                .audio
                .submixes
                .values()
                .map(|bus| bus.name.to_lowercase())
                .collect::<BTreeSet<_>>()
                .len()
                != self.audio.submixes.len()
        {
            return Err(ProjectValidationError::InvalidAudio {
                reason: "submix names or controls are invalid",
            }
            .into());
        }
        for (track_id, submix_id) in &self.audio.track_submixes {
            let audio_track_exists = self.sequences.values().any(|sequence| {
                sequence
                    .tracks
                    .iter()
                    .any(|track| track.id == *track_id && track.kind == TrackKind::Audio)
            });
            if !audio_track_exists || !self.audio.submixes.contains_key(submix_id) {
                return Err(ProjectValidationError::InvalidAudio {
                    reason: "submix route is orphaned",
                }
                .into());
            }
        }
        let audio_track_exists = |track_id: &TrackId| {
            self.sequences.values().any(|sequence| {
                sequence
                    .tracks
                    .iter()
                    .any(|track| track.id == *track_id && track.kind == TrackKind::Audio)
            })
        };
        if self
            .audio
            .track_automation_modes
            .keys()
            .any(|id| !audio_track_exists(id))
        {
            return Err(ProjectValidationError::InvalidAudio {
                reason: "track automation mode is orphaned",
            }
            .into());
        }
        for (track_id, points) in &self.audio.track_gain_keyframes {
            if !audio_track_exists(track_id)
                || points.is_empty()
                || points.iter().any(|point| {
                    !point.time.is_non_negative()
                        || !is_valid_gain(point.value)
                        || !matches!(
                            point.interpolation,
                            KeyframeInterpolation::Hold | KeyframeInterpolation::Linear
                        )
                })
                || points.windows(2).any(|pair| pair[0].time >= pair[1].time)
            {
                return Err(ProjectValidationError::InvalidAudio {
                    reason: "track gain automation is orphaned or invalid",
                }
                .into());
            }
        }
        for (track_id, effects) in &self.audio.track_effects {
            if !audio_track_exists(track_id)
                || effects.is_empty()
                || effects.len() > MAX_TRACK_AUDIO_EFFECTS
                || effects.iter().any(|effect| !effect.kind.is_valid())
            {
                return Err(ProjectValidationError::InvalidAudio {
                    reason: "track inserts are orphaned, too many or out of range",
                }
                .into());
            }
        }
        Ok(())
    }
}
