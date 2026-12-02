//! Authoritative in-memory project model, independent of persistence formats.

mod audio;
mod links;
mod multicam;
mod snapping;
mod sync_lock;
mod titles;

pub use audio::{ClipFades, MAX_AUDIO_GAIN, ProjectAudio, TrackAudio, is_valid_gain};
pub use links::{ClipLink, ClipLinkViolation};
pub use multicam::{CameraAngle, MulticamError, MulticamPlan, MulticamSwitch};
pub use prism_effects::KeyframeInterpolation;
pub use titles::{RgbaColor, Title, TitleAlignment, TitleFontWeight, TitleStroke};

use prism_core::{
    ClipId, LinkId, MarkerId, MediaAssetId, ProjectId, SequenceId, TitleId, TrackId, TransitionId,
};
use prism_effects::{AutomationCurve, Keyframe};
use prism_timeline::{RationalTime, TimeError};
use std::collections::{BTreeMap, BTreeSet};
use thiserror::Error;

/// Current authoritative project schema version.
pub const CURRENT_SCHEMA_VERSION: u32 = 1;

/// Default sequence rate used for projects created without explicit settings.
pub const DEFAULT_SEQUENCE_FRAME_RATE: RationalTime = RationalTime::from_integer(30);

/// Default full-HD sequence canvas used by migrated and newly created projects.
pub const DEFAULT_SEQUENCE_CANVAS: SequenceCanvas = SequenceCanvas {
    width: 1_920,
    height: 1_080,
};

/// Scalar clip property supported by reusable keyframe automation.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub enum AnimatedProperty {
    /// Horizontal translation in output pixels.
    PositionX,
    /// Vertical translation in output pixels.
    PositionY,
    /// Horizontal scale multiplier.
    ScaleX,
    /// Vertical scale multiplier.
    ScaleY,
    /// Clockwise rotation in degrees.
    Rotation,
    /// Normalized visual opacity.
    Opacity,
    /// Linear audio gain multiplier.
    AudioGain,
}

/// One persisted scalar keyframe at clip-local exact time.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PropertyKeyframe {
    /// Property controlled by this keyframe.
    pub property: AnimatedProperty,
    /// Exact time relative to the clip start.
    pub time: RationalTime,
    /// Scalar value at this time.
    pub value: f32,
    /// Interpolation used from this keyframe to the next.
    pub interpolation: KeyframeInterpolation,
}

impl PropertyKeyframe {
    /// Returns whether this keyframe has valid time and property-specific value.
    #[must_use]
    pub fn is_valid(self) -> bool {
        self.time.is_non_negative()
            && self.value.is_finite()
            && match self.property {
                AnimatedProperty::ScaleX | AnimatedProperty::ScaleY => self.value > 0.0,
                AnimatedProperty::Opacity => (0.0..=1.0).contains(&self.value),
                AnimatedProperty::AudioGain => self.value >= 0.0,
                AnimatedProperty::PositionX
                | AnimatedProperty::PositionY
                | AnimatedProperty::Rotation => true,
            }
    }
}

/// Authoritative output-pixel coordinate space for a sequence.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct SequenceCanvas {
    /// Canvas width in pixels.
    pub width: u32,
    /// Canvas height in pixels.
    pub height: u32,
}

impl SequenceCanvas {
    /// Creates a positive canvas whose pixel count fits the render safety cap.
    ///
    /// # Errors
    ///
    /// Returns [`ProjectValidationError::InvalidSequenceCanvas`] for zero,
    /// overflowing, or excessively large dimensions.
    pub fn new(width: u32, height: u32) -> Result<Self, ProjectValidationError> {
        let canvas = Self { width, height };
        if !canvas.is_valid() {
            return Err(ProjectValidationError::InvalidSequenceCanvas);
        }
        Ok(canvas)
    }

    /// Returns whether dimensions are positive and within the render safety cap.
    #[must_use]
    pub fn is_valid(self) -> bool {
        self.width > 0
            && self.height > 0
            && u64::from(self.width)
                .checked_mul(u64::from(self.height))
                .is_some_and(|pixels| pixels <= 134_217_728)
    }
}

/// A Prism project aggregate.
#[derive(Clone, Debug)]
pub struct Project {
    /// Stable identifier.
    pub id: ProjectId,
    /// User-visible name.
    pub name: String,
    /// Domain schema version, not a file-format version.
    pub schema_version: u32,
    /// Referenced media assets.
    pub media: BTreeMap<MediaAssetId, MediaAsset>,
    /// Editable sequences.
    pub sequences: BTreeMap<SequenceId, Sequence>,
    sequence_frame_rates: BTreeMap<SequenceId, RationalTime>,
    sequence_canvases: BTreeMap<SequenceId, SequenceCanvas>,
    clip_keyframes: BTreeMap<ClipId, Vec<PropertyKeyframe>>,
    clip_links: BTreeMap<LinkId, ClipLink>,
    audio: ProjectAudio,
    sync_off_tracks: BTreeSet<TrackId>,
    revision: u64,
}

