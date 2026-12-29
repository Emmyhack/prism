use super::audio_dtos::{
    ClipFadesDto, MasterGainDto, TrackDuckingDto, TrackEffectsDto, TrackGainDto, TrackLimiterDto,
    TrackPanDto, TrackSoloDto,
};
use super::audio_type_dtos::ClipAudioTypeDto;
use super::blend_dtos::ClipBlendModeDto;
use super::caption_dtos::{CaptionChangeDto, CaptionDeleteDto, CaptionReplaceDto};
use super::clipboard_dtos::PasteClipsDto;
use super::edit_dtos::{self, EditPlacementDto, RangeDto, SplitLinkIdDto};
use super::effect_dtos::ClipEffectsDto;
use super::hold_dtos::ClipHoldDto;
pub use super::keyframe_dtos::KeyframeInterpolationDto;
use super::marker_dtos::{
    AddClipMarkerDto, DeleteClipMarkerDto, MarkerColorChangeDto, MarkerCommentChangeDto,
    MarkerDurationChangeDto, RenameClipMarkerDto,
};
use super::source_dtos::ClipSourceDto;
use super::time_remap_dtos::ClipTimeRemapDto;
use super::title_dtos::{TitleDto, TitleStyleDto};
use super::{
    API_VERSION, AnimatedProperty, ClipEdge, ClipId, ClipRef, ClipTransform, Command, Deserialize,
    Error, LinkId, LinkedClipId, MarkerId, MediaAssetId, ProtocolTransaction,
    ProxySourceFingerprint, RationalTime, RecipeError, RecipeManifest, RecipePermission, Request,
    SequenceCanvas, SequenceId, Serialize, TitleId, TrackId, TrackKind, TransactionRequest, Uuid,
};

/// Recipe invocation received by the script worker boundary.
#[derive(Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RecipeRequest {
    /// Declarative recipe metadata.
    pub manifest: RecipeManifest,
    /// User-supplied parameter values.
    pub inputs: serde_json::Map<String, serde_json::Value>,
}

/// Validated recipe execution plan. Construction performs no script execution.
#[derive(Debug)]
pub struct RecipeExecutionPlan {
    /// Validated recipe metadata.
    pub manifest: RecipeManifest,
    /// Validated user inputs, preserving JSON values for the worker adapter.
    pub inputs: serde_json::Map<String, serde_json::Value>,
}

