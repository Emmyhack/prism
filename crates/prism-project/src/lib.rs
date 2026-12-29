//! Authoritative in-memory project model, independent of persistence formats.

mod audio;
mod audio_effects;
mod audio_plugins;
mod audio_types;
mod blend_modes;
mod caption_style;
mod caption_tracks;
mod captions;
mod clip_enable;
mod clip_groups;
mod clip_pitch;
mod media_transcripts;
mod track_names;
pub use track_names::TRACK_NAME_LIMIT;
mod effect_library;
mod effects;
mod field_orders;
mod fonts;
mod frame_rates;
mod frame_sampling;
mod holds;
mod links;
mod luts;
mod marker_colors;
mod media_bins;
mod media_log;
mod media_removal;
mod pixel_aspects;
mod stabilise;
mod transcript;
mod transition_settings;
pub use field_orders::MediaFieldOrder;
pub use frame_rates::MediaFrameRate;
pub use media_log::MediaLog;
pub use pixel_aspects::MediaPixelAspect;
mod adjustment;
mod multicam_source;
pub use stabilise::{
    ClipStabilisation, MAX_ANALYSED_FRAMES, StabilisationAnalysis, StabiliseSettings,
};
mod multicam;
mod nesting;
mod path_mask;
mod sequences;
mod snapping;
mod source_markers;
mod srt;
mod sync_lock;
mod time_remap;
mod title_animation;
mod title_keyframes;
mod title_shapes;
mod title_style;
mod titles;

pub use adjustment::{ADJUSTMENT_LAYER_SCHEME, adjustment_layer_path};
pub use audio::{
    AudioSubmix, ClipFades, Ducking, MAX_AUDIO_GAIN, MAX_TRACK_AUDIO_EFFECTS, ProjectAudio,
    TrackAudio, TrackAutomationMode, TrackGainKeyframe, is_valid_gain,
};
pub use audio_effects::{AUDIO_EFFECTS, AudioEffect, AudioEffectKind, MAX_CLIP_AUDIO_EFFECTS};
pub use audio_plugins::{AudioPlugin, PluginParam, copied_plugin_id};
pub use audio_types::AudioClipType;
pub use blend_modes::ClipBlendMode;
pub use caption_style::{CaptionOutline, CaptionPlacement, CaptionStyle};
pub use caption_tracks::{
    CaptionTrack, CaptionTrackError, CaptionTracks, DEFAULT_CAPTION_TRACK, MAX_CAPTION_TRACK_NAME,
    is_caption_language, language_name,
};
pub use captions::{Caption, CaptionWord, MAX_SPEAKER_NAME, speaker_is_valid};
pub use clip_groups::ClipGroup;
pub use effects::{
    CURVE_INPUTS, CURVE_NAMES, ColorWheel, GREEN_SCREEN, HUE_RANGES, HueRange, IDENTITY_CURVE,
    MAX_CLIP_EFFECTS, SecondaryKey, ToneCurve, UNPINNED_CORNERS, VIDEO_EFFECTS, VideoEffect,
    VideoEffectKind, WHEEL_NAMES,
};
pub use fonts::FontFamily;
pub use frame_sampling::FrameSampling;
pub use links::{ClipLink, ClipLinkViolation};
pub use marker_colors::{MarkerColor, is_valid_marker_comment};
pub use media_bins::{MediaBins, valid_bin_path};
pub use multicam::{CameraAngle, MulticamError, MulticamPlan, MulticamSwitch};
pub use multicam_source::{ClipAngle, MAX_ANGLES, MulticamAngle, MulticamSource};
pub use nesting::{NESTED_SEQUENCE_SCHEME, nested_sequence_path};
pub use path_mask::{
    DEFAULT_MASK_POINTS, DEFAULT_PATH_POINTS, MASK_POINT_VALUES, MAX_MASK_POINTS, MAX_MASK_SHAPES,
    MAX_POINT_FEATHER, MIN_MASK_POINTS, MaskPoint, MaskPoints, MaskShapes, PATH_MASK_SETTINGS,
    ShapeMode, flatten_feathered_path, flatten_path, mask_points, path_mask_values,
    points_from_values,
};
pub use prism_effects::{BezierEase, KeyframeInterpolation};
pub use sequences::DuplicateSequenceError;
pub use source_markers::SourceMarker;
pub use srt::{SrtError, read_srt, read_webvtt, write_srt, write_webvtt};
pub use time_remap::{MAX_TIME_REMAP_POINTS, time_remap_problem};
pub use title_animation::{
    MAX_TITLE_MOVE_SECONDS, TitleAnimation, TitleAnimationState, TitleEase, TitleEdge, TitleMotion,
    TitleMove, TitleMoveKind, TitleRevealUnit,
};
pub use title_keyframes::{
    MAX_TITLE_KEYFRAMES, TitleKeyframe, TitleProperty, keyframes_valid as title_keyframes_valid,
    value_at as title_keyframe_value, with_keyframe as with_title_keyframe,
};
pub use title_shapes::{
    MAX_TITLE_SHAPES, POLYGON_SIDES, TitleGradient, TitleShape, TitleShapeKind,
};
pub use title_style::{TitleShadow, TitleStyle};
pub use titles::{RgbaColor, Title, TitleAlignment, TitleFontWeight, TitleStroke};
pub use transcript::{
    TranscriptWord, cut_captions, filler_ranges, is_filler, merge as merge_ranges, pauses,
    regroup_captions, transcript_words,
};
pub use transition_settings::{MAX_WIPE_SOFTNESS, TransitionDirection, TransitionSettings};