impl Project {
    /// Creates an empty project.
    #[must_use]
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            id: ProjectId::new(),
            name: name.into(),
            schema_version: CURRENT_SCHEMA_VERSION,
            media: BTreeMap::new(),
            sequences: BTreeMap::new(),
            sequence_frame_rates: BTreeMap::new(),
            sequence_canvases: BTreeMap::new(),
            clip_keyframes: BTreeMap::new(),
            clip_links: BTreeMap::new(),
            audio: ProjectAudio::default(),
            sync_off_tracks: BTreeSet::new(),
            revision: 0,
        }
    }

    /// Restores a project after a persistence adapter has validated its data.
    ///
    /// # Errors
    ///
    /// Returns [`ProjectError::UnsupportedSchemaVersion`] when the adapter did
    /// not migrate the state to the current domain schema.
    pub fn restore(state: RestoredProject) -> Result<Self, ProjectError> {
        if state.schema_version != CURRENT_SCHEMA_VERSION {
            return Err(ProjectError::UnsupportedSchemaVersion {
                found: state.schema_version,
                current: CURRENT_SCHEMA_VERSION,
            });
        }
        let project = Self {
            id: state.id,
            name: state.name,
            schema_version: state.schema_version,
            media: state.media,
            sequences: state.sequences,
            sequence_frame_rates: state.sequence_frame_rates,
            sequence_canvases: state.sequence_canvases,
            clip_keyframes: state.clip_keyframes,
            clip_links: state.clip_links,
            audio: state.audio,
            sync_off_tracks: state.sync_off_tracks,
            revision: state.revision,
        };
        project.validate()?;
        Ok(project)
    }

    /// Monotonic state revision, incremented after successful commands.
    #[must_use]
    pub const fn revision(&self) -> u64 {
        self.revision
    }

    /// Returns ordered keyframes for one clip.
    #[must_use]
    pub fn clip_keyframes(&self, clip_id: ClipId) -> &[PropertyKeyframe] {
        self.clip_keyframes.get(&clip_id).map_or(&[], Vec::as_slice)
    }

    /// Iterates clips that own persisted keyframes.
    pub fn keyed_clips(&self) -> impl Iterator<Item = (ClipId, &[PropertyKeyframe])> {
        self.clip_keyframes
            .iter()
            .map(|(clip_id, keyframes)| (*clip_id, keyframes.as_slice()))
    }

    /// Replaces the complete validated keyframe set for one clip.
    pub fn set_clip_keyframes(&mut self, clip_id: ClipId, keyframes: Vec<PropertyKeyframe>) {
        if keyframes.is_empty() {
            self.clip_keyframes.remove(&clip_id);
        } else {
            self.clip_keyframes.insert(clip_id, keyframes);
        }
    }

    /// Removes all automation owned by a deleted clip.
    pub fn remove_clip_keyframes(&mut self, clip_id: ClipId) {
        self.clip_keyframes.remove(&clip_id);
    }

    /// Evaluates a keyed property at clip-local time, falling back to static state.
    #[must_use]
    pub fn evaluate_clip_property(
        &self,
        clip: &Clip,
        property: AnimatedProperty,
        local_time: RationalTime,
    ) -> f32 {
        let fallback = match property {
            AnimatedProperty::PositionX => clip.transform.position_x,
            AnimatedProperty::PositionY => clip.transform.position_y,
            AnimatedProperty::ScaleX => clip.transform.scale_x,
            AnimatedProperty::ScaleY => clip.transform.scale_y,
            AnimatedProperty::Rotation => clip.transform.rotation_degrees,
            AnimatedProperty::Opacity => clip.transform.opacity,
            AnimatedProperty::AudioGain => 1.0,
        };
        let keyframes = self.clip_keyframes(clip.id).iter().filter_map(|keyframe| {
            (keyframe.property == property).then_some(Keyframe {
                time: keyframe.time,
                value: keyframe.value,
                interpolation: keyframe.interpolation,
            })
        });
        AutomationCurve::from_keyframes(keyframes)
            .ok()
            .and_then(|curve| curve.evaluate(local_time))
            .unwrap_or(fallback)
    }

    /// Evaluates all currently keyframeable visual properties for one clip.
    #[must_use]
    pub fn evaluate_clip_transform(&self, clip: &Clip, local_time: RationalTime) -> ClipTransform {
        ClipTransform {
            position_x: self.evaluate_clip_property(clip, AnimatedProperty::PositionX, local_time),
            position_y: self.evaluate_clip_property(clip, AnimatedProperty::PositionY, local_time),
            scale_x: self.evaluate_clip_property(clip, AnimatedProperty::ScaleX, local_time),
            scale_y: self.evaluate_clip_property(clip, AnimatedProperty::ScaleY, local_time),
            rotation_degrees: self.evaluate_clip_property(
                clip,
                AnimatedProperty::Rotation,
                local_time,
            ),
            opacity: self.evaluate_clip_property(clip, AnimatedProperty::Opacity, local_time),
            ..clip.transform
        }
    }

    /// Returns the exact frames-per-second setting for a sequence.
    #[must_use]
    pub fn sequence_frame_rate(&self, sequence_id: SequenceId) -> Option<RationalTime> {
        self.sequences.get(&sequence_id).map(|_| {
            self.sequence_frame_rates
                .get(&sequence_id)
                .copied()
                .unwrap_or(DEFAULT_SEQUENCE_FRAME_RATE)
        })
    }

    /// Returns the exact duration of one frame for a sequence.
    #[must_use]
    pub fn sequence_frame_duration(&self, sequence_id: SequenceId) -> Option<RationalTime> {
        let rate = self.sequence_frame_rate(sequence_id)?;
        let scale = u32::try_from(rate.value()).ok()?;
        RationalTime::new(i64::from(rate.timescale()), scale).ok()
    }

    /// Returns the authoritative output-pixel canvas for a sequence.
    #[must_use]
    pub fn sequence_canvas(&self, sequence_id: SequenceId) -> Option<SequenceCanvas> {
        self.sequences.get(&sequence_id).map(|_| {
            self.sequence_canvases
                .get(&sequence_id)
                .copied()
                .unwrap_or(DEFAULT_SEQUENCE_CANVAS)
        })
    }

    /// Sets the output-pixel canvas for an existing sequence.
    ///
    /// # Errors
    ///
    /// Returns a validation error for an orphan setting or invalid dimensions.
    pub fn set_sequence_canvas(
        &mut self,
        sequence_id: SequenceId,
        canvas: SequenceCanvas,
    ) -> Result<(), ProjectValidationError> {
        if !self.sequences.contains_key(&sequence_id) {
            return Err(ProjectValidationError::SequenceSettingOrphan);
        }
        if !canvas.is_valid() {
            return Err(ProjectValidationError::InvalidSequenceCanvas);
        }
        self.sequence_canvases.insert(sequence_id, canvas);
        Ok(())
    }

    /// Iterates explicitly stored sequence canvas settings.
    pub fn sequence_canvases(&self) -> impl Iterator<Item = (SequenceId, SequenceCanvas)> + '_ {
        self.sequence_canvases
            .iter()
            .map(|(sequence_id, canvas)| (*sequence_id, *canvas))
    }

    /// Sets the exact frames-per-second setting for an existing sequence.
    ///
    /// # Errors
    /// Returns a validation error when the sequence is missing or the rate is not
    /// positive and no greater than 1,000 fps.
    pub fn set_sequence_frame_rate(
        &mut self,
        sequence_id: SequenceId,
        frame_rate: RationalTime,
    ) -> Result<(), ProjectValidationError> {
        if !self.sequences.contains_key(&sequence_id) {
            return Err(ProjectValidationError::SequenceSettingOrphan);
        }
        if !frame_rate.is_positive() || frame_rate > RationalTime::from_integer(1_000) {
            return Err(ProjectValidationError::InvalidSequenceFrameRate);
        }
        self.sequence_frame_rates.insert(sequence_id, frame_rate);
        Ok(())
    }

    /// Iterates explicitly stored sequence frame-rate settings.
    pub fn sequence_frame_rates(&self) -> impl Iterator<Item = (SequenceId, RationalTime)> + '_ {
        self.sequence_frame_rates
            .iter()
            .map(|(sequence_id, rate)| (*sequence_id, *rate))
    }

    /// Marks one successfully committed mutation.
    ///
    /// # Errors
    ///
    /// Returns [`ProjectError::RevisionOverflow`] if no later revision exists.
    pub fn commit_revision(&mut self) -> Result<(), ProjectError> {
        self.revision = self
            .revision
            .checked_add(1)
            .ok_or(ProjectError::RevisionOverflow)?;
        Ok(())
    }

    /// Validates invariants required by commands, rendering, and persistence.
    ///
    /// # Errors
    ///
    /// Returns a structured [`ProjectValidationError`] wrapped in
    /// [`ProjectError::InvalidState`] when any authoritative invariant fails.
    pub fn validate(&self) -> Result<(), ProjectError> {
        if self.name.trim().is_empty() {
            return Err(ProjectValidationError::EmptyName { object: "project" }.into());
        }
        let mut ids = ValidationIds::default();
        for (sequence_id, frame_rate) in &self.sequence_frame_rates {
            if !self.sequences.contains_key(sequence_id) {
                return Err(ProjectValidationError::SequenceSettingOrphan.into());
            }
            if !frame_rate.is_positive() || *frame_rate > RationalTime::from_integer(1_000) {
                return Err(ProjectValidationError::InvalidSequenceFrameRate.into());
            }
        }
        for (sequence_id, canvas) in &self.sequence_canvases {
            if !self.sequences.contains_key(sequence_id) {
                return Err(ProjectValidationError::SequenceSettingOrphan.into());
            }
            if !canvas.is_valid() {
                return Err(ProjectValidationError::InvalidSequenceCanvas.into());
            }
        }
        for (asset_key, asset) in &self.media {
            if *asset_key != asset.id {
                return Err(ProjectValidationError::KeyMismatch { object: "media" }.into());
            }
            if asset.source_path.trim().is_empty() {
                return Err(ProjectValidationError::EmptySourcePath {
                    media_id: asset.id.as_uuid().to_string(),
                }
                .into());
            }
            if asset.proxy_path.is_none() && asset.proxy_source_fingerprint.is_some() {
                return Err(ProjectValidationError::InvalidProxyFingerprint {
                    media_id: asset.id.as_uuid().to_string(),
                }
                .into());
            }
            if let Some(fingerprint) = &asset.proxy_source_fingerprint
                && (fingerprint.byte_length == 0
                    || fingerprint.sha256.len() != 64
                    || !fingerprint
                        .sha256
                        .bytes()
                        .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte)))
            {
                return Err(ProjectValidationError::InvalidProxyFingerprint {
                    media_id: asset.id.as_uuid().to_string(),
                }
                .into());
            }
        }
        for (sequence_key, sequence) in &self.sequences {
            validate_sequence(*sequence_key, sequence, &self.media, &mut ids)?;
        }
        for (clip_id, keyframes) in &self.clip_keyframes {
            let clip = self
                .sequences
                .values()
                .flat_map(|sequence| &sequence.tracks)
                .flat_map(|track| &track.clips)
                .find(|clip| clip.id == *clip_id)
                .ok_or(ProjectValidationError::KeyframeClipMissing {
                    clip_id: clip_id.as_uuid().to_string(),
                })?;
            let mut previous = None;
            for keyframe in keyframes {
                if !keyframe.is_valid() || keyframe.time >= clip.timeline_duration()? {
                    return Err(ProjectValidationError::InvalidKeyframe {
                        clip_id: clip_id.as_uuid().to_string(),
                    }
                    .into());
                }
                let key = (keyframe.property, keyframe.time);
                if previous.is_some_and(|previous| previous >= key) {
                    return Err(ProjectValidationError::KeyframeOrder {
                        clip_id: clip_id.as_uuid().to_string(),
                    }
                    .into());
                }
                previous = Some(key);
            }
        }
        self.validate_clip_links()?;
        self.validate_sync_lock()?;
        self.validate_audio()
    }
}