/// Initial protocol operations. Every mutation converts to a typed command.
#[derive(Debug, Deserialize, Serialize)]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum Operation {
    /// Register a source-media reference.
    ImportMedia {
        /// Stable asset identifier.
        id: Uuid,
        /// User-authorized source path.
        source_path: String,
    },
    /// Sets or clears a media proxy relink.
    SetMediaProxy {
        /// Asset to update.
        media_id: Uuid,
        /// New proxy path, or `None` to clear it.
        proxy_path: Option<String>,
        /// Lowercase source SHA-256 recorded for the proxy assignment.
        source_sha256: Option<String>,
        /// Exact source byte length recorded with the digest.
        source_bytes: Option<u64>,
    },
    /// Create an empty sequence.
    CreateSequence {
        /// Stable identifier encoded as a UUID.
        id: Uuid,
        /// User-visible name.
        name: String,
    },
    /// Rename a sequence.
    RenameSequence {
        /// Sequence to rename.
        sequence_id: Uuid,
        /// New user-visible name.
        name: String,
    },
    /// Set how a source's fields are read (Interpret Footage, #652):
    /// `progressive`, `upper` or `lower`, or none for what the file says.
    SetMediaFieldOrder {
        /// Source asset to interpret.
        media_id: Uuid,
        /// The field order, or absent for what the file says.
        #[serde(default)]
        field_order: Option<String>,
    },
    /// Set the shape of a source's pixels (Interpret Footage, #656).
    SetMediaPixelAspect {
        /// Source asset to interpret.
        media_id: Uuid,
        /// The pixel aspect as `num/den`, or absent for what the file says.
        #[serde(default)]
        pixel_aspect: Option<String>,
    },
    /// Read a source at a frame rate (Interpret Footage, #668): the rate
    /// to read it at and the rate its file states, each 1 to 240 fps; with
    /// `frameRate` absent, at its own rate.
    SetMediaFrameRate {
        /// Source asset to interpret.
        media_id: Uuid,
        /// The rate to read it at, or absent for the file's own.
        #[serde(default)]
        frame_rate: Option<RationalTimeDto>,
        /// The rate the file states; needed with `frameRate`.
        #[serde(default)]
        native_frame_rate: Option<RationalTimeDto>,
    },
    /// Name a track, or clear its name with a blank `name`.
    RenameTrack {
        /// Owning sequence.
        sequence_id: Uuid,
        /// Track to name.
        track_id: Uuid,
        /// The new name; blank for none.
        name: String,
    },
    /// Copy a sequence, with everything stored for it, as a new sequence.
    DuplicateSequence {
        /// Sequence to copy.
        sequence_id: Uuid,
        /// The copy's identifier, encoded as a UUID.
        id: Uuid,
        /// The copy's user-visible name.
        name: String,
    },
    /// Make a sequence available as media, so clips can nest it.
    NestSequence {
        /// The new media asset's identifier, encoded as a UUID.
        id: Uuid,
        /// Sequence to nest.
        sequence_id: Uuid,
    },
    /// Add an adjustment layer: media with no picture whose clips apply
    /// their effects and opacity to the video tracks beneath them.
    AddAdjustmentLayer {
        /// The new media asset's identifier, encoded as a UUID.
        id: Uuid,
    },
    /// Remove a sequence with its tracks, clips, markers, titles and captions.
    DeleteSequence {
        /// Sequence to remove.
        sequence_id: Uuid,
    },
    /// Set the sequence output-pixel canvas.
    SetSequenceCanvas {
        /// Owning sequence.
        sequence_id: Uuid,
        /// Positive canvas width.
        width: u32,
        /// Positive canvas height.
        height: u32,
    },
    /// Set a sequence's exact frames per second.
    SetSequenceFrameRate {
        /// Owning sequence.
        sequence_id: Uuid,
        /// Exact positive frame rate, at most 1000 fps.
        frame_rate: RationalTimeDto,
    },
    /// Set whether a 29.97 or 59.94 fps sequence shows drop-frame timecode.
    SetSequenceTimecode {
        /// Owning sequence.
        sequence_id: Uuid,
        /// Drop-frame (`HH:MM:SS;FF`), or non-drop-frame.
        drop_frame: bool,
    },
    /// Add a named exact-time sequence marker.
    AddMarker {
        /// Owning sequence.
        sequence_id: Uuid,
        /// Stable marker identifier.
        id: Uuid,
        /// Exact sequence position.
        time: RationalTimeDto,
        /// User-visible label.
        label: String,
    },
    /// Delete a sequence marker.
    DeleteMarker {
        /// Owning sequence.
        sequence_id: Uuid,
        /// Marker identifier.
        marker_id: Uuid,
    },
    /// Add a timed text overlay.
    AddTitle {
        /// Owning sequence.
        sequence_id: Uuid,
        /// Complete title value.
        title: TitleDto,
    },
    /// Replace an existing timed text overlay.
    UpdateTitle {
        /// Owning sequence.
        sequence_id: Uuid,
        /// Complete replacement title value.
        title: TitleDto,
    },
    /// Style a title's text and place it; the default style removes it.
    SetTitleStyle {
        /// Owning sequence.
        sequence_id: Uuid,
        /// Title identifier.
        title_id: Uuid,
        /// The style; settings left out are the defaults.
        style: TitleStyleDto,
    },
    /// Animate a title, keeping the rest of its style.
    SetTitleAnimation {
        /// Owning sequence.
        sequence_id: Uuid,
        /// Title identifier.
        title_id: Uuid,
        /// The animation; parts left out do not move.
        animation: super::title_animation_dtos::TitleAnimationDto,
    },
    /// Delete a timed text overlay.
    DeleteTitle {
        /// Owning sequence.
        sequence_id: Uuid,
        /// Title identifier.
        title_id: Uuid,
    },
    /// Add a transition between adjacent clips.
    AddTransition {
        /// Owning sequence.
        sequence_id: Uuid,
        /// Stable transition ID.
        id: Uuid,
        /// Outgoing clip.
        outgoing_clip: Uuid,
        /// Incoming clip.
        incoming_clip: Uuid,
        /// Exact duration.
        duration: RationalTimeDto,
        /// Placement relative to the edit boundary. Older requests default to centered.
        #[serde(default)]
        alignment: TransitionAlignmentDto,
        /// Transition type.
        kind: TransitionKindDto,
    },
    /// Delete a transition.
    DeleteTransition {
        /// Owning sequence.
        sequence_id: Uuid,
        /// Transition ID.
        transition_id: Uuid,
    },
    /// Create an empty track.
    CreateTrack {
        /// Owning sequence.
        sequence_id: Uuid,
        /// Stable track identifier.
        id: Uuid,
        /// Track media kind.
        kind: TrackKindDto,
    },
    /// Delete a track with its clips, the transitions and links that used
    /// them, and its mix settings. Locked tracks are refused.
    DeleteTrack {
        /// Owning sequence.
        sequence_id: Uuid,
        /// Track to delete.
        track_id: Uuid,
    },
    /// Set a clip's speed (1/10 to 10, exact), and its linked partners'. The
    /// start and source range are kept, so the clip lasts `sourceDuration /
    /// speed` on the timeline; a clip in the way refuses the change.
    SetClipSpeed {
        /// Owning sequence.
        sequence_id: Uuid,
        /// Owning track.
        track_id: Uuid,
        /// Clip identifier.
        clip_id: Uuid,
        /// New speed: 1 normal, 1/2 half speed, 2 double speed.
        speed: RationalTimeDto,
    },
    /// Move a clip to another track of the same kind, keeping its identity,
    /// links, keyframes and fades.
    MoveClipToTrack {
        /// Owning sequence.
        sequence_id: Uuid,
        /// Clip identifier.
        clip_id: Uuid,
        /// Track the clip is on.
        from_track_id: Uuid,
        /// Destination track.
        to_track_id: Uuid,
        /// New sequence start.
        timeline_start: RationalTimeDto,
    },
    /// Locks or unlocks a track for future editing commands.
    SetTrackLocked {
        /// Owning sequence.
        sequence_id: Uuid,
        /// Track to update.
        track_id: Uuid,
        /// New lock state.
        locked: bool,
    },
    /// Changes whether a track stays in sync when another track's edit
    /// shifts later material.
    SetTrackSyncLock {
        /// Owning sequence.
        sequence_id: Uuid,
        /// Track to update.
        track_id: Uuid,
        /// New sync-lock state.
        sync_locked: bool,
    },
    /// Changes whether a track contributes video layers.
    SetTrackVisible {
        /// Owning sequence.
        sequence_id: Uuid,
        /// Track to update.
        track_id: Uuid,
        /// New visibility state.
        visible: bool,
    },
    /// Changes whether a track contributes audio.
    SetTrackMuted {
        /// Owning sequence.
        sequence_id: Uuid,
        /// Track to update.
        track_id: Uuid,
        /// New mute state.
        muted: bool,
    },
    /// Reorders a track within its sequence.
    ReorderTrack {
        /// Owning sequence.
        sequence_id: Uuid,
        /// Track to move.
        track_id: Uuid,
        /// Zero-based destination index.
        destination_index: usize,
    },
    /// Insert a source range on a track.
    InsertClip {
        /// Owning sequence.
        sequence_id: Uuid,
        /// Destination track.
        track_id: Uuid,
        /// Stable clip identifier.
        id: Uuid,
        /// Referenced media asset.
        media_id: Uuid,
        /// Sequence start.
        timeline_start: RationalTimeDto,
        /// Source start.
        source_start: RationalTimeDto,
        /// Positive source duration.
        source_duration: RationalTimeDto,
    },
    /// Duplicate an existing clip at a new sequence position.
    DuplicateClip {
        /// Owning sequence.
        sequence_id: Uuid,
        /// Owning track.
        track_id: Uuid,
        /// Existing clip identifier.
        clip_id: Uuid,
        /// Stable duplicate identifier.
        new_clip_id: Uuid,
        /// New sequence start.
        timeline_start: RationalTimeDto,
        /// For a linked clip: a new ID for every affected other member.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        linked_ids: Vec<LinkedClipIdDto>,
        /// For a linked clip: the ID of the group the new clips form.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        new_link_id: Option<Uuid>,
    },
    /// Move an existing clip.
    MoveClip {
        /// Owning sequence.
        sequence_id: Uuid,
        /// Owning track.
        track_id: Uuid,
        /// Clip identifier.
        clip_id: Uuid,
        /// New sequence start.
        timeline_start: RationalTimeDto,
    },
    /// Slip an existing clip's source window without changing its timeline span.
    SlipClip {
        /// Owning sequence.
        sequence_id: Uuid,
        /// Owning track.
        track_id: Uuid,
        /// Clip identifier.
        clip_id: Uuid,
        /// Exact source-time delta.
        source_delta: RationalTimeDto,
    },
    /// Roll the boundary between two adjacent clips.
    RollEdit {
        /// Owning sequence.
        sequence_id: Uuid,
        /// Owning track.
        track_id: Uuid,
        /// Clip before the boundary.
        left_clip_id: Uuid,
        /// Clip after the boundary.
        right_clip_id: Uuid,
        /// Exact boundary delta.
        delta: RationalTimeDto,
    },
    /// Slide a clip while adjusting both adjacent clips.
    SlideEdit {
        /// Owning sequence.
        sequence_id: Uuid,
        /// Owning track.
        track_id: Uuid,
        /// Clip before the selected clip.
        previous_clip_id: Uuid,
        /// Selected clip.
        clip_id: Uuid,
        /// Clip after the selected clip.
        next_clip_id: Uuid,
        /// Exact timeline delta.
        delta: RationalTimeDto,
    },
    /// Trim an existing clip.
    TrimClip {
        /// Owning sequence.
        sequence_id: Uuid,
        /// Owning track.
        track_id: Uuid,
        /// Clip identifier.
        clip_id: Uuid,
        /// New sequence start.
        timeline_start: RationalTimeDto,
        /// New source start.
        source_start: RationalTimeDto,
        /// New source duration.
        source_duration: RationalTimeDto,
    },
    /// Replace a clip's nondestructive visual transform.
    SetClipTransform {
        /// Owning sequence.
        sequence_id: Uuid,
        /// Owning track.
        track_id: Uuid,
        /// Clip identifier.
        clip_id: Uuid,
        /// Complete transform value.
        transform: ClipTransformDto,
    },
    /// Create or replace one clip-local scalar keyframe.
    SetClipKeyframe {
        /// Owning sequence.
        sequence_id: Uuid,
        /// Owning track.
        track_id: Uuid,
        /// Animated clip.
        clip_id: Uuid,
        /// Animated scalar property.
        property: AnimatedPropertyDto,
        /// Exact clip-local time.
        time: RationalTimeDto,
        /// Scalar property value.
        value: f32,
        /// Outgoing segment interpolation.
        interpolation: KeyframeInterpolationDto,
    },
    /// Delete one clip-local scalar keyframe.
    DeleteClipKeyframe {
        /// Owning sequence.
        sequence_id: Uuid,
        /// Owning track.
        track_id: Uuid,
        /// Animated clip.
        clip_id: Uuid,
        /// Animated scalar property.
        property: AnimatedPropertyDto,
        /// Exact clip-local key time.
        time: RationalTimeDto,
    },
    /// Split an existing clip.
    SplitClip {
        /// Owning sequence.
        sequence_id: Uuid,
        /// Owning track.
        track_id: Uuid,
        /// Existing left clip identifier.
        clip_id: Uuid,
        /// New right clip identifier.
        right_clip_id: Uuid,
        /// Sequence split position.
        timeline_position: RationalTimeDto,
        /// For a linked clip: a new ID for every affected other member.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        linked_ids: Vec<LinkedClipIdDto>,
        /// For a linked clip: the ID of the group the new clips form.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        new_link_id: Option<Uuid>,
    },
    /// Delete an existing clip.
    DeleteClip {
        /// Owning sequence.
        sequence_id: Uuid,
        /// Owning track.
        track_id: Uuid,
        /// Clip identifier.
        clip_id: Uuid,
    },
    /// Remove a clip and close the gap on its track.
    RippleDelete {
        /// Owning sequence.
        sequence_id: Uuid,
        /// Owning track.
        track_id: Uuid,
        /// Clip identifier.
        clip_id: Uuid,
    },
    /// Group two or more clips on distinct tracks so they edit together.
    LinkClips {
        /// Sequence that owns every member clip.
        sequence_id: Uuid,
        /// Stable identifier for the new group.
        link_id: Uuid,
        /// Distinct member clips, each on a different track.
        clip_ids: Vec<Uuid>,
    },
    /// Dissolve a link group; its clips stay on the timeline.
    UnlinkClips {
        /// Sequence that owns the group.
        sequence_id: Uuid,
        /// Group to dissolve.
        link_id: Uuid,
    },
    /// Move a multiselection, plus linked partners, by one exact delta.
    MoveClips {
        /// Owning sequence.
        sequence_id: Uuid,
        /// Distinct selected clips.
        clips: Vec<ClipRefDto>,
        /// Exact timeline delta; positive moves later.
        delta: RationalTimeDto,
    },
    /// Delete a multiselection plus linked partners, leaving gaps.
    DeleteClips {
        /// Owning sequence.
        sequence_id: Uuid,
        /// Distinct selected clips.
        clips: Vec<ClipRefDto>,
    },
    /// Ripple-delete a multiselection plus linked partners in one step; other
    /// sync-locked tracks close the same range.
    RippleDeleteClips {
        /// Owning sequence.
        sequence_id: Uuid,
        /// Distinct selected clips.
        clips: Vec<ClipRefDto>,
    },
    /// Close an empty range on a track; other sync-locked tracks close the
    /// same range.
    RippleDeleteGap {
        /// Owning sequence.
        sequence_id: Uuid,
        /// Track with the gap.
        track_id: Uuid,
        /// Exact gap start.
        start: RationalTimeDto,
        /// Exact gap end.
        end: RationalTimeDto,
    },
    /// Move one clip edge and ripple later material on unlocked tracks.
    RippleTrim {
        /// Owning sequence.
        sequence_id: Uuid,
        /// Owning track.
        track_id: Uuid,
        /// Clip to trim.
        clip_id: Uuid,
        /// Edge to move.
        edge: ClipEdgeDto,
        /// Exact edge delta; positive moves the edge later.
        delta: RationalTimeDto,
    },
    /// Split straddling clips, ripple, and place new clips at one time.
    InsertEdit {
        /// Owning sequence.
        sequence_id: Uuid,
        /// Exact edit point.
        time: RationalTimeDto,
        /// One equal-duration source range per distinct target track.
        placements: Vec<EditPlacementDto>,
        /// New right-side IDs for clips that straddle `time`.
        #[serde(default)]
        split_ids: Vec<LinkedClipIdDto>,
        /// New link IDs for split groups keeping two or more clips after `time`.
        #[serde(default)]
        split_link_ids: Vec<SplitLinkIdDto>,
        /// Optional group formed by the placed clips.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        link_id: Option<Uuid>,
    },
    /// Paste a clipboard payload in insert or overwrite mode.
    PasteClips(PasteClipsDto),
    /// Set an audio track's linear gain.
    SetTrackGain(TrackGainDto),
    /// Set an audio track's stereo pan.
    SetTrackPan(TrackPanDto),
    /// Solo or unsolo an audio track.
    SetTrackSolo(TrackSoloDto),
    /// Set stereo width and polarity on an audio track.
    SetTrackEffects(TrackEffectsDto),
    /// Set or bypass a track peak limiter.
    SetTrackLimiter(TrackLimiterDto),
    /// Replace an audio track's insert effects.
    SetTrackAudioEffects(super::TrackAudioEffectsDto),
    /// Mark a voice track, or set how a track ducks under voice tracks.
    SetTrackDucking(TrackDuckingDto),
    /// Set an audio clip's fades.
    SetClipFades(ClipFadesDto),
    /// Set a sequence's master gain.
    SetMasterGain(MasterGainDto),
    /// Mark a media file at a source time (a clip marker).
    AddClipMarker(AddClipMarkerDto),
    /// Rename a clip marker.
    RenameClipMarker(RenameClipMarkerDto),
    /// Delete a clip marker.
    DeleteClipMarker(DeleteClipMarkerDto),
    /// Colour a sequence or clip marker.
    SetMarkerColor(MarkerColorChangeDto),
    /// Sets the duration of a sequence or source marker.
    SetMarkerDuration(MarkerDurationChangeDto),
    /// Adds, replaces or clears a marker comment.
    SetMarkerComment(MarkerCommentChangeDto),
    /// Hold a video clip on one source frame, or release it.
    SetClipHold(ClipHoldDto),
    /// Add a multicam source of 2 to 9 lined-up angles.
    CreateMulticamSource(super::MulticamSourceDto),
    /// Remove a multicam source no clip uses.
    RemoveMulticamSource(super::RemoveMulticamSourceDto),
    /// Make a multicam source's sound follow the picture or stay on one
    /// angle.
    SetMulticamSound(super::MulticamSoundDto),
    /// Play an angle of a multicam source in a clip.
    SetClipAngle(super::ClipAngleChangeDto),
    /// Reshape how source time flows inside a video clip, or remove that.
    SetClipTimeRemap(ClipTimeRemapDto),
    /// Set how a video clip combines with the tracks beneath it.
    SetClipBlendMode(ClipBlendModeDto),
    /// Set how a retimed video clip makes frames between its source frames.
    SetClipFrameSampling(super::ClipFrameSamplingDto),
    /// Set whether a re-timed audio clip keeps its pitch.
    SetClipMaintainPitch(super::ClipMaintainPitchDto),
    /// Leave clips out of the picture and the mix, or bring them back.
    SetClipsEnabled(super::ClipsEnabledDto),
    /// Change a video transition's kind, direction and softness.
    SetTransitionStyle(super::TransitionStyleChangeDto),
    /// Set or clear what an audio clip holds.
    SetClipAudioType(ClipAudioTypeDto),
    /// Replace a video clip's effect stack.
    SetClipEffects(ClipEffectsDto),
    /// Replace an audio clip's effect stack.
    SetClipAudioEffects(super::ClipAudioEffectsDto),
    /// List a LUT file for LUT effects.
    AddLut(super::LutDto),
    /// List or change a plugin effect's plugin and settings.
    SetAudioPlugin(super::AudioPluginDto),
    /// Point a listed LUT at another file.
    RelinkLut(super::LutDto),
    /// Point a clip at other media and a new source start.
    SetClipSource(ClipSourceDto),
    /// Add a caption.
    AddCaption(CaptionChangeDto),
    /// Change a caption's text or timing.
    UpdateCaption(CaptionChangeDto),
    /// Remove a caption.
    DeleteCaption(CaptionDeleteDto),
    /// Replace every caption of a sequence.
    ReplaceCaptions(CaptionReplaceDto),
    /// Add an empty caption track and make it active.
    AddCaptionTrack(super::CaptionTrackAddDto),
    /// Make a caption track active.
    SelectCaptionTrack(super::CaptionTrackIndexDto),
    /// Rename a caption track.
    RenameCaptionTrack(super::CaptionTrackRenameDto),
    /// Remove a caption track and its captions.
    DeleteCaptionTrack(super::CaptionTrackIndexDto),
    /// Show a second caption track with the active one, or none.
    ShowCaptionTrackWith(super::CaptionTrackShowDto),
    /// Set or clear a caption track's language.
    SetCaptionTrackLanguage(super::CaptionTrackLanguageDto),
    /// Set or clear a sequence's caption style.
    SetCaptionStyle(super::SetCaptionStyleDto),
    /// Give a caption track its own style, or none.
    SetCaptionTrackStyle(super::SetCaptionTrackStyleDto),
    /// Replace every caption of one caption track.
    ReplaceTrackCaptions(super::CaptionTrackReplaceDto),
    /// Remove material in a range on target tracks, leaving a gap.
    LiftRange(RangeDto),
    /// Lift a range on target tracks, then close the gap under the ripple rule.
    ExtractRange(RangeDto),
    /// Replace material under a range on the target tracks, without ripple.
    OverwriteEdit {
        /// Owning sequence.
        sequence_id: Uuid,
        /// Exact start of the overwritten range.
        time: RationalTimeDto,
        /// One equal-duration source range per distinct target track.
        placements: Vec<EditPlacementDto>,
        /// New IDs for the trailing part of clips spanning the whole range.
        #[serde(default)]
        split_ids: Vec<LinkedClipIdDto>,
        /// Optional group formed by the placed clips.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        link_id: Option<Uuid>,
    },
}