use prism_core::{
    ClipId, LinkId, LutId, MarkerId, MediaAssetId, ProjectId, SequenceId, TitleId, TrackId,
    TransitionId,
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
    /// Setting `setting` (in the effect kind's `values()` order) of the clip's
    /// effect at stack position `effect`. Reordering a stack does not move
    /// these keyframes; the engine drops any that no longer match.
    Effect {
        /// Position in the clip's effect stack.
        effect: u8,
        /// Index into the effect's `values()`.
        setting: u8,
    },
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
                // Effect ranges depend on the effect; `Project::validate`
                // checks them.
                AnimatedProperty::PositionX
                | AnimatedProperty::PositionY
                | AnimatedProperty::Rotation
                | AnimatedProperty::Effect { .. } => true,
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
    drop_frame_sequences: BTreeSet<SequenceId>,
    clip_keyframes: BTreeMap<ClipId, Vec<PropertyKeyframe>>,
    clip_links: BTreeMap<LinkId, ClipLink>,
    clip_groups: BTreeMap<prism_core::GroupId, ClipGroup>,
    audio: ProjectAudio,
    sync_off_tracks: BTreeSet<TrackId>,
    source_markers: BTreeMap<MarkerId, SourceMarker>,
    clip_holds: BTreeMap<ClipId, RationalTime>,
    clip_time_remaps: BTreeMap<ClipId, Vec<prism_timeline::RetimePoint>>,
    clip_blend_modes: BTreeMap<ClipId, ClipBlendMode>,
    clip_frame_sampling: BTreeMap<ClipId, FrameSampling>,
    clip_pitch_follows_speed: BTreeSet<ClipId>,
    clip_disabled: BTreeSet<ClipId>,
    media_transcripts: BTreeMap<MediaAssetId, Vec<Caption>>,
    track_names: BTreeMap<TrackId, String>,
    transition_settings: BTreeMap<TransitionId, TransitionSettings>,
    title_styles: BTreeMap<TitleId, TitleStyle>,
    clip_audio_types: BTreeMap<ClipId, AudioClipType>,
    captions: BTreeMap<SequenceId, Vec<Caption>>,
    caption_tracks: BTreeMap<SequenceId, CaptionTracks>,
    caption_styles: BTreeMap<SequenceId, CaptionStyle>,
    clip_effects: BTreeMap<ClipId, Vec<VideoEffect>>,
    marker_colors: BTreeMap<MarkerId, MarkerColor>,
    marker_durations: BTreeMap<MarkerId, RationalTime>,
    marker_comments: BTreeMap<MarkerId, String>,
    luts: BTreeMap<LutId, String>,
    audio_plugins: BTreeMap<prism_core::AudioPluginId, AudioPlugin>,
    media_logs: BTreeMap<MediaAssetId, MediaLog>,
    media_field_orders: BTreeMap<MediaAssetId, MediaFieldOrder>,
    media_pixel_aspects: BTreeMap<MediaAssetId, MediaPixelAspect>,
    media_frame_rates: BTreeMap<MediaAssetId, MediaFrameRate>,
    stabilisation_analyses: BTreeMap<MediaAssetId, StabilisationAnalysis>,
    multicam_sources: BTreeMap<prism_core::MulticamId, MulticamSource>,
    clip_angles: BTreeMap<ClipId, ClipAngle>,
    media_bins: MediaBins,
    clip_audio_effects: BTreeMap<ClipId, Vec<AudioEffect>>,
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
            drop_frame_sequences: BTreeSet::new(),
            clip_keyframes: BTreeMap::new(),
            clip_links: BTreeMap::new(),
            clip_groups: BTreeMap::new(),
            audio: ProjectAudio::default(),
            sync_off_tracks: BTreeSet::new(),
            source_markers: BTreeMap::new(),
            clip_holds: BTreeMap::new(),
            clip_time_remaps: BTreeMap::new(),
            clip_blend_modes: BTreeMap::new(),
            clip_frame_sampling: BTreeMap::new(),
            clip_pitch_follows_speed: BTreeSet::new(),
            clip_disabled: BTreeSet::new(),
            media_transcripts: BTreeMap::new(),
            track_names: BTreeMap::new(),
            transition_settings: BTreeMap::new(),
            title_styles: BTreeMap::new(),
            clip_audio_types: BTreeMap::new(),
            captions: BTreeMap::new(),
            caption_tracks: BTreeMap::new(),
            caption_styles: BTreeMap::new(),
            clip_effects: BTreeMap::new(),
            marker_colors: BTreeMap::new(),
            marker_durations: BTreeMap::new(),
            marker_comments: BTreeMap::new(),
            luts: BTreeMap::new(),
            audio_plugins: BTreeMap::new(),
            media_logs: BTreeMap::new(),
            media_field_orders: BTreeMap::new(),
            media_pixel_aspects: BTreeMap::new(),
            media_frame_rates: BTreeMap::new(),
            stabilisation_analyses: BTreeMap::new(),
            multicam_sources: BTreeMap::new(),
            clip_angles: BTreeMap::new(),
            media_bins: MediaBins::default(),
            clip_audio_effects: BTreeMap::new(),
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
            drop_frame_sequences: state.drop_frame_sequences,
            clip_keyframes: state.clip_keyframes,
            clip_links: state.clip_links,
            clip_groups: state.clip_groups,
            audio: state.audio,
            sync_off_tracks: state.sync_off_tracks,
            source_markers: state.source_markers,
            clip_holds: state.clip_holds,
            clip_time_remaps: state.clip_time_remaps,
            clip_blend_modes: state.clip_blend_modes,
            clip_frame_sampling: state.clip_frame_sampling,
            clip_pitch_follows_speed: state.clip_pitch_follows_speed,
            clip_disabled: state.clip_disabled,
            media_transcripts: state.media_transcripts,
            track_names: state.track_names,
            transition_settings: state.transition_settings,
            title_styles: state.title_styles,
            clip_audio_types: state.clip_audio_types,
            captions: state.captions,
            caption_tracks: state.caption_tracks,
            caption_styles: state.caption_styles,
            clip_effects: state.clip_effects,
            marker_colors: state.marker_colors,
            marker_durations: state.marker_durations,
            marker_comments: state.marker_comments,
            luts: state.luts,
            audio_plugins: state.audio_plugins,
            media_logs: state.media_logs,
            media_field_orders: state.media_field_orders,
            media_pixel_aspects: state.media_pixel_aspects,
            media_frame_rates: state.media_frame_rates,
            stabilisation_analyses: state.stabilisation_analyses,
            multicam_sources: state.multicam_sources,
            clip_angles: state.clip_angles,
            media_bins: state.media_bins,
            clip_audio_effects: state.clip_audio_effects,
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
            AnimatedProperty::Effect { effect, setting } => self
                .clip_effects(clip.id)
                .get(usize::from(effect))
                .map(|effect| effect.kind.values())
                .or_else(|| {
                    self.clip_audio_effects(clip.id)
                        .get(usize::from(effect))
                        .map(|effect| effect.kind.values())
                })
                .and_then(|values| values.get(usize::from(setting)).copied())
                .unwrap_or(0.0),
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

    /// Whether a sequence is set to show drop-frame timecode. It shows it
    /// only at a rate that has one; see [`Self::sequence_timecode`].
    #[must_use]
    pub fn sequence_drop_frame(&self, sequence_id: SequenceId) -> bool {
        self.drop_frame_sequences.contains(&sequence_id)
    }

    /// Sets whether an existing sequence shows drop-frame timecode
    /// (`docs/QUESTIONS.md`, "Drop-frame timecode"). Projects saved before
    /// the setting show non-drop-frame.
    ///
    /// # Errors
    /// Returns a validation error when the sequence is missing.
    pub fn set_sequence_drop_frame(
        &mut self,
        sequence_id: SequenceId,
        drop_frame: bool,
    ) -> Result<(), ProjectValidationError> {
        if !self.sequences.contains_key(&sequence_id) {
            return Err(ProjectValidationError::SequenceSettingOrphan);
        }
        if drop_frame {
            self.drop_frame_sequences.insert(sequence_id);
        } else {
            self.drop_frame_sequences.remove(&sequence_id);
        }
        Ok(())
    }

    /// How a sequence numbers its frames: its rate, drop-frame when it is
    /// set so and the rate has one.
    #[must_use]
    pub fn sequence_timecode(&self, sequence_id: SequenceId) -> Option<prism_timeline::Timecode> {
        prism_timeline::Timecode::new(
            self.sequence_frame_rate(sequence_id)?,
            self.sequence_drop_frame(sequence_id),
        )
    }

    /// Sequences set to show drop-frame timecode.
    pub fn drop_frame_sequences(&self) -> impl Iterator<Item = SequenceId> + '_ {
        self.drop_frame_sequences.iter().copied()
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
        if self
            .drop_frame_sequences
            .iter()
            .any(|sequence_id| !self.sequences.contains_key(sequence_id))
        {
            return Err(ProjectValidationError::SequenceSettingOrphan.into());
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
        self.validate_track_automation()?;
        self.validate_keyframes()?;
        if self
            .marker_durations
            .values()
            .any(|duration| !duration.is_positive())
        {
            return Err(ProjectValidationError::InvalidMarkerDuration.into());
        }
        self.validate_marker_comments()?;
        self.validate_media_bins()?;
        self.validate_clip_links()?;
        self.validate_sync_lock()?;
        self.validate_source_markers()?;
        self.validate_clip_holds()?;
        self.validate_time_remaps()?;
        self.validate_nests()?;
        self.validate_adjustment_layers()?;
        self.validate_clip_blend_modes()?;
        self.validate_clip_frame_sampling()?;
        self.validate_clip_pitch()?;
        self.validate_clip_enable()?;
        self.validate_media_transcripts()?;
        self.validate_transition_settings()?;
        self.validate_title_styles()?;
        self.validate_clip_audio_types()?;
        self.validate_clip_effects()?;
        self.validate_luts()?;
        self.validate_clip_audio_effects()?;
        self.validate_audio_plugins()?;
        self.validate_media_records()?;
        self.validate_media_frame_rates()?;
        self.validate_stabilisation()?;
        self.validate_multicam()?;
        self.validate_captions()?;
        self.validate_caption_styles()?;
        self.validate_audio()
    }

    fn validate_keyframes(&self) -> Result<(), ProjectError> {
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
                let fits_effect = match keyframe.property {
                    AnimatedProperty::Effect { effect, setting } => {
                        self.effect_keyframe_fits(*clip_id, effect, setting, keyframe.value)
                    }
                    _ => true,
                };
                if !keyframe.is_valid()
                    || !fits_effect
                    || keyframe.time >= clip.timeline_duration()?
                {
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
        Ok(())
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
            && outgoing_track.kind == transition.kind.track_kind()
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
    /// Sequences set to show drop-frame timecode.
    pub drop_frame_sequences: BTreeSet<SequenceId>,
    /// Ordered scalar keyframes keyed by their owning clip.
    pub clip_keyframes: BTreeMap<ClipId, Vec<PropertyKeyframe>>,
    /// Persisted linked-clip groups keyed by identifier.
    pub clip_links: BTreeMap<LinkId, ClipLink>,
    /// Clip groups keyed by identifier (schema v68).
    pub clip_groups: BTreeMap<prism_core::GroupId, ClipGroup>,
    /// Non-neutral audio mix controls.
    pub audio: ProjectAudio,
    /// Tracks with sync-lock turned off; every other track is sync-locked.
    pub sync_off_tracks: BTreeSet<TrackId>,
    /// Clip markers on source media, keyed by identifier.
    pub source_markers: BTreeMap<MarkerId, SourceMarker>,
    /// Held source frames keyed by video clip.
    pub clip_holds: BTreeMap<ClipId, RationalTime>,
    /// Time remap points by video clip.
    pub clip_time_remaps: BTreeMap<ClipId, Vec<prism_timeline::RetimePoint>>,
    /// Blend modes other than Normal, keyed by video clip (schema v34).
    pub clip_blend_modes: BTreeMap<ClipId, ClipBlendMode>,
    /// Frame sampling other than Nearest, keyed by video clip (#565).
    pub clip_frame_sampling: BTreeMap<ClipId, FrameSampling>,
    /// Audio clips whose pitch follows their speed (#572).
    pub clip_pitch_follows_speed: BTreeSet<ClipId>,
    /// Disabled clips (#682, schema v73).
    pub clip_disabled: BTreeSet<ClipId>,
    /// Transcripts of source media, in source time (#718, schema v75).
    pub media_transcripts: BTreeMap<MediaAssetId, Vec<Caption>>,
    /// Names given to tracks (#629, schema v69).
    pub track_names: BTreeMap<TrackId, String>,
    /// Direction and softness of moving transitions other than the
    /// defaults, keyed by transition (schema v57).
    pub transition_settings: BTreeMap<TransitionId, TransitionSettings>,
    /// Title styles other than the default, keyed by title (schema v40).
    pub title_styles: BTreeMap<TitleId, TitleStyle>,
    /// Audio clip types, keyed by audio clip (schema v35).
    pub clip_audio_types: BTreeMap<ClipId, AudioClipType>,
    /// Captions keyed by sequence, in time order: the active track's.
    pub captions: BTreeMap<SequenceId, Vec<Caption>>,
    /// Sequences with more than one caption track, or a renamed one (schema v51).
    pub caption_tracks: BTreeMap<SequenceId, CaptionTracks>,
    /// Caption style per sequence (schema v50).
    pub caption_styles: BTreeMap<SequenceId, CaptionStyle>,
    /// Video effect stacks keyed by clip, in the order they apply.
    pub clip_effects: BTreeMap<ClipId, Vec<VideoEffect>>,
    /// Non-default marker colours (schema v21).
    pub marker_colors: BTreeMap<MarkerId, MarkerColor>,
    /// Positive durations of sequence and source markers.
    pub marker_durations: BTreeMap<MarkerId, RationalTime>,
    /// Nonempty marker comments (schema v32).
    pub marker_comments: BTreeMap<MarkerId, String>,
    /// LUT files used by LUT effects, keyed by identifier (schema v23).
    pub luts: BTreeMap<LutId, String>,
    /// Plugin effects' plugins and settings, one entry per effect (#585).
    pub audio_plugins: BTreeMap<prism_core::AudioPluginId, AudioPlugin>,
    /// Logging fields keyed by source media.
    pub media_logs: BTreeMap<MediaAssetId, MediaLog>,
    /// Field orders set by hand (Interpret Footage, #652, schema v70).
    pub media_field_orders: BTreeMap<MediaAssetId, MediaFieldOrder>,
    /// Pixel aspects set by hand (Interpret Footage, #656, schema v71).
    pub media_pixel_aspects: BTreeMap<MediaAssetId, MediaPixelAspect>,
    /// Frame rates set by hand (Interpret Footage, #668, schema v72).
    pub media_frame_rates: BTreeMap<MediaAssetId, MediaFrameRate>,
    /// Stabilise analyses keyed by source media (schema v59).
    pub stabilisation_analyses: BTreeMap<MediaAssetId, StabilisationAnalysis>,
    /// Multicam sources (schema v61).
    pub multicam_sources: BTreeMap<prism_core::MulticamId, MulticamSource>,
    /// The multicam source and angle of each multicam clip (schema v61).
    pub clip_angles: BTreeMap<ClipId, ClipAngle>,
    /// Project panel folders and memberships.
    pub media_bins: MediaBins,
    /// Audio effect stacks keyed by clip, in the order they apply (schema v28).
    pub clip_audio_effects: BTreeMap<ClipId, Vec<AudioEffect>>,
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

/// Supported timeline transition type (`docs/QUESTIONS.md`, "Audio
/// crossfades", "Dip transitions", "Wipe, push and slide transitions" and
/// "Iris and clock wipes").
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TransitionKind {
    /// Linear cross-dissolve between video clips.
    Dissolve,
    /// The outgoing clip fades to black, then the incoming clip fades up.
    DipToBlack,
    /// The outgoing clip fades to white, then the incoming clip fades up.
    DipToWhite,
    /// An edge crosses the frame, revealing the incoming clip behind it.
    Wipe,
    /// The incoming clip pushes the outgoing clip off the frame.
    Push,
    /// The incoming clip slides in over the outgoing clip, which holds
    /// still.
    Slide,
    /// The outgoing clip fades to a chosen colour, then the incoming clip
    /// fades up.
    DipToColour,
    /// A circle grows from the centre, revealing the incoming clip.
    IrisRound,
    /// A rectangle the frame's shape grows from the centre, revealing the
    /// incoming clip.
    IrisBox,
    /// A hand sweeps clockwise from 12 o'clock, revealing the incoming
    /// clip.
    ClockWipe,
    /// Audio crossfade whose two gains keep constant power (sine/cosine).
    ConstantPower,
    /// Audio crossfade whose two gains change linearly.
    ConstantGain,
    /// Audio crossfade whose gains change evenly in decibels.
    ExponentialFade,
}

impl TransitionKind {
    /// The audio crossfades, in menu order.
    pub const AUDIO: [Self; 3] = [
        Self::ConstantPower,
        Self::ConstantGain,
        Self::ExponentialFade,
    ];

    /// The video transitions, in menu order.
    pub const VIDEO: [Self; 10] = [
        Self::Dissolve,
        Self::DipToBlack,
        Self::DipToWhite,
        Self::DipToColour,
        Self::Wipe,
        Self::Push,
        Self::Slide,
        Self::IrisRound,
        Self::IrisBox,
        Self::ClockWipe,
    ];

    /// The stored and inspected name.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Dissolve => "dissolve",
            Self::DipToBlack => "dip_to_black",
            Self::DipToWhite => "dip_to_white",
            Self::Wipe => "wipe",
            Self::Push => "push",
            Self::Slide => "slide",
            Self::DipToColour => "dip_to_color",
            Self::IrisRound => "iris_round",
            Self::IrisBox => "iris_box",
            Self::ClockWipe => "clock_wipe",
            Self::ConstantPower => "constant_power",
            Self::ConstantGain => "constant_gain",
            Self::ExponentialFade => "exponential_fade",
        }
    }

    /// The kind called `name` by [`Self::name`].
    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        Self::VIDEO
            .into_iter()
            .chain(Self::AUDIO)
            .find(|kind| kind.name() == name)
    }

    /// Whether the transition moves across the frame (Wipe, Push or
    /// Slide), with a direction in its [`TransitionSettings`].
    #[must_use]
    pub const fn moves(self) -> bool {
        matches!(self, Self::Wipe | Self::Push | Self::Slide)
    }

    /// Whether the transition reveals the incoming clip by a shape (Iris
    /// Round, Iris Box or Clock Wipe), drawn from the centre.
    #[must_use]
    pub const fn shaped(self) -> bool {
        matches!(self, Self::IrisRound | Self::IrisBox | Self::ClockWipe)
    }

    /// Whether the transition is drawn by position rather than by mixing
    /// whole frames: the moving and shaped kinds.
    #[must_use]
    pub const fn drawn_by_position(self) -> bool {
        self.moves() || self.shaped()
    }

    /// Whether the transition's edge may be soft: Wipe and the shaped
    /// kinds.
    #[must_use]
    pub const fn soft_edged(self) -> bool {
        matches!(self, Self::Wipe) || self.shaped()
    }

    /// Whether the transition passes through a colour: the dips.
    #[must_use]
    pub const fn dips(self) -> bool {
        matches!(
            self,
            Self::DipToBlack | Self::DipToWhite | Self::DipToColour
        )
    }

    /// Whether [`TransitionSettings`] can hold anything but the defaults
    /// for this kind.
    #[must_use]
    pub const fn has_settings(self) -> bool {
        self.drawn_by_position() || matches!(self, Self::DipToColour)
    }

    /// The colour a dip passes through, as 8-bit RGB, with `settings`
    /// giving Dip to Colour's; None for the others.
    #[must_use]
    pub const fn dip_colour(self, settings: TransitionSettings) -> Option<[u8; 3]> {
        match self {
            Self::DipToBlack => Some([0, 0, 0]),
            Self::DipToWhite => Some([255, 255, 255]),
            Self::DipToColour => Some(settings.colour),
            _ => None,
        }
    }

    /// The shares of the outgoing frame, the incoming frame and the dip
    /// colour at `progress` (0 at the transition's start, 1 at its end),
    /// summing to 1. A dissolve mixes the two frames linearly. A dip uses
    /// `FFmpeg`'s `xfade` `fadeblack`/`fadewhite` curve, which export renders
    /// with, so Program preview matches it (`docs/QUESTIONS.md`, "Dip
    /// transitions"): with `p = 1 - progress`, the outgoing share is
    /// `smoothstep(0.8, 1, p) * p` and the incoming share
    /// `(1 - smoothstep(0.2, 1, p)) * (1 - p)`. The moving kinds and audio
    /// crossfades give the dissolve's shares; the moving kinds are drawn by
    /// position instead (`prism_render::apply_video_transition`).
    #[must_use]
    pub fn video_weights(self, progress: f32) -> [f32; 3] {
        let progress = if progress.is_finite() {
            progress.clamp(0.0, 1.0)
        } else {
            0.0
        };
        if !self.dips() {
            return [1.0 - progress, progress, 0.0];
        }
        let smoothstep = |edge0: f32, edge1: f32, x: f32| {
            let t = ((x - edge0) / (edge1 - edge0)).clamp(0.0, 1.0);
            t * t * (3.0 - 2.0 * t)
        };
        let remaining = 1.0 - progress;
        let outgoing = smoothstep(0.8, 1.0, remaining) * remaining;
        let incoming = (1.0 - smoothstep(0.2, 1.0, remaining)) * progress;
        [outgoing, incoming, (1.0 - outgoing - incoming).max(0.0)]
    }

    /// The `FFmpeg` `xfade` transition export renders a dissolve or a
    /// black or white dip with; Dip to Colour and the kinds drawn by
    /// position use a custom expression
    /// (`prism_render::ffmpeg_xfade_transition`).
    #[must_use]
    pub const fn xfade_name(self) -> &'static str {
        match self {
            Self::DipToBlack => "fadeblack",
            Self::DipToWhite => "fadewhite",
            _ => "fade",
        }
    }

    /// The track kind this transition belongs on.
    #[must_use]
    pub const fn track_kind(self) -> TrackKind {
        match self {
            Self::Dissolve
            | Self::DipToBlack
            | Self::DipToWhite
            | Self::DipToColour
            | Self::Wipe
            | Self::Push
            | Self::Slide
            | Self::IrisRound
            | Self::IrisBox
            | Self::ClockWipe => TrackKind::Video,
            Self::ConstantPower | Self::ConstantGain | Self::ExponentialFade => TrackKind::Audio,
        }
    }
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
    /// A clip group is malformed or names a missing clip.
    #[error("invalid clip group: {reason}")]
    InvalidClipGroup {
        /// Which rule failed.
        reason: &'static str,
    },
    /// A track name breaks the naming rules.
    #[error("invalid track name: {reason}")]
    InvalidTrackName {
        /// What is wrong.
        reason: &'static str,
    },
    /// An audio mix control is orphaned or out of range.
    #[error("invalid audio control: {reason}")]
    InvalidAudio {
        /// Which rule failed.
        reason: &'static str,
    },
    /// A caption is orphaned, invalid or overlaps another.
    #[error("invalid caption: {reason}")]
    InvalidCaption {
        /// Which rule failed.
        reason: &'static str,
    },
    /// A frame hold is orphaned or invalid.
    #[error("invalid frame hold: {reason}")]
    InvalidClipHold {
        /// Which rule failed.
        reason: &'static str,
    },
    /// A nested sequence is missing, malformed or contains itself.
    #[error("invalid nested sequence: {reason}")]
    InvalidNest {
        /// Which rule failed.
        reason: &'static str,
    },
    /// An adjustment layer is malformed or sits on an audio track.
    #[error("invalid adjustment layer: {reason}")]
    InvalidAdjustmentLayer {
        /// Which rule failed.
        reason: &'static str,
    },
    /// A time remap is orphaned or does not fit its clip.
    #[error("invalid time remap: {reason}")]
    InvalidTimeRemap {
        /// Which rule failed.
        reason: &'static str,
    },
    /// Logging fields refer to absent media.
    #[error("media log refers to unknown source media")]
    OrphanMediaLog,
    /// A field order set by hand refers to absent media (#652).
    #[error("a field order refers to unknown source media")]
    OrphanMediaFieldOrder,
    /// A pixel aspect set by hand refers to absent media (#656).
    #[error("a pixel aspect refers to unknown source media")]
    OrphanMediaPixelAspect,
    /// A frame rate set by hand refers to absent media (#668).
    #[error("a frame rate refers to unknown source media")]
    OrphanMediaFrameRate,
    /// A Stabilise analysis is for media the project does not hold, or is
    /// malformed.
    #[error("a stabilisation analysis is invalid or its media is missing")]
    InvalidStabilisation,
    /// A multicam source or a clip's angle is invalid.
    #[error("invalid multicam: {0}")]
    InvalidMulticam(&'static str),
    /// A project bin path, ancestor or assignment was invalid.
    #[error("invalid media bin structure")]
    InvalidMediaBins,
    /// A clip's effects are orphaned or invalid.
    #[error("invalid clip effects: {reason}")]
    InvalidClipEffects {
        /// Which rule failed.
        reason: &'static str,
    },
    /// A stored marker duration was not positive.
    #[error("stored marker durations must be positive")]
    InvalidMarkerDuration,
    /// Stored marker comments must be nonempty, at most 4096 bytes and contain no NUL.
    #[error("invalid stored marker comment")]
    InvalidMarkerComment,
    /// A clip (source) marker is orphaned or invalid.
    #[error("invalid clip marker: {reason}")]
    InvalidSourceMarker {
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
mod tests;