#[derive(Default)]
struct ValidationIds {
    tracks: BTreeSet<TrackId>,
    clips: BTreeSet<ClipId>,
    markers: BTreeSet<MarkerId>,
    transitions: BTreeSet<TransitionId>,
    titles: BTreeSet<TitleId>,
}

#[allow(clippy::too_many_lines)]
fn validate_sequence(
    key: SequenceId,
    sequence: &Sequence,
    media: &BTreeMap<MediaAssetId, MediaAsset>,
    ids: &mut ValidationIds,
) -> Result<(), ProjectError> {
    if key != sequence.id {
        return Err(ProjectValidationError::KeyMismatch { object: "sequence" }.into());
    }
    if sequence.name.trim().is_empty() {
        return Err(ProjectValidationError::EmptyName { object: "sequence" }.into());
    }
    let mut previous_marker_time = None;
    for marker in &sequence.markers {
        if !ids.markers.insert(marker.id) {
            return Err(ProjectValidationError::DuplicateId { object: "marker" }.into());
        }
        if marker.label.trim().is_empty() {
            return Err(ProjectValidationError::EmptyName { object: "marker" }.into());
        }
        if !marker.time.is_non_negative() {
            return Err(ProjectValidationError::NegativeMarkerTime {
                marker_id: marker.id.as_uuid().to_string(),
            }
            .into());
        }
        if previous_marker_time.is_some_and(|previous| marker.time < previous) {
            return Err(ProjectValidationError::MarkerOrder.into());
        }
        previous_marker_time = Some(marker.time);
    }
    let mut previous_title_start = None;
    for title in &sequence.titles {
        if !ids.titles.insert(title.id) {
            return Err(ProjectValidationError::DuplicateId { object: "title" }.into());
        }
        if !title.is_valid() {
            return Err(ProjectValidationError::InvalidTitle {
                title_id: title.id.as_uuid().to_string(),
            }
            .into());
        }
        if previous_title_start.is_some_and(|start| title.start < start) {
            return Err(ProjectValidationError::TitleOrder.into());
        }
        previous_title_start = Some(title.start);
    }
    for track in &sequence.tracks {
        if !ids.tracks.insert(track.id) {
            return Err(ProjectValidationError::DuplicateId { object: "track" }.into());
        }
        validate_track(track, media, &mut ids.clips)?;
    }
    let clip_ids_in_sequence = sequence
        .tracks
        .iter()
        .flat_map(|track| track.clips.iter().map(|clip| clip.id))
        .collect::<BTreeSet<_>>();
    for transition in &sequence.transitions {
        if !ids.transitions.insert(transition.id) {
            return Err(ProjectValidationError::DuplicateId {
                object: "transition",
            }
            .into());
        }
        if !clip_ids_in_sequence.contains(&transition.outgoing_clip)
            || !clip_ids_in_sequence.contains(&transition.incoming_clip)
        {
            return Err(ProjectValidationError::TransitionClipMissing {
                transition_id: transition.id.as_uuid().to_string(),
            }
            .into());
        }
        let outgoing_track = sequence.tracks.iter().find(|track| {
            track
                .clips
                .iter()
                .any(|clip| clip.id == transition.outgoing_clip)
        });
        let incoming_track = sequence.tracks.iter().find(|track| {
            track
                .clips
                .iter()
                .any(|clip| clip.id == transition.incoming_clip)
        });
        let (Some(outgoing_track), Some(incoming_track)) = (outgoing_track, incoming_track) else {
            return Err(ProjectValidationError::TransitionClipMissing {
                transition_id: transition.id.as_uuid().to_string(),
            }
            .into());
        };
        let outgoing = outgoing_track
            .clips
            .iter()
            .find(|clip| clip.id == transition.outgoing_clip)
            .ok_or(ProjectValidationError::TransitionClipMissing {
                transition_id: transition.id.as_uuid().to_string(),
            })?;
        let incoming = incoming_track
            .clips
            .iter()
            .find(|clip| clip.id == transition.incoming_clip)
            .ok_or(ProjectValidationError::TransitionClipMissing {
                transition_id: transition.id.as_uuid().to_string(),
            })?;
        let handles = transition.handles()?;
        let adjacent = outgoing_track.id == incoming_track.id
            && outgoing_track.kind == TrackKind::Video
            && outgoing.timeline_end()? == incoming.timeline_start
            && handles.before_cut <= outgoing.timeline_duration()?
            && handles.after_cut <= incoming.timeline_duration()?
            && incoming.source_span(handles.incoming_preroll)? <= incoming.source_start;
        if !adjacent {
            return Err(ProjectValidationError::InvalidTransition {
                transition_id: transition.id.as_uuid().to_string(),
            }
            .into());
        }
        if !transition.duration.is_positive() {
            return Err(ProjectValidationError::NonPositiveTransitionDuration {
                transition_id: transition.id.as_uuid().to_string(),
            }
            .into());
        }
    }
    Ok(())
}