/// Serialized clip edge for edge edits.
#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum ClipEdgeDto {
    /// The clip's first frame.
    Start,
    /// The clip's end.
    End,
}

impl From<ClipEdgeDto> for ClipEdge {
    fn from(value: ClipEdgeDto) -> Self {
        match value {
            ClipEdgeDto::Start => Self::Start,
            ClipEdgeDto::End => Self::End,
        }
    }
}

/// One clip addressed by its track, for multi-clip operations.
#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ClipRefDto {
    /// Track holding the clip.
    pub track_id: Uuid,
    /// Clip identifier.
    pub clip_id: Uuid,
}

impl From<ClipRefDto> for ClipRef {
    fn from(value: ClipRefDto) -> Self {
        Self {
            track_id: TrackId::from_uuid(value.track_id),
            clip_id: ClipId::from_uuid(value.clip_id),
        }
    }
}

/// The new clip ID a linked split or duplicate assigns for one member.
#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LinkedClipIdDto {
    /// Existing linked member clip.
    pub clip_id: Uuid,
    /// Caller-chosen ID for the clip created from that member.
    pub new_clip_id: Uuid,
}

impl From<LinkedClipIdDto> for LinkedClipId {
    fn from(value: LinkedClipIdDto) -> Self {
        Self {
            clip_id: ClipId::from_uuid(value.clip_id),
            new_clip_id: ClipId::from_uuid(value.new_clip_id),
        }
    }
}