fn validate_track(
    track: &Track,
    media: &BTreeMap<MediaAssetId, MediaAsset>,
    clip_ids: &mut BTreeSet<ClipId>,
) -> Result<(), ProjectError> {
    let mut previous_end = None;
    for clip in &track.clips {
        if !clip_ids.insert(clip.id) {
            return Err(ProjectValidationError::DuplicateId { object: "clip" }.into());
        }
        if !media.contains_key(&clip.media_id) {
            return Err(ProjectValidationError::MissingMedia {
                clip_id: clip.id.as_uuid().to_string(),
            }
            .into());
        }
        if !clip.timeline_start.is_non_negative() || !clip.source_start.is_non_negative() {
            return Err(ProjectValidationError::NegativeClipTime {
                clip_id: clip.id.as_uuid().to_string(),
            }
            .into());
        }
        if !clip.source_duration.is_positive() {
            return Err(ProjectValidationError::NonPositiveDuration {
                clip_id: clip.id.as_uuid().to_string(),
            }
            .into());
        }
        if !Clip::is_valid_speed(clip.speed) || !clip.timeline_duration()?.is_positive() {
            return Err(ProjectValidationError::InvalidClipSpeed {
                clip_id: clip.id.as_uuid().to_string(),
            }
            .into());
        }
        if !clip.transform.is_valid() {
            return Err(ProjectValidationError::InvalidClipTransform {
                clip_id: clip.id.as_uuid().to_string(),
            }
            .into());
        }
        if previous_end.is_some_and(|end| clip.timeline_start < end) {
            return Err(ProjectValidationError::ClipOrderOrOverlap {
                track_id: track.id.as_uuid().to_string(),
            }
            .into());
        }
        previous_end = Some(clip.timeline_end()?);
    }
    Ok(())
}

/// Validated domain state supplied by a persistence adapter.
#[derive(Debug)]
pub struct RestoredProject {
    /// Stable project identifier.
    pub id: ProjectId,
    /// User-visible name.
    pub name: String,
    /// Domain schema version after migration.
    pub schema_version: u32,
    /// Last committed project revision.
    pub revision: u64,
    /// Referenced media assets.
    pub media: BTreeMap<MediaAssetId, MediaAsset>,
    /// Editable sequences.
    pub sequences: BTreeMap<SequenceId, Sequence>,
    /// Exact frames-per-second settings keyed by sequence.
    pub sequence_frame_rates: BTreeMap<SequenceId, RationalTime>,
    /// Output-pixel canvas settings keyed by sequence.
    pub sequence_canvases: BTreeMap<SequenceId, SequenceCanvas>,
    /// Ordered scalar keyframes keyed by their owning clip.
    pub clip_keyframes: BTreeMap<ClipId, Vec<PropertyKeyframe>>,
    /// Persisted linked-clip groups keyed by identifier.
    pub clip_links: BTreeMap<LinkId, ClipLink>,
    /// Non-neutral audio mix controls.
    pub audio: ProjectAudio,
    /// Tracks with sync-lock turned off; every other track is sync-locked.
    pub sync_off_tracks: BTreeSet<TrackId>,
}

/// A nondestructive reference to source media.
#[derive(Clone, Debug)]
pub struct MediaAsset {
    /// Stable identifier.
    pub id: MediaAssetId,
    /// Original path as selected or relinked by the user.
    pub source_path: String,
    /// Optional relinked proxy path used when proxy playback is selected.
    pub proxy_path: Option<String>,
    /// Fingerprint of the original source when the configured proxy was assigned.
    pub proxy_source_fingerprint: Option<ProxySourceFingerprint>,
}

/// Stable source identity recorded when a derived proxy is assigned.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ProxySourceFingerprint {
    /// Lowercase SHA-256 digest of the complete source file.
    pub sha256: String,
    /// Exact source byte length captured with the digest.
    pub byte_length: u64,
}

impl MediaAsset {
    /// Returns whether this asset has a non-empty source path.
    #[must_use]
    pub fn has_source_path(&self) -> bool {
        !self.source_path.is_empty()
    }

    /// Returns whether a non-empty proxy path is configured.
    #[must_use]
    pub fn has_proxy_path(&self) -> bool {
        self.proxy_path
            .as_deref()
            .is_some_and(|path| !path.is_empty())
    }
}

/// A timeline sequence.
#[derive(Clone, Debug)]
pub struct Sequence {
    /// Stable identifier.
    pub id: SequenceId,
    /// User-visible name.
    pub name: String,
    /// Ordered timeline markers.
    pub markers: Vec<Marker>,
    /// Nondestructive transitions between adjacent clips.
    pub transitions: Vec<Transition>,
    /// Ordered timed text overlays.
    pub titles: Vec<Title>,
    /// Ordered tracks.
    pub tracks: Vec<Track>,
}

impl Sequence {
    /// Returns the number of ordered tracks in this sequence.
    #[must_use]
    pub fn track_count(&self) -> usize {
        self.tracks.len()
    }

    /// Returns the number of sequence markers.
    #[must_use]
    pub fn marker_count(&self) -> usize {
        self.markers.len()
    }

    /// Returns the marker with the given stable identifier, if present.
    #[must_use]
    pub fn marker(&self, marker_id: MarkerId) -> Option<&Marker> {
        self.markers.iter().find(|marker| marker.id == marker_id)
    }

    /// Returns the exact end time of the latest clip across all tracks.
    ///
    /// # Errors
    ///
    /// Returns [`TimeError::Overflow`] if a clip end cannot be represented.
    pub fn duration(&self) -> Result<RationalTime, TimeError> {
        let mut end = RationalTime::ZERO;
        for track in &self.tracks {
            for clip in &track.clips {
                let clip_end = clip.timeline_end()?;
                if clip_end > end {
                    end = clip_end;
                }
            }
        }
        for title in &self.titles {
            let title_end = title.start.checked_add(title.duration)?;
            if title_end > end {
                end = title_end;
            }
        }
        Ok(end)
    }

    /// Returns the exact end time for one track, or `None` if the track is
    /// absent.
    ///
    /// # Errors
    ///
    /// Returns [`TimeError::Overflow`] if a clip end cannot be represented.
    pub fn track_duration(&self, track_id: TrackId) -> Result<Option<RationalTime>, TimeError> {
        let Some(track) = self.tracks.iter().find(|track| track.id == track_id) else {
            return Ok(None);
        };
        let mut end = RationalTime::ZERO;
        for clip in &track.clips {
            let clip_end = clip.timeline_end()?;
            if clip_end > end {
                end = clip_end;
            }
        }
        Ok(Some(end))
    }
}

/// A named exact-time marker on a sequence timeline.
#[derive(Clone, Debug)]
pub struct Marker {
    /// Stable marker identifier.
    pub id: MarkerId,
    /// Exact sequence position.
    pub time: RationalTime,
    /// User-visible marker label.
    pub label: String,
}

/// Supported timeline transition type.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TransitionKind {
    /// Linear cross-dissolve.
    Dissolve,
}

/// Placement of a transition window relative to its edit boundary.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TransitionAlignment {
    /// The transition begins at the cut and extends into the incoming clip.
    StartAtCut,
    /// The transition is split exactly across both sides of the cut.
    Centered,
    /// The transition ends at the cut and begins in the outgoing clip.
    EndAtCut,
}

/// Exact visible portions and hidden source handles required by a transition.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct TransitionHandles {
    /// Transition time rendered before the edit boundary.
    pub before_cut: RationalTime,
    /// Transition time rendered after the edit boundary.
    pub after_cut: RationalTime,
    /// Hidden incoming media required before its visible source range.
    pub incoming_preroll: RationalTime,
    /// Hidden outgoing media required after its visible source range.
    pub outgoing_postroll: RationalTime,
}

/// Nondestructive transition between two clips.
#[derive(Clone, Debug)]
pub struct Transition {
    /// Stable transition identifier.
    pub id: TransitionId,
    /// Outgoing clip.
    pub outgoing_clip: ClipId,
    /// Incoming clip.
    pub incoming_clip: ClipId,
    /// Exact overlap duration.
    pub duration: RationalTime,
    /// Placement of the overlap relative to the edit boundary.
    pub alignment: TransitionAlignment,
    /// Transition operation.
    pub kind: TransitionKind,
}

impl Transition {
    /// Derives exact visible spans and hidden source handles from alignment.
    ///
    /// # Errors
    ///
    /// Returns [`TimeError`] when centered half-duration arithmetic overflows.
    pub fn handles(&self) -> Result<TransitionHandles, TimeError> {
        let (before_cut, after_cut) = match self.alignment {
            TransitionAlignment::StartAtCut => (RationalTime::ZERO, self.duration),
            TransitionAlignment::Centered => {
                let half = self.duration.checked_div_i64(2)?;
                (half, half)
            }
            TransitionAlignment::EndAtCut => (self.duration, RationalTime::ZERO),
        };
        Ok(TransitionHandles {
            before_cut,
            after_cut,
            incoming_preroll: before_cut,
            outgoing_postroll: after_cut,
        })
    }
}

/// Track media kind.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TrackKind {
    /// Visual media.
    Video,
    /// Sampled audio.
    Audio,
}

/// A sequence track.
#[derive(Clone, Debug)]
pub struct Track {
    /// Stable identifier.
    pub id: TrackId,
    /// Media kind accepted by this track.
    pub kind: TrackKind,
    /// Ordered clips. Overlap policy is command-defined.
    pub clips: Vec<Clip>,
    /// Locked tracks reject editing mutations.
    pub locked: bool,
    /// Visible tracks contribute video layers to preview and export.
    pub visible: bool,
    /// Muted tracks contribute no audio during preview and export.
    pub muted: bool,
}