/// Exact serialized time; floating-point seconds are intentionally unsupported.
#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RationalTimeDto {
    /// Signed tick count.
    pub value: i64,
    /// Positive ticks per second.
    pub timescale: u32,
}

/// Serialized clip visual transform using the approved Task 6 coordinate model.
#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ClipTransformDto {
    /// Horizontal output-pixel translation.
    pub position_x: f32,
    /// Vertical output-pixel translation.
    pub position_y: f32,
    /// Horizontal scale multiplier.
    pub scale_x: f32,
    /// Vertical scale multiplier.
    pub scale_y: f32,
    /// Clockwise rotation in degrees.
    pub rotation_degrees: f32,
    /// Normalized source-space horizontal anchor.
    pub anchor_x: f32,
    /// Normalized source-space vertical anchor.
    pub anchor_y: f32,
    /// Normalized opacity.
    pub opacity: f32,
    /// Normalized left crop.
    pub crop_left: f32,
    /// Normalized top crop.
    pub crop_top: f32,
    /// Normalized right crop.
    pub crop_right: f32,
    /// Normalized bottom crop.
    pub crop_bottom: f32,
}

/// Serialized scalar property supported by clip keyframes.
#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum AnimatedPropertyDto {
    /// Horizontal position.
    PositionX,
    /// Vertical position.
    PositionY,
    /// Horizontal scale.
    ScaleX,
    /// Vertical scale.
    ScaleY,
    /// Clockwise rotation.
    Rotation,
    /// Visual opacity.
    Opacity,
    /// Linear audio gain.
    AudioGain,
    /// A video effect setting: `{"effect": {"index": 0, "setting": 2}}`, the
    /// effect's position in the clip's stack and the setting's position in
    /// that effect's settings.
    Effect {
        /// Position in the clip's effect stack.
        index: u8,
        /// Position in the effect's settings.
        setting: u8,
    },
}

/// Serialized track kind.
#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum TrackKindDto {
    /// Visual media.
    Video,
    /// Sampled audio.
    Audio,
}

/// Serialized transition kind.
#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum TransitionKindDto {
    /// Linear cross-dissolve (video tracks).
    Dissolve,
    /// Dip through black (video tracks).
    DipToBlack,
    /// Dip through white (video tracks).
    DipToWhite,
    /// An edge crosses the frame (video tracks).
    Wipe,
    /// The incoming clip pushes the outgoing clip off (video tracks).
    Push,
    /// The incoming clip slides in over the outgoing clip (video tracks).
    Slide,
    /// Dip through a chosen colour (video tracks).
    DipToColor,
    /// A circle grows from the centre (video tracks).
    IrisRound,
    /// A rectangle grows from the centre (video tracks).
    IrisBox,
    /// A hand sweeps clockwise from 12 o'clock (video tracks).
    ClockWipe,
    /// Constant-power audio crossfade.
    ConstantPower,
    /// Linear audio crossfade.
    ConstantGain,
    /// Audio crossfade even in decibels.
    ExponentialFade,
}

/// Serialized transition placement relative to the edit boundary.
#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum TransitionAlignmentDto {
    /// Transition begins at the cut.
    StartAtCut,
    /// Transition is split exactly around the cut.
    #[default]
    Centered,
    /// Transition ends at the cut.
    EndAtCut,
}