/// A nondestructive source range placed on a sequence.
#[derive(Clone, Debug)]
pub struct Clip {
    /// Stable identifier.
    pub id: ClipId,
    /// Referenced source asset.
    pub media_id: MediaAssetId,
    /// Start in sequence time.
    pub timeline_start: RationalTime,
    /// Start in source media time.
    pub source_start: RationalTime,
    /// Duration in source time before retiming.
    pub source_duration: RationalTime,
    /// Nondestructive visual transform applied after the default fit operation.
    pub transform: ClipTransform,
    /// Playback rate: 1 is normal, 1/2 half speed, 2 double speed. From 1/10
    /// to 10. The clip lasts `source_duration / speed` on the timeline.
    pub speed: RationalTime,
}

/// The speed of a clip that is not retimed.
pub const NORMAL_SPEED: RationalTime = RationalTime::from_integer(1);

impl Clip {
    /// Whether `speed` is an allowed clip speed: 1/10 to 10 inclusive.
    #[must_use]
    pub fn is_valid_speed(speed: RationalTime) -> bool {
        speed.is_positive()
            && speed <= RationalTime::from_integer(10)
            && speed
                .checked_mul_i64(10)
                .is_ok_and(|tenfold| tenfold >= NORMAL_SPEED)
    }

    /// How long the clip lasts on the timeline: `source_duration / speed`.
    ///
    /// # Errors
    ///
    /// Returns a [`TimeError`] when the result cannot be represented.
    pub fn timeline_duration(&self) -> Result<RationalTime, TimeError> {
        if self.speed == NORMAL_SPEED {
            return Ok(self.source_duration);
        }
        self.source_duration
            .checked_mul_ratio(NORMAL_SPEED, self.speed)
    }

    /// Where the clip ends on the timeline.
    ///
    /// # Errors
    ///
    /// Returns a [`TimeError`] when the result cannot be represented.
    pub fn timeline_end(&self) -> Result<RationalTime, TimeError> {
        self.timeline_start.checked_add(self.timeline_duration()?)
    }

    /// The source time that `timeline` of this clip plays: `timeline * speed`.
    ///
    /// # Errors
    ///
    /// Returns a [`TimeError`] when the result cannot be represented.
    pub fn source_span(&self, timeline: RationalTime) -> Result<RationalTime, TimeError> {
        if self.speed == NORMAL_SPEED {
            return Ok(timeline);
        }
        timeline.checked_mul_ratio(self.speed, NORMAL_SPEED)
    }
}

/// Nondestructive visual transform for one clip.
///
/// Position is measured in output pixels from the top-left output origin. Anchor
/// and crop edges are normalized in source space. Positive rotation is clockwise.
/// The renderer evaluates crop, anchor, scale, rotation, position and opacity in
/// that order after Prism's default fit-with-letterbox operation.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ClipTransform {
    /// Horizontal translation in output pixels.
    pub position_x: f32,
    /// Vertical translation in output pixels.
    pub position_y: f32,
    /// Horizontal scale multiplier; `1.0` is identity.
    pub scale_x: f32,
    /// Vertical scale multiplier; `1.0` is identity.
    pub scale_y: f32,
    /// Clockwise rotation in degrees.
    pub rotation_degrees: f32,
    /// Horizontal normalized source-space anchor.
    pub anchor_x: f32,
    /// Vertical normalized source-space anchor.
    pub anchor_y: f32,
    /// Normalized opacity.
    pub opacity: f32,
    /// Normalized crop removed from the source's left edge.
    pub crop_left: f32,
    /// Normalized crop removed from the source's top edge.
    pub crop_top: f32,
    /// Normalized crop removed from the source's right edge.
    pub crop_right: f32,
    /// Normalized crop removed from the source's bottom edge.
    pub crop_bottom: f32,
}

impl Default for ClipTransform {
    fn default() -> Self {
        Self {
            position_x: 0.0,
            position_y: 0.0,
            scale_x: 1.0,
            scale_y: 1.0,
            rotation_degrees: 0.0,
            anchor_x: 0.5,
            anchor_y: 0.5,
            opacity: 1.0,
            crop_left: 0.0,
            crop_top: 0.0,
            crop_right: 0.0,
            crop_bottom: 0.0,
        }
    }
}

impl ClipTransform {
    /// Returns whether every value satisfies the persisted transform contract.
    #[must_use]
    pub fn is_valid(self) -> bool {
        let finite = [
            self.position_x,
            self.position_y,
            self.scale_x,
            self.scale_y,
            self.rotation_degrees,
            self.anchor_x,
            self.anchor_y,
            self.opacity,
            self.crop_left,
            self.crop_top,
            self.crop_right,
            self.crop_bottom,
        ]
        .into_iter()
        .all(f32::is_finite);
        finite
            && self.scale_x > 0.0
            && self.scale_y > 0.0
            && (0.0..=1.0).contains(&self.anchor_x)
            && (0.0..=1.0).contains(&self.anchor_y)
            && (0.0..=1.0).contains(&self.opacity)
            && (0.0..=1.0).contains(&self.crop_left)
            && (0.0..=1.0).contains(&self.crop_top)
            && (0.0..=1.0).contains(&self.crop_right)
            && (0.0..=1.0).contains(&self.crop_bottom)
            && self.crop_left + self.crop_right < 1.0
            && self.crop_top + self.crop_bottom < 1.0
    }
}