/// Protocol validation errors returned consistently to every SDK.
#[derive(Debug, Error, Eq, PartialEq)]
pub enum ProtocolError {
    /// Caller requested an unsupported API contract.
    #[error("unsupported API version: {requested}")]
    UnsupportedApiVersion {
        /// Version supplied by the caller.
        requested: String,
    },
    /// Serialized rational time used a zero timescale.
    #[error("invalid rational time: timescale must be greater than zero")]
    InvalidTimebase,
    /// Proxy fingerprint fields were only partially supplied.
    #[error("invalid proxy fingerprint: SHA-256 and byte length must be supplied together")]
    InvalidProxyFingerprint,
    /// Sequence canvas dimensions were invalid.
    #[error("invalid sequence canvas dimensions")]
    InvalidSequenceCanvas,
    /// Recipe metadata or inputs failed validation.
    #[error("invalid recipe: {0}")]
    InvalidRecipe(RecipeError),
    /// A transition change was for an audio kind, or had a direction or
    /// softness its kind does not take, or a softness above 50 percent.
    #[error(
        "invalid transition style: direction applies to wipe, push and slide, softness (0-50) to wipe"
    )]
    InvalidTransitionStyle,
    /// A title move had an edge or unit its kind does not take, or lacked
    /// one it needs.
    #[error(
        "invalid title animation: a slide needs an edge, a typewriter a unit, and no other move takes either"
    )]
    InvalidTitleAnimation,
    /// A field order other than `progressive`, `upper` or `lower` (#652).
    #[error("invalid field order {0:?}: use progressive, upper or lower")]
    InvalidFieldOrder(String),
    /// A pixel aspect that is not `num/den` within 1:4 to 4:1.
    #[error("unknown pixel aspect {0}: use num/den, such as 4/3")]
    InvalidPixelAspect(String),
    /// A frame rate out of range, or one given without the file's own.
    #[error("frame rates must be from 1 to 240 fps, with nativeFrameRate given")]
    InvalidFrameRate,
}

impl RecipeRequest {
    /// Validates a recipe manifest and its inputs before worker startup.
    ///
    /// # Errors
    ///
    /// Returns [`ProtocolError::InvalidRecipe`] when metadata or parameters
    /// fail the recipe safety contract.
    pub fn into_execution_plan(self) -> Result<RecipeExecutionPlan, ProtocolError> {
        self.manifest
            .validate_inputs(&self.inputs)
            .map_err(ProtocolError::InvalidRecipe)?;
        let mut inputs = self.inputs;
        for (name, schema) in &self.manifest.parameters {
            if !inputs.contains_key(name)
                && let Some(default) = &schema.default
            {
                inputs.insert(name.clone(), default.clone());
            }
        }
        Ok(RecipeExecutionPlan {
            manifest: self.manifest,
            inputs,
        })
    }

    /// Authorizes requested permissions and validates inputs before planning.
    ///
    /// This is the worker-host entry point when a caller has an explicit grant
    /// set. [`Self::into_execution_plan`] remains useful for metadata-only
    /// validation tools that do not activate a recipe.
    ///
    /// # Errors
    ///
    /// Returns [`ProtocolError::InvalidRecipe`] when permissions, metadata, or
    /// inputs fail validation.
    pub fn authorize_and_plan(
        self,
        granted: &[RecipePermission],
    ) -> Result<RecipeExecutionPlan, ProtocolError> {
        self.manifest
            .authorize(granted)
            .map_err(ProtocolError::InvalidRecipe)?;
        self.into_execution_plan()
    }
}

impl Request {
    /// Validates the envelope and converts the DTO into a domain command.
    ///
    /// # Errors
    ///
    /// Returns [`ProtocolError::UnsupportedApiVersion`] when the caller's API
    /// contract is not supported.
    pub fn into_command(self) -> Result<Command, ProtocolError> {
        if self.api_version != API_VERSION {
            return Err(ProtocolError::UnsupportedApiVersion {
                requested: self.api_version,
            });
        }
        self.operation.into_command()
    }
}

impl TransactionRequest {
    /// Validates the envelope and converts every operation to a typed command.
    ///
    /// # Errors
    ///
    /// Returns [`ProtocolError::UnsupportedApiVersion`] when the caller's API
    /// contract is not supported.
    pub fn into_transaction(self) -> Result<ProtocolTransaction, ProtocolError> {
        if self.api_version != API_VERSION {
            return Err(ProtocolError::UnsupportedApiVersion {
                requested: self.api_version,
            });
        }
        Ok(ProtocolTransaction {
            label: self.label,
            expected_revision: self.expected_revision,
            dry_run: self.dry_run,
            commands: self
                .operations
                .into_iter()
                .map(Operation::into_command)
                .collect::<Result<Vec<_>, _>>()?,
        })
    }
}

impl Operation {
    #[allow(clippy::too_many_lines)]
    fn into_command(self) -> Result<Command, ProtocolError> {
        Ok(match self {
            Self::ImportMedia { id, source_path } => Command::ImportMedia {
                id: MediaAssetId::from_uuid(id),
                source_path,
            },
            Self::SetMediaProxy {
                media_id,
                proxy_path,
                source_sha256,
                source_bytes,
            } => Command::SetMediaProxy {
                media_id: MediaAssetId::from_uuid(media_id),
                proxy_path,
                source_fingerprint: match (source_sha256, source_bytes) {
                    (Some(sha256), Some(byte_length)) => Some(ProxySourceFingerprint {
                        sha256,
                        byte_length,
                    }),
                    (None, None) => None,
                    _ => {
                        return Err(ProtocolError::InvalidProxyFingerprint);
                    }
                },
            },
            Self::CreateSequence { id, name } => Command::CreateSequence {
                id: SequenceId::from_uuid(id),
                name,
            },
            Self::RenameSequence { sequence_id, name } => Command::RenameSequence {
                sequence_id: SequenceId::from_uuid(sequence_id),
                name,
            },
            Self::SetMediaFieldOrder {
                media_id,
                field_order,
            } => Command::SetMediaFieldOrder {
                media_id: MediaAssetId::from_uuid(media_id),
                field_order: field_order
                    .map(|name| {
                        prism_project::MediaFieldOrder::from_name(&name)
                            .ok_or(ProtocolError::InvalidFieldOrder(name))
                    })
                    .transpose()?,
            },
            Self::SetMediaPixelAspect {
                media_id,
                pixel_aspect,
            } => Command::SetMediaPixelAspect {
                media_id: MediaAssetId::from_uuid(media_id),
                pixel_aspect: pixel_aspect
                    .map(|name| {
                        prism_project::MediaPixelAspect::from_name(&name)
                            .ok_or(ProtocolError::InvalidPixelAspect(name))
                    })
                    .transpose()?,
            },
            Self::SetMediaFrameRate {
                media_id,
                frame_rate,
                native_frame_rate,
            } => Command::SetMediaFrameRate {
                media_id: MediaAssetId::from_uuid(media_id),
                frame_rate: frame_rate
                    .map(|assumed| {
                        let rate = |dto: RationalTimeDto| {
                            RationalTime::new(dto.value, dto.timescale)
                                .map_err(|_| ProtocolError::InvalidFrameRate)
                        };
                        let native = native_frame_rate.ok_or(ProtocolError::InvalidFrameRate)?;
                        prism_project::MediaFrameRate::new(rate(assumed)?, rate(native)?)
                            .ok_or(ProtocolError::InvalidFrameRate)
                    })
                    .transpose()?,
            },
            Self::RenameTrack {
                sequence_id,
                track_id,
                name,
            } => Command::RenameTrack {
                sequence_id: SequenceId::from_uuid(sequence_id),
                track_id: TrackId::from_uuid(track_id),
                name,
            },
            Self::DuplicateSequence {
                sequence_id,
                id,
                name,
            } => Command::DuplicateSequence {
                sequence_id: SequenceId::from_uuid(sequence_id),
                id: SequenceId::from_uuid(id),
                name,
            },
            Self::NestSequence { id, sequence_id } => Command::NestSequence {
                id: MediaAssetId::from_uuid(id),
                sequence_id: SequenceId::from_uuid(sequence_id),
            },
            Self::AddAdjustmentLayer { id } => Command::AddAdjustmentLayer {
                id: MediaAssetId::from_uuid(id),
            },
            Self::DeleteSequence { sequence_id } => Command::DeleteSequence {
                sequence_id: SequenceId::from_uuid(sequence_id),
            },
            Self::SetSequenceCanvas {
                sequence_id,
                width,
                height,
            } => Command::SetSequenceCanvas {
                sequence_id: SequenceId::from_uuid(sequence_id),
                canvas: SequenceCanvas::new(width, height)
                    .map_err(|_| ProtocolError::InvalidSequenceCanvas)?,
            },
            Self::SetSequenceFrameRate {
                sequence_id,
                frame_rate,
            } => Command::SetSequenceFrameRate {
                sequence_id: SequenceId::from_uuid(sequence_id),
                frame_rate: frame_rate.try_into()?,
            },
            Self::SetSequenceTimecode {
                sequence_id,
                drop_frame,
            } => Command::SetSequenceTimecode {
                sequence_id: SequenceId::from_uuid(sequence_id),
                drop_frame,
            },
            Self::AddMarker {
                sequence_id,
                id,
                time,
                label,
            } => Command::AddMarker {
                sequence_id: SequenceId::from_uuid(sequence_id),
                id: MarkerId::from_uuid(id),
                time: time.try_into()?,
                label,
            },
            Self::DeleteMarker {
                sequence_id,
                marker_id,
            } => Command::DeleteMarker {
                sequence_id: SequenceId::from_uuid(sequence_id),
                marker_id: MarkerId::from_uuid(marker_id),
            },
            Self::AddTitle { sequence_id, title } => Command::AddTitle {
                sequence_id: SequenceId::from_uuid(sequence_id),
                title: title.try_into()?,
            },
            Self::UpdateTitle { sequence_id, title } => Command::UpdateTitle {
                sequence_id: SequenceId::from_uuid(sequence_id),
                title: title.try_into()?,
            },
            Self::SetTitleStyle {
                sequence_id,
                title_id,
                style,
            } => Command::SetTitleStyle {
                sequence_id: SequenceId::from_uuid(sequence_id),
                title_id: TitleId::from_uuid(title_id),
                style: style.try_into()?,
            },
            Self::SetTitleAnimation {
                sequence_id,
                title_id,
                animation,
            } => Command::SetTitleAnimation {
                sequence_id: SequenceId::from_uuid(sequence_id),
                title_id: TitleId::from_uuid(title_id),
                animation: animation.try_into()?,
            },
            Self::DeleteTitle {
                sequence_id,
                title_id,
            } => Command::DeleteTitle {
                sequence_id: SequenceId::from_uuid(sequence_id),
                title_id: TitleId::from_uuid(title_id),
            },
            Self::AddTransition {
                sequence_id,
                id,
                outgoing_clip,
                incoming_clip,
                duration,
                alignment,
                kind,
            } => Command::AddTransition {
                sequence_id: SequenceId::from_uuid(sequence_id),
                id: prism_core::TransitionId::from_uuid(id),
                outgoing_clip: ClipId::from_uuid(outgoing_clip),
                incoming_clip: ClipId::from_uuid(incoming_clip),
                duration: duration.try_into()?,
                alignment: alignment.into(),
                kind: kind.into(),
            },
            Self::DeleteTransition {
                sequence_id,
                transition_id,
            } => Command::DeleteTransition {
                sequence_id: SequenceId::from_uuid(sequence_id),
                transition_id: prism_core::TransitionId::from_uuid(transition_id),
            },
            Self::CreateTrack {
                sequence_id,
                id,
                kind,
            } => Command::CreateTrack {
                sequence_id: SequenceId::from_uuid(sequence_id),
                id: TrackId::from_uuid(id),
                kind: kind.into(),
            },
            Self::DeleteTrack {
                sequence_id,
                track_id,
            } => Command::DeleteTrack {
                sequence_id: SequenceId::from_uuid(sequence_id),
                track_id: TrackId::from_uuid(track_id),
            },
            Self::SetClipSpeed {
                sequence_id,
                track_id,
                clip_id,
                speed,
            } => Command::SetClipSpeed {
                sequence_id: SequenceId::from_uuid(sequence_id),
                track_id: TrackId::from_uuid(track_id),
                clip_id: ClipId::from_uuid(clip_id),
                speed: speed.try_into()?,
            },
            Self::MoveClipToTrack {
                sequence_id,
                clip_id,
                from_track_id,
                to_track_id,
                timeline_start,
            } => Command::MoveClipToTrack {
                sequence_id: SequenceId::from_uuid(sequence_id),
                clip_id: ClipId::from_uuid(clip_id),
                from_track_id: TrackId::from_uuid(from_track_id),
                to_track_id: TrackId::from_uuid(to_track_id),
                timeline_start: timeline_start.try_into()?,
            },
            Self::SetTrackLocked {
                sequence_id,
                track_id,
                locked,
            } => Command::SetTrackLocked {
                sequence_id: SequenceId::from_uuid(sequence_id),
                track_id: TrackId::from_uuid(track_id),
                locked,
            },
            Self::SetTrackSyncLock {
                sequence_id,
                track_id,
                sync_locked,
            } => Command::SetTrackSyncLock {
                sequence_id: SequenceId::from_uuid(sequence_id),
                track_id: TrackId::from_uuid(track_id),
                sync_locked,
            },
            Self::SetTrackVisible {
                sequence_id,
                track_id,
                visible,
            } => Command::SetTrackVisible {
                sequence_id: SequenceId::from_uuid(sequence_id),
                track_id: TrackId::from_uuid(track_id),
                visible,
            },
            Self::SetTrackMuted {
                sequence_id,
                track_id,
                muted,
            } => Command::SetTrackMuted {
                sequence_id: SequenceId::from_uuid(sequence_id),
                track_id: TrackId::from_uuid(track_id),
                muted,
            },
            Self::ReorderTrack {
                sequence_id,
                track_id,
                destination_index,
            } => Command::ReorderTrack {
                sequence_id: SequenceId::from_uuid(sequence_id),
                track_id: TrackId::from_uuid(track_id),
                destination_index,
            },
            Self::InsertClip {
                sequence_id,
                track_id,
                id,
                media_id,
                timeline_start,
                source_start,
                source_duration,
            } => Command::InsertClip {
                sequence_id: SequenceId::from_uuid(sequence_id),
                track_id: TrackId::from_uuid(track_id),
                id: ClipId::from_uuid(id),
                media_id: MediaAssetId::from_uuid(media_id),
                timeline_start: timeline_start.try_into()?,
                source_start: source_start.try_into()?,
                source_duration: source_duration.try_into()?,
            },
            Self::DuplicateClip {
                sequence_id,
                track_id,
                clip_id,
                new_clip_id,
                timeline_start,
                linked_ids,
                new_link_id,
            } => Command::DuplicateClip {
                sequence_id: SequenceId::from_uuid(sequence_id),
                track_id: TrackId::from_uuid(track_id),
                clip_id: ClipId::from_uuid(clip_id),
                new_clip_id: ClipId::from_uuid(new_clip_id),
                timeline_start: timeline_start.try_into()?,
                linked_ids: linked_ids.into_iter().map(Into::into).collect(),
                new_link_id: new_link_id.map(LinkId::from_uuid),
            },
            Self::MoveClip {
                sequence_id,
                track_id,
                clip_id,
                timeline_start,
            } => Command::MoveClip {
                sequence_id: SequenceId::from_uuid(sequence_id),
                track_id: TrackId::from_uuid(track_id),
                clip_id: ClipId::from_uuid(clip_id),
                timeline_start: timeline_start.try_into()?,
            },
            Self::SlipClip {
                sequence_id,
                track_id,
                clip_id,
                source_delta,
            } => Command::SlipClip {
                sequence_id: SequenceId::from_uuid(sequence_id),
                track_id: TrackId::from_uuid(track_id),
                clip_id: ClipId::from_uuid(clip_id),
                source_delta: source_delta.try_into()?,
            },
            Self::RollEdit {
                sequence_id,
                track_id,
                left_clip_id,
                right_clip_id,
                delta,
            } => Command::RollEdit {
                sequence_id: SequenceId::from_uuid(sequence_id),
                track_id: TrackId::from_uuid(track_id),
                left_clip_id: ClipId::from_uuid(left_clip_id),
                right_clip_id: ClipId::from_uuid(right_clip_id),
                delta: delta.try_into()?,
            },
            Self::SlideEdit {
                sequence_id,
                track_id,
                previous_clip_id,
                clip_id,
                next_clip_id,
                delta,
            } => Command::SlideEdit {
                sequence_id: SequenceId::from_uuid(sequence_id),
                track_id: TrackId::from_uuid(track_id),
                previous_clip_id: ClipId::from_uuid(previous_clip_id),
                clip_id: ClipId::from_uuid(clip_id),
                next_clip_id: ClipId::from_uuid(next_clip_id),
                delta: delta.try_into()?,
            },
            Self::TrimClip {
                sequence_id,
                track_id,
                clip_id,
                timeline_start,
                source_start,
                source_duration,
            } => Command::TrimClip {
                sequence_id: SequenceId::from_uuid(sequence_id),
                track_id: TrackId::from_uuid(track_id),
                clip_id: ClipId::from_uuid(clip_id),
                timeline_start: timeline_start.try_into()?,
                source_start: source_start.try_into()?,
                source_duration: source_duration.try_into()?,
            },
            Self::SetClipTransform {
                sequence_id,
                track_id,
                clip_id,
                transform,
            } => Command::SetClipTransform {
                sequence_id: SequenceId::from_uuid(sequence_id),
                track_id: TrackId::from_uuid(track_id),
                clip_id: ClipId::from_uuid(clip_id),
                transform: transform.into(),
            },
            Self::SetClipKeyframe {
                sequence_id,
                track_id,
                clip_id,
                property,
                time,
                value,
                interpolation,
            } => Command::SetClipKeyframe {
                sequence_id: SequenceId::from_uuid(sequence_id),
                track_id: TrackId::from_uuid(track_id),
                clip_id: ClipId::from_uuid(clip_id),
                property: property.into(),
                time: time.try_into()?,
                value,
                interpolation: interpolation.into(),
            },
            Self::DeleteClipKeyframe {
                sequence_id,
                track_id,
                clip_id,
                property,
                time,
            } => Command::DeleteClipKeyframe {
                sequence_id: SequenceId::from_uuid(sequence_id),
                track_id: TrackId::from_uuid(track_id),
                clip_id: ClipId::from_uuid(clip_id),
                property: property.into(),
                time: time.try_into()?,
            },
            Self::SplitClip {
                sequence_id,
                track_id,
                clip_id,
                right_clip_id,
                timeline_position,
                linked_ids,
                new_link_id,
            } => Command::SplitClip {
                sequence_id: SequenceId::from_uuid(sequence_id),
                track_id: TrackId::from_uuid(track_id),
                clip_id: ClipId::from_uuid(clip_id),
                right_clip_id: ClipId::from_uuid(right_clip_id),
                timeline_position: timeline_position.try_into()?,
                linked_ids: linked_ids.into_iter().map(Into::into).collect(),
                new_link_id: new_link_id.map(LinkId::from_uuid),
            },
            Self::DeleteClip {
                sequence_id,
                track_id,
                clip_id,
            } => Command::DeleteClip {
                sequence_id: SequenceId::from_uuid(sequence_id),
                track_id: TrackId::from_uuid(track_id),
                clip_id: ClipId::from_uuid(clip_id),
            },
            Self::RippleDelete {
                sequence_id,
                track_id,
                clip_id,
            } => Command::RippleDelete {
                sequence_id: SequenceId::from_uuid(sequence_id),
                track_id: TrackId::from_uuid(track_id),
                clip_id: ClipId::from_uuid(clip_id),
            },
            Self::LinkClips {
                sequence_id,
                link_id,
                clip_ids,
            } => Command::LinkClips {
                sequence_id: SequenceId::from_uuid(sequence_id),
                link_id: LinkId::from_uuid(link_id),
                clip_ids: clip_ids.into_iter().map(ClipId::from_uuid).collect(),
            },
            Self::UnlinkClips {
                sequence_id,
                link_id,
            } => Command::UnlinkClips {
                sequence_id: SequenceId::from_uuid(sequence_id),
                link_id: LinkId::from_uuid(link_id),
            },
            Self::MoveClips {
                sequence_id,
                clips,
                delta,
            } => Command::MoveClips {
                sequence_id: SequenceId::from_uuid(sequence_id),
                clips: clips.into_iter().map(ClipRef::from).collect(),
                delta: delta.try_into()?,
            },
            Self::DeleteClips { sequence_id, clips } => Command::DeleteClips {
                sequence_id: SequenceId::from_uuid(sequence_id),
                clips: clips.into_iter().map(ClipRef::from).collect(),
            },
            Self::RippleDeleteClips { sequence_id, clips } => Command::RippleDeleteClips {
                sequence_id: SequenceId::from_uuid(sequence_id),
                clips: clips.into_iter().map(ClipRef::from).collect(),
            },
            Self::RippleDeleteGap {
                sequence_id,
                track_id,
                start,
                end,
            } => Command::RippleDeleteGap {
                sequence_id: SequenceId::from_uuid(sequence_id),
                track_id: TrackId::from_uuid(track_id),
                start: start.try_into()?,
                end: end.try_into()?,
            },
            Self::RippleTrim {
                sequence_id,
                track_id,
                clip_id,
                edge,
                delta,
            } => Command::RippleTrim {
                sequence_id: SequenceId::from_uuid(sequence_id),
                track_id: TrackId::from_uuid(track_id),
                clip_id: ClipId::from_uuid(clip_id),
                edge: edge.into(),
                delta: delta.try_into()?,
            },
            Self::InsertEdit {
                sequence_id,
                time,
                placements,
                split_ids,
                split_link_ids,
                link_id,
            } => Command::InsertEdit {
                sequence_id: SequenceId::from_uuid(sequence_id),
                time: time.try_into()?,
                placements: edit_dtos::placements(placements)?,
                split_ids: split_ids.into_iter().map(Into::into).collect(),
                split_link_ids: split_link_ids.into_iter().map(Into::into).collect(),
                link_id: link_id.map(LinkId::from_uuid),
            },
            Self::OverwriteEdit {
                sequence_id,
                time,
                placements,
                split_ids,
                link_id,
            } => Command::OverwriteEdit {
                sequence_id: SequenceId::from_uuid(sequence_id),
                time: time.try_into()?,
                placements: edit_dtos::placements(placements)?,
                split_ids: split_ids.into_iter().map(Into::into).collect(),
                link_id: link_id.map(LinkId::from_uuid),
            },
            Self::PasteClips(paste) => paste.into_command()?,
            Self::SetTrackGain(dto) => dto.into_command(),
            Self::SetTrackPan(dto) => dto.into_command(),
            Self::SetTrackSolo(dto) => dto.into_command(),
            Self::SetTrackEffects(dto) => dto.into_command(),
            Self::SetTrackLimiter(dto) => dto.into_command(),
            Self::SetTrackDucking(dto) => dto.into_command(),
            Self::SetClipFades(dto) => dto.into_command()?,
            Self::SetMasterGain(dto) => dto.into_command(),
            Self::AddClipMarker(dto) => dto.into_command()?,
            Self::RenameClipMarker(dto) => dto.into_command(),
            Self::DeleteClipMarker(dto) => dto.into_command(),
            Self::SetClipHold(dto) => dto.into_command()?,
            Self::CreateMulticamSource(dto) => dto.into_command()?,
            Self::RemoveMulticamSource(dto) => dto.into_command(),
            Self::SetMulticamSound(dto) => dto.into_command(),
            Self::SetClipAngle(dto) => dto.into_command(),
            Self::SetClipTimeRemap(dto) => dto.into_command()?,
            Self::SetClipBlendMode(dto) => dto.into_command(),
            Self::SetClipFrameSampling(dto) => dto.into_command(),
            Self::SetClipMaintainPitch(dto) => dto.into_command(),
            Self::SetClipsEnabled(dto) => dto.into_command(),
            Self::SetTransitionStyle(dto) => dto.into_command()?,
            Self::SetClipAudioType(dto) => dto.into_command(),
            Self::SetClipEffects(dto) => dto.into_command(),
            Self::SetClipAudioEffects(dto) => dto.into_command(),
            Self::SetTrackAudioEffects(dto) => dto.into_command(),
            Self::AddLut(dto) => dto.into_add(),
            Self::SetAudioPlugin(dto) => dto.into_command(),
            Self::RelinkLut(dto) => dto.into_relink(),
            Self::SetMarkerColor(dto) => dto.into_command(),
            Self::SetMarkerDuration(dto) => dto.into_command()?,
            Self::SetMarkerComment(dto) => dto.into_command(),
            Self::SetClipSource(dto) => dto.into_command()?,
            Self::AddCaption(dto) => dto.into_command(false)?,
            Self::UpdateCaption(dto) => dto.into_command(true)?,
            Self::DeleteCaption(dto) => dto.into_command(),
            Self::ReplaceCaptions(dto) => dto.into_command()?,
            Self::AddCaptionTrack(dto) => dto.into_command(),
            Self::SelectCaptionTrack(dto) => dto.into_command(false),
            Self::RenameCaptionTrack(dto) => dto.into_command(),
            Self::DeleteCaptionTrack(dto) => dto.into_command(true),
            Self::ShowCaptionTrackWith(dto) => dto.into_command(),
            Self::SetCaptionTrackLanguage(dto) => dto.into_command(),
            Self::SetCaptionStyle(dto) => dto.into_command(),
            Self::SetCaptionTrackStyle(dto) => dto.into_command(),
            Self::ReplaceTrackCaptions(dto) => dto.into_command()?,
            Self::LiftRange(range) => range.into_command(false)?,
            Self::ExtractRange(range) => range.into_command(true)?,
        })
    }
}