/// Project invariant failures.
#[derive(Debug, Error, Eq, PartialEq)]
pub enum ProjectError {
    /// Revision counter exhausted.
    #[error("project revision counter overflow")]
    RevisionOverflow,
    /// Persistence state was not migrated to the current schema.
    #[error("unsupported project schema {found}; current schema is {current}")]
    UnsupportedSchemaVersion {
        /// Schema supplied by the adapter.
        found: u32,
        /// Schema required by this build.
        current: u32,
    },
    /// Restored or staged state violated a domain invariant.
    #[error("invalid project state: {0}")]
    InvalidState(#[from] ProjectValidationError),
    /// Exact time arithmetic failed during validation.
    #[error("invalid timeline arithmetic: {0}")]
    Time(#[from] prism_timeline::TimeError),
}

/// Structured authoritative project invariant failures.
#[derive(Debug, Error, Eq, PartialEq)]
pub enum ProjectValidationError {
    /// An audio mix control is orphaned or out of range.
    #[error("invalid audio control: {reason}")]
    InvalidAudio {
        /// Which rule failed.
        reason: &'static str,
    },
    /// A track's sync-lock setting references no track.
    #[error("sync-lock setting references a missing track")]
    SyncLockOrphan,
    /// A sequence setting references no sequence.
    #[error("sequence setting references a missing sequence")]
    SequenceSettingOrphan,
    /// A sequence frame rate is zero, negative, or outside the supported bound.
    #[error("sequence frame rate must be positive and no greater than 1000 fps")]
    InvalidSequenceFrameRate,
    /// A sequence canvas is zero, overflowing, or beyond the render safety cap.
    #[error("sequence canvas dimensions are invalid or exceed the render safety cap")]
    InvalidSequenceCanvas,
    /// A user-visible object name is blank.
    #[error("{object} name must not be empty")]
    EmptyName {
        /// Invalid object kind.
        object: &'static str,
    },
    /// A map key does not equal the contained object's typed ID.
    #[error("{object} map key does not match its object ID")]
    KeyMismatch {
        /// Invalid object kind.
        object: &'static str,
    },
    /// A source media path is blank.
    #[error("media {media_id} has an empty source path")]
    EmptySourcePath {
        /// Invalid media identifier.
        media_id: String,
    },
    /// A proxy source fingerprint is empty or not a lowercase SHA-256 digest.
    #[error("media {media_id} has an invalid proxy source fingerprint")]
    InvalidProxyFingerprint {
        /// Invalid media identifier.
        media_id: String,
    },
    /// An ID required to be globally unique was repeated.
    #[error("duplicate {object} identifier")]
    DuplicateId {
        /// Duplicated object kind.
        object: &'static str,
    },
    /// A clip references a media asset absent from the project.
    #[error("clip {clip_id} references missing media")]
    MissingMedia {
        /// Invalid clip identifier.
        clip_id: String,
    },
    /// A clip start was negative.
    #[error("clip {clip_id} has a negative timeline or source start")]
    NegativeClipTime {
        /// Invalid clip identifier.
        clip_id: String,
    },
    /// A clip speed is outside 1/10 to 10, or leaves no timeline length.
    #[error("clip {clip_id} has a speed outside 10% to 1000%")]
    InvalidClipSpeed {
        /// Clip identifier.
        clip_id: String,
    },
    /// A clip duration was zero or negative.
    #[error("clip {clip_id} has a non-positive duration")]
    NonPositiveDuration {
        /// Invalid clip identifier.
        clip_id: String,
    },
    /// A clip transform contained non-finite or out-of-range values.
    #[error("clip {clip_id} has an invalid visual transform")]
    InvalidClipTransform {
        /// Invalid clip identifier.
        clip_id: String,
    },
    /// Keyframe state references a clip absent from the project.
    #[error("keyframes reference missing clip {clip_id}")]
    KeyframeClipMissing {
        /// Missing clip identifier.
        clip_id: String,
    },
    /// A keyframe has invalid time or value for its property.
    #[error("clip {clip_id} has an invalid keyframe")]
    InvalidKeyframe {
        /// Invalid clip identifier.
        clip_id: String,
    },
    /// Clip keyframes are duplicated or not ordered by property and time.
    #[error("clip {clip_id} keyframes are not strictly ordered")]
    KeyframeOrder {
        /// Invalid clip identifier.
        clip_id: String,
    },
    /// A title contained invalid text, timing, typography, or colors.
    #[error("title {title_id} contains invalid values")]
    InvalidTitle {
        /// Invalid title identifier.
        title_id: String,
    },
    /// A linked-clip group violates the link contract.
    #[error("link {link_id} is invalid: {reason}")]
    InvalidClipLink {
        /// Invalid link identifier.
        link_id: String,
        /// Violated rule.
        reason: ClipLinkViolation,
    },
    /// Titles were not stored in nondecreasing start-time order.
    #[error("sequence titles are not ordered by start time")]
    TitleOrder,
    /// Track clips were not chronological or occupied intersecting ranges.
    #[error("track {track_id} clips are out of order or overlap")]
    ClipOrderOrOverlap {
        /// Invalid track identifier.
        track_id: String,
    },
    /// A marker time was negative.
    #[error("marker {marker_id} has a negative time")]
    NegativeMarkerTime {
        /// Marker identifier.
        marker_id: String,
    },
    /// Markers were not stored in nondecreasing time order.
    #[error("sequence markers are not ordered by time")]
    MarkerOrder,
    /// A transition references a clip absent from the sequence.
    #[error("transition {transition_id} references a missing clip")]
    TransitionClipMissing {
        /// Transition identifier.
        transition_id: String,
    },
    /// A transition duration was zero or negative.
    #[error("transition {transition_id} has a non-positive duration")]
    NonPositiveTransitionDuration {
        /// Transition identifier.
        transition_id: String,
    },
    /// Transition clips are not adjacent video clips or duration is too long.
    #[error("transition {transition_id} is invalid for its clips")]
    InvalidTransition {
        /// Transition identifier.
        transition_id: String,
    },
}

#[cfg(test)]
mod tests {
    use super::{
        Clip, ClipTransform, Marker, MediaAsset, Project, ProjectError, ProjectValidationError,
        Sequence, Track, TrackKind, Transition, TransitionAlignment, TransitionKind,
    };
    use prism_core::{ClipId, MarkerId, MediaAssetId, SequenceId, TrackId, TransitionId};
    use prism_timeline::{RationalTime, TimeError};

    #[test]
    fn clip_transform_defaults_and_bounds_are_explicit() {
        assert!(ClipTransform::default().is_valid());
        assert!(
            !ClipTransform {
                position_x: f32::INFINITY,
                ..ClipTransform::default()
            }
            .is_valid()
        );
        assert!(
            !ClipTransform {
                scale_x: 0.0,
                ..ClipTransform::default()
            }
            .is_valid()
        );
        assert!(
            !ClipTransform {
                crop_left: 0.5,
                crop_right: 0.5,
                ..ClipTransform::default()
            }
            .is_valid()
        );
    }

    #[test]
    fn validator_rejects_missing_media_reference() -> Result<(), TimeError> {
        let mut project = Project::new("Test");
        let sequence_id = SequenceId::new();
        project.sequences.insert(
            sequence_id,
            Sequence {
                id: sequence_id,
                name: "Main".to_owned(),
                markers: Vec::new(),
                transitions: Vec::new(),
                titles: Vec::new(),
                tracks: vec![Track {
                    id: TrackId::new(),
                    kind: TrackKind::Video,
                    clips: vec![Clip {
                        speed: crate::NORMAL_SPEED,
                        id: ClipId::new(),
                        media_id: MediaAssetId::new(),
                        timeline_start: RationalTime::ZERO,
                        source_start: RationalTime::ZERO,
                        source_duration: RationalTime::new(1, 1)?,
                        transform: ClipTransform::default(),
                    }],
                    locked: false,
                    visible: true,
                    muted: false,
                }],
            },
        );
        assert!(matches!(
            project.validate(),
            Err(ProjectError::InvalidState(
                ProjectValidationError::MissingMedia { .. }
            ))
        ));
        Ok(())
    }

    #[test]
    fn sequence_duration_uses_latest_exact_clip_end() -> Result<(), TimeError> {
        let track_id = TrackId::new();
        let sequence = Sequence {
            id: SequenceId::new(),
            name: "Main".to_owned(),
            markers: Vec::new(),
            transitions: Vec::new(),
            titles: Vec::new(),
            tracks: vec![Track {
                id: track_id,
                kind: TrackKind::Video,
                clips: vec![Clip {
                    speed: crate::NORMAL_SPEED,
                    id: ClipId::new(),
                    media_id: MediaAssetId::new(),
                    timeline_start: RationalTime::new(5, 1)?,
                    source_start: RationalTime::ZERO,
                    source_duration: RationalTime::new(2, 1)?,
                    transform: ClipTransform::default(),
                }],
                locked: false,
                visible: true,
                muted: false,
            }],
        };
        assert_eq!(sequence.duration()?, RationalTime::new(7, 1)?);
        assert_eq!(
            sequence.track_duration(track_id)?,
            Some(RationalTime::new(7, 1)?)
        );
        assert_eq!(sequence.track_duration(TrackId::new())?, None);
        Ok(())
    }

    #[test]
    fn validator_rejects_overlapping_clips() -> Result<(), TimeError> {
        let mut project = Project::new("Test");
        let media_id = MediaAssetId::new();
        project.media.insert(
            media_id,
            MediaAsset {
                id: media_id,
                source_path: "/media/source.mov".to_owned(),
                proxy_path: None,
                proxy_source_fingerprint: None,
            },
        );
        let sequence_id = SequenceId::new();
        project.sequences.insert(
            sequence_id,
            Sequence {
                id: sequence_id,
                name: "Main".to_owned(),
                markers: Vec::new(),
                transitions: Vec::new(),
                titles: Vec::new(),
                tracks: vec![Track {
                    id: TrackId::new(),
                    kind: TrackKind::Video,
                    clips: vec![
                        Clip {
                            speed: crate::NORMAL_SPEED,
                            id: ClipId::new(),
                            media_id,
                            timeline_start: RationalTime::ZERO,
                            source_start: RationalTime::ZERO,
                            source_duration: RationalTime::new(2, 1)?,
                            transform: ClipTransform::default(),
                        },
                        Clip {
                            speed: crate::NORMAL_SPEED,
                            id: ClipId::new(),
                            media_id,
                            timeline_start: RationalTime::new(1, 1)?,
                            source_start: RationalTime::ZERO,
                            source_duration: RationalTime::new(2, 1)?,
                            transform: ClipTransform::default(),
                        },
                    ],
                    locked: false,
                    visible: true,
                    muted: false,
                }],
            },
        );
        assert!(matches!(
            project.validate(),
            Err(ProjectError::InvalidState(
                ProjectValidationError::ClipOrderOrOverlap { .. }
            ))
        ));
        Ok(())
    }

    #[test]
    fn validator_rejects_invalid_marker_order_and_labels() -> Result<(), TimeError> {
        let mut project = Project::new("Test");
        let sequence_id = SequenceId::new();
        let first = MarkerId::new();
        let second = MarkerId::new();
        project.sequences.insert(
            sequence_id,
            Sequence {
                id: sequence_id,
                name: "Main".to_owned(),
                markers: vec![
                    Marker {
                        id: first,
                        time: RationalTime::new(3, 1)?,
                        label: "Later".to_owned(),
                    },
                    Marker {
                        id: second,
                        time: RationalTime::new(1, 1)?,
                        label: "Earlier".to_owned(),
                    },
                ],
                transitions: Vec::new(),
                titles: Vec::new(),
                tracks: Vec::new(),
            },
        );
        assert!(matches!(
            project.validate(),
            Err(ProjectError::InvalidState(
                ProjectValidationError::MarkerOrder
            ))
        ));
        if let Some(sequence) = project.sequences.get_mut(&sequence_id) {
            sequence.markers[1].time = RationalTime::new(4, 1)?;
            sequence.markers[1].label = " ".to_owned();
        }
        assert!(matches!(
            project.validate(),
            Err(ProjectError::InvalidState(
                ProjectValidationError::EmptyName { object: "marker" }
            ))
        ));
        Ok(())
    }

    #[test]
    fn transition_alignment_derives_exact_visible_spans_and_handles() -> Result<(), TimeError> {
        let mut transition = Transition {
            id: TransitionId::new(),
            outgoing_clip: ClipId::new(),
            incoming_clip: ClipId::new(),
            duration: RationalTime::new(1, 2)?,
            alignment: TransitionAlignment::StartAtCut,
            kind: TransitionKind::Dissolve,
        };
        let start = transition.handles()?;
        assert_eq!(start.before_cut, RationalTime::ZERO);
        assert_eq!(start.after_cut, RationalTime::new(1, 2)?);
        assert_eq!(start.outgoing_postroll, RationalTime::new(1, 2)?);
        transition.alignment = TransitionAlignment::Centered;
        let centered = transition.handles()?;
        assert_eq!(centered.before_cut, RationalTime::new(1, 4)?);
        assert_eq!(centered.after_cut, RationalTime::new(1, 4)?);
        transition.alignment = TransitionAlignment::EndAtCut;
        let end = transition.handles()?;
        assert_eq!(end.before_cut, RationalTime::new(1, 2)?);
        assert_eq!(end.after_cut, RationalTime::ZERO);
        assert_eq!(end.incoming_preroll, RationalTime::new(1, 2)?);
        Ok(())
    }
}