impl TryFrom<RationalTimeDto> for RationalTime {
    type Error = ProtocolError;

    fn try_from(value: RationalTimeDto) -> Result<Self, Self::Error> {
        RationalTime::new(value.value, value.timescale).map_err(|_| ProtocolError::InvalidTimebase)
    }
}

impl From<TrackKindDto> for TrackKind {
    fn from(value: TrackKindDto) -> Self {
        match value {
            TrackKindDto::Video => Self::Video,
            TrackKindDto::Audio => Self::Audio,
        }
    }
}

impl From<ClipTransformDto> for ClipTransform {
    fn from(value: ClipTransformDto) -> Self {
        Self {
            position_x: value.position_x,
            position_y: value.position_y,
            scale_x: value.scale_x,
            scale_y: value.scale_y,
            rotation_degrees: value.rotation_degrees,
            anchor_x: value.anchor_x,
            anchor_y: value.anchor_y,
            opacity: value.opacity,
            crop_left: value.crop_left,
            crop_top: value.crop_top,
            crop_right: value.crop_right,
            crop_bottom: value.crop_bottom,
        }
    }
}

impl From<AnimatedPropertyDto> for AnimatedProperty {
    fn from(value: AnimatedPropertyDto) -> Self {
        match value {
            AnimatedPropertyDto::PositionX => Self::PositionX,
            AnimatedPropertyDto::PositionY => Self::PositionY,
            AnimatedPropertyDto::ScaleX => Self::ScaleX,
            AnimatedPropertyDto::ScaleY => Self::ScaleY,
            AnimatedPropertyDto::Rotation => Self::Rotation,
            AnimatedPropertyDto::Opacity => Self::Opacity,
            AnimatedPropertyDto::AudioGain => Self::AudioGain,
            AnimatedPropertyDto::Effect { index, setting } => Self::Effect {
                effect: index,
                setting,
            },
        }
    }
}

impl From<TransitionKindDto> for prism_project::TransitionKind {
    fn from(value: TransitionKindDto) -> Self {
        match value {
            TransitionKindDto::Dissolve => Self::Dissolve,
            TransitionKindDto::DipToBlack => Self::DipToBlack,
            TransitionKindDto::DipToWhite => Self::DipToWhite,
            TransitionKindDto::Wipe => Self::Wipe,
            TransitionKindDto::Push => Self::Push,
            TransitionKindDto::Slide => Self::Slide,
            TransitionKindDto::DipToColor => Self::DipToColour,
            TransitionKindDto::IrisRound => Self::IrisRound,
            TransitionKindDto::IrisBox => Self::IrisBox,
            TransitionKindDto::ClockWipe => Self::ClockWipe,
            TransitionKindDto::ConstantPower => Self::ConstantPower,
            TransitionKindDto::ConstantGain => Self::ConstantGain,
            TransitionKindDto::ExponentialFade => Self::ExponentialFade,
        }
    }
}

impl From<prism_project::TransitionKind> for TransitionKindDto {
    fn from(value: prism_project::TransitionKind) -> Self {
        use prism_project::TransitionKind;
        match value {
            TransitionKind::Dissolve => Self::Dissolve,
            TransitionKind::DipToBlack => Self::DipToBlack,
            TransitionKind::DipToWhite => Self::DipToWhite,
            TransitionKind::Wipe => Self::Wipe,
            TransitionKind::Push => Self::Push,
            TransitionKind::Slide => Self::Slide,
            TransitionKind::DipToColour => Self::DipToColor,
            TransitionKind::IrisRound => Self::IrisRound,
            TransitionKind::IrisBox => Self::IrisBox,
            TransitionKind::ClockWipe => Self::ClockWipe,
            TransitionKind::ConstantPower => Self::ConstantPower,
            TransitionKind::ConstantGain => Self::ConstantGain,
            TransitionKind::ExponentialFade => Self::ExponentialFade,
        }
    }
}

impl From<TransitionAlignmentDto> for prism_project::TransitionAlignment {
    fn from(value: TransitionAlignmentDto) -> Self {
        match value {
            TransitionAlignmentDto::StartAtCut => Self::StartAtCut,
            TransitionAlignmentDto::Centered => Self::Centered,
            TransitionAlignmentDto::EndAtCut => Self::EndAtCut,
        }
    }
}
