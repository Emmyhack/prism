//! Typed, validated project mutations shared by every interface.

use prism_core::{
    ClipId, LinkId, MarkerId, MediaAssetId, SequenceId, TitleId, TrackId, TransitionId,
};
use prism_project::{
    AnimatedProperty, Clip, ClipLinkViolation, ClipTransform, KeyframeInterpolation, Marker,
    MediaAsset, Project, PropertyKeyframe, ProxySourceFingerprint, Sequence, SequenceCanvas, Title,
    Track, TrackKind, Transition, TransitionAlignment, TransitionKind,
};
use prism_timeline::RationalTime;
use thiserror::Error;

mod registry;

pub use registry::{CommandCategory, CommandDescriptor, CommandRegistry, UndoStrategy};

/// Mutation requests accepted by the authoritative command engine.
#[derive(Debug)]
pub enum Command {
    /// Registers a nondestructive reference to source media.
    ImportMedia {
        /// Stable asset ID.
        id: MediaAssetId,
        /// Source path selected by the user.
        source_path: String,
    },
    /// Updates the authoritative source path for an existing media asset.
    RelinkMedia {
        /// Stable asset ID.
        media_id: MediaAssetId,
        /// New source path selected by the user.
        source_path: String,
    },
    /// Sets or clears a relinked proxy path for an imported media asset.
    SetMediaProxy {
        /// Asset to update.
        media_id: MediaAssetId,
        /// New proxy path, or `None` to clear the relink.
        proxy_path: Option<String>,
        /// Source identity captured when the proxy was assigned.
        source_fingerprint: Option<ProxySourceFingerprint>,
    },
    /// Adds an empty sequence.
    CreateSequence {
        /// Stable ID selected before execution for deterministic replay.
        id: SequenceId,
        /// User-visible sequence name.
        name: String,
    },
    /// Adds a timed text overlay to a sequence.
    AddTitle {
        /// Owning sequence.
        sequence_id: SequenceId,
        /// Complete validated title value.
        title: Title,
    },
    /// Replaces an existing timed text overlay.
    UpdateTitle {
        /// Owning sequence.
        sequence_id: SequenceId,
        /// Complete replacement with the same stable identifier.
        title: Title,
    },
    /// Removes a timed text overlay.
    DeleteTitle {
        /// Owning sequence.
        sequence_id: SequenceId,
        /// Title to remove.
        title_id: TitleId,
    },
    /// Changes a sequence's exact frames-per-second setting.
    SetSequenceFrameRate {
        /// Sequence to update.
        sequence_id: SequenceId,
        /// Exact frames per second.
        frame_rate: RationalTime,
    },
    /// Changes a sequence's authoritative output-pixel canvas.
    SetSequenceCanvas {
        /// Sequence to update.
        sequence_id: SequenceId,
        /// New validated canvas.
        canvas: SequenceCanvas,
    },
    /// Adds a named exact-time marker to a sequence.
    AddMarker {
        /// Owning sequence.
        sequence_id: SequenceId,
        /// Stable marker identifier.
        id: MarkerId,
        /// Exact sequence position.
        time: RationalTime,
        /// User-visible marker label.
        label: String,
    },
    /// Removes a marker from a sequence.
    DeleteMarker {
        /// Owning sequence.
        sequence_id: SequenceId,
        /// Marker to remove.
        marker_id: MarkerId,
    },
    /// Adds a transition between adjacent clips.
    AddTransition {
        /// Owning sequence.
        sequence_id: SequenceId,
        /// Stable transition identifier.
        id: TransitionId,
        /// Outgoing clip.
        outgoing_clip: ClipId,
        /// Incoming clip.
        incoming_clip: ClipId,
        /// Exact overlap duration.
        duration: RationalTime,
        /// Placement of the overlap relative to the edit boundary.
        alignment: TransitionAlignment,
        /// Transition operation.
        kind: TransitionKind,
    },
    /// Removes a sequence transition.
    DeleteTransition {
        /// Owning sequence.
        sequence_id: SequenceId,
        /// Transition to remove.
        transition_id: TransitionId,
    },
    /// Adds a track to an existing sequence.
    CreateTrack {
        /// Owning sequence.
        sequence_id: SequenceId,
        /// Stable track ID.
        id: TrackId,
        /// Accepted media kind.
        kind: TrackKind,
    },
    /// Removes a track with its clips, the transitions and links that use
    /// those clips, and its mix settings. Locked tracks are refused.
    DeleteTrack {
        /// Owning sequence.
        sequence_id: SequenceId,
        /// Track to remove.
        track_id: TrackId,
    },
    /// Moves a clip to another track of the same kind, keeping its ID, links,
    /// keyframes and fades. Transitions that used it are removed, since they
    /// join neighbours on one track.
    MoveClipToTrack {
        /// Owning sequence.
        sequence_id: SequenceId,
        /// Clip to move.
        clip_id: ClipId,
        /// Track it is on now.
        from_track_id: TrackId,
        /// Destination track.
        to_track_id: TrackId,
        /// New start in sequence time.
        timeline_start: RationalTime,
    },
    /// Changes whether a track accepts editing mutations.
    SetTrackLocked {
        /// Owning sequence.
        sequence_id: SequenceId,
        /// Track to lock or unlock.
        track_id: TrackId,
        /// New lock state.
        locked: bool,
    },
    /// Changes whether a track contributes video layers.
    SetTrackVisible {
        /// Owning sequence.
        sequence_id: SequenceId,
        /// Track to update.
        track_id: TrackId,
        /// New visibility state.
        visible: bool,
    },
    /// Changes an audio mix control (Task 8).
    Audio(AudioCommand),
    /// Changes whether a track contributes audio.
    SetTrackMuted {
        /// Owning sequence.
        sequence_id: SequenceId,
        /// Track to update.
        track_id: TrackId,
        /// New mute state.
        muted: bool,
    },
    /// Moves a track to another position in its sequence's ordered track list.
    ReorderTrack {
        /// Owning sequence.
        sequence_id: SequenceId,
        /// Track to move.
        track_id: TrackId,
        /// Zero-based destination index.
        destination_index: usize,
    },
    /// Places a source range on a track at normal speed.
    InsertClip {
        /// Owning sequence.
        sequence_id: SequenceId,
        /// Destination track.
        track_id: TrackId,
        /// Stable clip ID.
        id: ClipId,
        /// Referenced media asset.
        media_id: MediaAssetId,
        /// Start in sequence time.
        timeline_start: RationalTime,
        /// Start in source time.
        source_start: RationalTime,
        /// Positive source duration.
        source_duration: RationalTime,
    },
    /// Duplicates a clip's source range at a new timeline position.
    DuplicateClip {
        /// Owning sequence.
        sequence_id: SequenceId,
        /// Owning track.
        track_id: TrackId,
        /// Existing clip to duplicate.
        clip_id: ClipId,
        /// Stable ID assigned to the duplicate.
        new_clip_id: ClipId,
        /// New sequence position for the duplicate.
        timeline_start: RationalTime,
        /// For a linked clip: a new ID for every other member of its group.
        linked_ids: Vec<LinkedClipId>,
        /// For a linked clip: the ID of the group the duplicates form.
        new_link_id: Option<LinkId>,
    },
    /// Moves a clip on its current track.
    MoveClip {
        /// Owning sequence.
        sequence_id: SequenceId,
        /// Owning track.
        track_id: TrackId,
        /// Clip to move.
        clip_id: ClipId,
        /// New start in sequence time.
        timeline_start: RationalTime,
    },
    /// Changes the source range while preserving a clip's timeline placement.
    SlipClip {
        /// Owning sequence.
        sequence_id: SequenceId,
        /// Owning track.
        track_id: TrackId,
        /// Clip to slip.
        clip_id: ClipId,
        /// Exact source-time delta; positive advances the source window.
        source_delta: RationalTime,
    },
    /// Moves the boundary between two adjacent clips while preserving their
    /// combined timeline span.
    RollEdit {
        /// Owning sequence.
        sequence_id: SequenceId,
        /// Owning track.
        track_id: TrackId,
        /// Clip immediately before the edit point.
        left_clip_id: ClipId,
        /// Clip immediately after the edit point.
        right_clip_id: ClipId,
        /// Exact boundary delta; positive extends the left clip.
        delta: RationalTime,
    },
    /// Slides a clip while preserving its duration and adjusting both neighbors.
    SlideEdit {
        /// Owning sequence.
        sequence_id: SequenceId,
        /// Owning track.
        track_id: TrackId,
        /// Clip immediately before the selected clip.
        previous_clip_id: ClipId,
        /// Clip being moved.
        clip_id: ClipId,
        /// Clip immediately after the selected clip.
        next_clip_id: ClipId,
        /// Exact timeline delta; positive moves the selected clip later.
        delta: RationalTime,
    },
    /// Replaces a clip's sequence placement and source range.
    TrimClip {
        /// Owning sequence.
        sequence_id: SequenceId,
        /// Owning track.
        track_id: TrackId,
        /// Clip to trim.
        clip_id: ClipId,
        /// New start in sequence time.
        timeline_start: RationalTime,
        /// New start in source time.
        source_start: RationalTime,
        /// New positive source duration.
        source_duration: RationalTime,
    },
    /// Replaces a clip's nondestructive visual transform.
    SetClipTransform {
        /// Owning sequence.
        sequence_id: SequenceId,
        /// Owning track.
        track_id: TrackId,
        /// Clip to update.
        clip_id: ClipId,
        /// Complete validated transform value.
        transform: ClipTransform,
    },
    /// Creates or replaces one clip-local scalar property keyframe.
    SetClipKeyframe {
        /// Owning sequence.
        sequence_id: SequenceId,
        /// Owning track.
        track_id: TrackId,
        /// Clip to animate.
        clip_id: ClipId,
        /// Scalar property to animate.
        property: AnimatedProperty,
        /// Exact clip-local time.
        time: RationalTime,
        /// Property value at this time.
        value: f32,
        /// Interpolation from this keyframe to the next.
        interpolation: KeyframeInterpolation,
    },
    /// Deletes one clip-local scalar property keyframe.
    DeleteClipKeyframe {
        /// Owning sequence.
        sequence_id: SequenceId,
        /// Owning track.
        track_id: TrackId,
        /// Clip whose keyframe is removed.
        clip_id: ClipId,
        /// Keyed property.
        property: AnimatedProperty,
        /// Exact clip-local key time.
        time: RationalTime,
    },
    /// Splits one clip into adjacent left and right clips.
    SplitClip {
        /// Owning sequence.
        sequence_id: SequenceId,
        /// Owning track.
        track_id: TrackId,
        /// Existing clip retained for the left side.
        clip_id: ClipId,
        /// Stable ID assigned to the new right side.
        right_clip_id: ClipId,
        /// Exact split position in sequence time.
        timeline_position: RationalTime,
        /// For a linked clip: a new right-side ID for every other member that
        /// strictly contains the split position.
        linked_ids: Vec<LinkedClipId>,
        /// For a linked clip: the ID of the right-hand group, required exactly
        /// when two or more clips end up on the right of the split.
        new_link_id: Option<LinkId>,
    },
    /// Removes a clip from a track.
    DeleteClip {
        /// Owning sequence.
        sequence_id: SequenceId,
        /// Owning track.
        track_id: TrackId,
        /// Clip to remove.
        clip_id: ClipId,
    },
    /// Removes a clip and closes the resulting gap on its track.
    RippleDelete {
        /// Owning sequence.
        sequence_id: SequenceId,
        /// Owning track.
        track_id: TrackId,
        /// Clip to remove.
        clip_id: ClipId,
    },
    /// Groups two or more clips on distinct tracks so they edit together.
    LinkClips {
        /// Sequence that owns every member clip.
        sequence_id: SequenceId,
        /// Stable ID assigned to the new group.
        link_id: LinkId,
        /// Distinct member clips, each on a different track.
        clip_ids: Vec<ClipId>,
    },
    /// Dissolves a link group; its clips stay on the timeline unchanged.
    UnlinkClips {
        /// Sequence that owns the group.
        sequence_id: SequenceId,
        /// Group to dissolve.
        link_id: LinkId,
    },
    /// Moves a multiselection, plus linked partners, by one exact delta on
    /// their own tracks, validated against the final layout.
    MoveClips {
        /// Owning sequence.
        sequence_id: SequenceId,
        /// Distinct selected clips.
        clips: Vec<ClipRef>,
        /// Exact timeline delta; positive moves later.
        delta: RationalTime,
    },
    /// Deletes a multiselection plus linked partners, leaving gaps.
    DeleteClips {
        /// Owning sequence.
        sequence_id: SequenceId,
        /// Distinct selected clips.
        clips: Vec<ClipRef>,
    },
    /// Moves one clip edge by an exact delta and shifts material at or after
    /// the clip's end on every unlocked track, plus markers and titles, by the
    /// change in the clip's duration.
    RippleTrim {
        /// Owning sequence.
        sequence_id: SequenceId,
        /// Owning track.
        track_id: TrackId,
        /// Clip to trim.
        clip_id: ClipId,
        /// Edge to move.
        edge: ClipEdge,
        /// Exact edge delta; positive moves the edge later.
        delta: RationalTime,
    },
    /// Splits clips straddling `time` on unlocked tracks, ripples later
    /// material by the placement duration and places new clips at `time`.
    InsertEdit {
        /// Owning sequence.
        sequence_id: SequenceId,
        /// Exact edit point.
        time: RationalTime,
        /// One equal-duration source range per distinct target track.
        placements: Vec<EditPlacement>,
        /// A new right-side ID for every clip on an unlocked track that
        /// strictly contains `time`.
        split_ids: Vec<LinkedClipId>,
        /// A new link ID for every split group whose right side keeps two or
        /// more clips.
        split_link_ids: Vec<SplitLinkId>,
        /// Optional group formed by the placed clips.
        link_id: Option<LinkId>,
    },
    /// Replaces material under [`time`, `time + duration`) on the target
    /// tracks with new clips, without rippling.
    OverwriteEdit {
        /// Owning sequence.
        sequence_id: SequenceId,
        /// Exact start of the overwritten range.
        time: RationalTime,
        /// One equal-duration source range per distinct target track.
        placements: Vec<EditPlacement>,
        /// A new ID for the trailing part of every target-track clip that
        /// spans the whole range.
        split_ids: Vec<LinkedClipId>,
        /// Optional group formed by the placed clips.
        link_id: Option<LinkId>,
    },
    /// Removes material in [`start`, `end`) on the target tracks, leaving a gap.
    LiftRange {
        /// Owning sequence.
        sequence_id: SequenceId,
        /// Distinct unlocked target tracks.
        track_ids: Vec<TrackId>,
        /// Exact range start.
        start: RationalTime,
        /// Exact range end, after `start`.
        end: RationalTime,
        /// A new ID for the trailing part of every target-track clip that
        /// spans the whole range.
        split_ids: Vec<LinkedClipId>,
    },
    /// Lifts [`start`, `end`) on the target tracks, then closes the gap under
    /// the ripple rule.
    ExtractRange {
        /// Owning sequence.
        sequence_id: SequenceId,
        /// Distinct unlocked target tracks.
        track_ids: Vec<TrackId>,
        /// Exact range start.
        start: RationalTime,
        /// Exact range end, after `start`.
        end: RationalTime,
        /// A new ID for the trailing part of every target-track clip that
        /// spans the whole range.
        split_ids: Vec<LinkedClipId>,
    },
    /// Pastes a clipboard payload at `time`, from `base_track_id` down.
    PasteClips {
        /// Owning sequence.
        sequence_id: SequenceId,
        /// Payload produced by [`copy_clips`].
        payload: ClipboardPayload,
        /// Exact time of the earliest pasted clip.
        time: RationalTime,
        /// Target for payload track offset zero.
        base_track_id: TrackId,
        /// Insert (split and ripple) or overwrite.
        mode: PasteMode,
        /// A new ID for every payload clip.
        clip_ids: Vec<LinkedClipId>,
        /// A new ID for every payload link.
        link_ids: Vec<SplitLinkId>,
        /// IDs for clips the paste splits, as in insert and overwrite edits.
        split_ids: Vec<LinkedClipId>,
        /// Insert mode only: right-hand group IDs for split link groups.
        split_link_ids: Vec<SplitLinkId>,
    },
}

/// One clip addressed by its track, as used by multi-clip commands.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ClipRef {
    /// Track holding the clip.
    pub track_id: TrackId,
    /// Clip identifier.
    pub clip_id: ClipId,
}

/// Event emitted only after a successful state transition.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Event {
    /// Media was registered.
    MediaImported {
        /// Imported asset.
        id: MediaAssetId,
    },
    /// A media asset's source path changed through an explicit relink.
    MediaRelinked {
        /// Updated asset identifier.
        id: MediaAssetId,
    },
    /// A media asset's proxy path changed.
    MediaProxyUpdated {
        /// Updated asset identifier.
        id: MediaAssetId,
    },
    /// A sequence was created.
    SequenceCreated {
        /// Created sequence.
        id: SequenceId,
    },
    /// A title was added.
    TitleAdded {
        /// Owning sequence.
        sequence_id: SequenceId,
        /// Added title.
        id: TitleId,
    },
    /// A title was updated.
    TitleUpdated {
        /// Owning sequence.
        sequence_id: SequenceId,
        /// Updated title.
        id: TitleId,
    },
    /// A title was removed.
    TitleDeleted {
        /// Owning sequence.
        sequence_id: SequenceId,
        /// Removed title.
        id: TitleId,
    },
    /// A sequence frame-rate setting changed.
    SequenceFrameRateChanged {
        /// Updated sequence.
        sequence_id: SequenceId,
        /// New exact frames per second.
        frame_rate: RationalTime,
    },
    /// A sequence output-pixel canvas changed.
    SequenceCanvasChanged {
        /// Updated sequence.
        sequence_id: SequenceId,
        /// New canvas.
        canvas: SequenceCanvas,
    },
    /// A marker was added.
    MarkerAdded {
        /// Owning sequence.
        sequence_id: SequenceId,
        /// Added marker identifier.
        id: MarkerId,
    },
    /// A marker was removed.
    MarkerDeleted {
        /// Owning sequence.
        sequence_id: SequenceId,
        /// Removed marker identifier.
        id: MarkerId,
    },
    /// A transition was added.
    TransitionAdded {
        /// Owning sequence.
        sequence_id: SequenceId,
        /// Added transition identifier.
        id: TransitionId,
    },
    /// A transition was removed.
    TransitionDeleted {
        /// Owning sequence.
        sequence_id: SequenceId,
        /// Removed transition identifier.
        id: TransitionId,
    },
    /// A track was deleted with its clips.
    TrackDeleted {
        /// Owning sequence.
        sequence_id: SequenceId,
        /// Deleted track.
        id: TrackId,
        /// Clips removed with it.
        clip_count: usize,
    },
    /// A track was created.
    TrackCreated {
        /// Owning sequence.
        sequence_id: SequenceId,
        /// Created track.
        id: TrackId,
    },
    /// A track lock state changed.
    TrackLockChanged {
        /// Track whose lock state changed.
        track_id: TrackId,
        /// New lock state.
        locked: bool,
    },
    /// A track visibility state changed.
    TrackVisibilityChanged {
        /// Track whose visibility changed.
        track_id: TrackId,
        /// New visibility state.
        visible: bool,
    },
    /// An audio mix control changed.
    AudioChanged(AudioEvent),
    /// A track mute state changed.
    TrackMuteChanged {
        /// Track whose mute state changed.
        track_id: TrackId,
        /// New mute state.
        muted: bool,
    },
    /// A track changed position within its sequence.
    TrackReordered {
        /// Owning sequence.
        sequence_id: SequenceId,
        /// Track that moved.
        track_id: TrackId,
        /// New zero-based index.
        destination_index: usize,
    },
    /// A clip was inserted.
    ClipInserted {
        /// Owning track.
        track_id: TrackId,
        /// Inserted clip.
        id: ClipId,
    },
    /// A clip was duplicated.
    ClipDuplicated {
        /// Original clip identifier.
        source_id: ClipId,
        /// New duplicate identifier.
        id: ClipId,
    },
    /// A clip moved to another track.
    ClipMovedToTrack {
        /// Moved clip.
        id: ClipId,
        /// Destination track.
        track_id: TrackId,
        /// New start time.
        timeline_start: RationalTime,
    },
    /// A clip was moved.
    ClipMoved {
        /// Moved clip.
        id: ClipId,
        /// New start time.
        timeline_start: RationalTime,
    },
    /// A clip range was trimmed.
    ClipTrimmed {
        /// Trimmed clip.
        id: ClipId,
    },
    /// A clip visual transform changed.
    ClipTransformChanged {
        /// Updated clip.
        id: ClipId,
    },
    /// A clip property keyframe was created or replaced.
    ClipKeyframeSet {
        /// Animated clip.
        id: ClipId,
        /// Animated property.
        property: AnimatedProperty,
        /// Exact clip-local key time.
        time: RationalTime,
    },
    /// A clip property keyframe was removed.
    ClipKeyframeDeleted {
        /// Animated clip.
        id: ClipId,
        /// Animated property.
        property: AnimatedProperty,
        /// Exact clip-local key time.
        time: RationalTime,
    },
    /// One clip was divided into two adjacent clips.
    ClipSplit {
        /// Existing left clip.
        left_id: ClipId,
        /// New right clip.
        right_id: ClipId,
    },
    /// A clip was removed.
    ClipDeleted {
        /// Removed clip.
        id: ClipId,
    },
    /// A clip was removed and later clips shifted left by its duration.
    ClipRippleDeleted {
        /// Removed clip.
        id: ClipId,
        /// Number of clips shifted.
        shifted_count: usize,
    },
    /// A clip's source window was slipped without changing its timeline span.
    ClipSlipped {
        /// Slipped clip identifier.
        id: ClipId,
    },
    /// An adjacent clip boundary was rolled.
    ClipsRolled {
        /// Clip before the edit point.
        left_clip_id: ClipId,
        /// Clip after the edit point.
        right_clip_id: ClipId,
    },
    /// A clip and its two adjacent neighbors were slid.
    ClipsSlid {
        /// Selected clip identifier.
        id: ClipId,
    },
    /// A link group was created.
    ClipsLinked {
        /// New group identifier.
        id: LinkId,
        /// Number of member clips.
        clip_count: usize,
    },
    /// A link group was dissolved.
    ClipsUnlinked {
        /// Dissolved group identifier.
        id: LinkId,
    },
    /// A multiselection moved, including linked partners.
    ClipsMoved {
        /// Number of clips moved.
        count: usize,
        /// Exact delta applied.
        delta: RationalTime,
    },
    /// A multiselection was deleted, including linked partners.
    ClipsDeleted {
        /// Number of clips deleted.
        count: usize,
    },
    /// A clip edge was ripple-trimmed.
    ClipRippleTrimmed {
        /// Trimmed clip.
        id: ClipId,
        /// Exact shift applied to later material.
        shift: RationalTime,
    },
    /// An insert edit placed clips and rippled later material.
    ClipsInserted {
        /// Number of clips placed.
        count: usize,
        /// Exact shift applied to later material.
        shift: RationalTime,
    },
    /// An overwrite edit placed clips over existing material.
    ClipsOverwritten {
        /// Number of clips placed.
        count: usize,
    },
    /// A range was lifted from target tracks, leaving a gap.
    RangeLifted {
        /// Number of target tracks.
        track_count: usize,
    },
    /// A clipboard payload was pasted.
    ClipsPasted {
        /// Number of clips pasted.
        count: usize,
    },
    /// A range was extracted and later material moved earlier.
    RangeExtracted {
        /// Number of target tracks.
        track_count: usize,
        /// Exact (negative) shift applied to later material.
        shift: RationalTime,
    },
}

/// Structured command failure.
#[derive(Debug, Error, Eq, PartialEq)]
pub enum CommandError {
    /// The command is unavailable in the current project context.
    #[error("command is disabled in the current context: {command}")]
    Disabled {
        /// Stable command identifier.
        command: &'static str,
    },
    /// User-provided text failed validation.
    #[error("{field} must not be empty")]
    EmptyField {
        /// Invalid field name.
        field: &'static str,
    },
    /// A proxy mutation supplied an invalid or inconsistent source fingerprint.
    #[error("proxy source fingerprint must be a non-empty lowercase SHA-256 identity")]
    InvalidProxyFingerprint,
    /// An audio mix control is out of range or targets the wrong object.
    #[error("invalid audio control: {0}")]
    InvalidAudio(&'static str),
    /// A transaction must contain at least one mutation.
    #[error("transaction must contain at least one command")]
    EmptyTransaction,
    /// Caller based its transaction on stale project state.
    #[error("revision conflict: expected {expected}, actual {actual}")]
    RevisionConflict {
        /// Revision observed by the caller.
        expected: u64,
        /// Current project revision.
        actual: u64,
    },
    /// An ID was not found in current project state.
    #[error("sequence not found")]
    SequenceNotFound,
    /// A track ID was not found.
    #[error("track not found")]
    TrackNotFound,
    /// A marker ID was not found.
    #[error("marker not found")]
    MarkerNotFound,
    /// A transition ID was not found.
    #[error("transition not found")]
    TransitionNotFound,
    /// A title ID was not found.
    #[error("title not found")]
    TitleNotFound,
    /// A track destination index was outside the sequence's current range.
    #[error("track destination index is out of range")]
    InvalidTrackIndex,
    /// A clip ID was not found.
    #[error("clip not found")]
    ClipNotFound,
    /// A media asset ID was not found.
    #[error("media asset not found")]
    MediaNotFound,
    /// A locked track rejected a mutation.
    #[error("track is locked")]
    TrackLocked,
    /// A time or duration was outside its valid range.
    #[error("{field} must be {constraint}")]
    InvalidTime {
        /// Invalid field name.
        field: &'static str,
        /// Required range description.
        constraint: &'static str,
    },
    /// A clip visual transform contained non-finite or out-of-range values.
    #[error("clip transform contains invalid values")]
    InvalidClipTransform,
    /// A keyframe time, value, or property/track combination is invalid.
    #[error("clip keyframe contains invalid values")]
    InvalidKeyframe,
    /// No keyframe exists for the requested property and exact time.
    #[error("clip keyframe not found")]
    KeyframeNotFound,
    /// A title contained invalid text, timing, typography, or colors.
    #[error("title contains invalid values")]
    InvalidTitle,
    /// Two clips would occupy intersecting ranges on one track.
    #[error("clip overlaps another clip on the track")]
    ClipOverlap,
    /// Transition clips are not adjacent or the duration exceeds a clip.
    #[error("transition clips must be adjacent and contain the transition duration")]
    InvalidTransition,
    /// A stable ID already exists.
    #[error("object identifier already exists")]
    DuplicateId,
    /// The link group does not exist in the sequence.
    #[error("link not found")]
    LinkNotFound,
    /// A linked split or duplicate did not name exactly one new clip ID per
    /// affected member, or a new link ID was missing or unexpected.
    #[error(
        "linked edit needs one new clip ID per affected linked clip, and a new link ID exactly when a new group forms"
    )]
    LinkedIdsMismatch,
    /// A clipboard payload has an unsupported version or invalid contents.
    #[error("clipboard payload is invalid or from an unsupported version")]
    InvalidClipboard,
    /// A clip cannot move to a track of the other kind.
    #[error("video clips stay on video tracks and audio clips on audio tracks")]
    TrackKindMismatch,
    /// A paste target track is missing or of a different kind.
    #[error("paste target track kind does not match the copied clip")]
    PasteTrackMismatch,
    /// The requested link group violates the link contract.
    #[error("invalid link: {0}")]
    InvalidLink(ClipLinkViolation),
    /// The same source path is already referenced by the project.
    #[error("media source path is already imported")]
    DuplicateMediaPath,
    /// A project invariant prevented the commit.
    #[error("project could not commit: {0}")]
    Commit(String),
    /// Staged state failed authoritative domain validation.
    #[error("project invariant failed: {0}")]
    Invariant(String),
}

/// Executes commands atomically against project state.
#[derive(Debug, Default)]
pub struct CommandEngine;

impl CommandEngine {
    /// Validates and applies one command.
    ///
    /// # Errors
    ///
    /// Returns [`CommandError`] when validation fails or the project cannot
    /// commit. Rejected validation does not mutate state or emit events.
    pub fn execute(project: &mut Project, command: Command) -> Result<Vec<Event>, CommandError> {
        Ok(Self::execute_transaction(project, "Edit", vec![command])?.events)
    }

    /// Validates and commits a batch as one revision.
    ///
    /// # Errors
    ///
    /// Returns [`CommandError`] if any command fails. The original project is
    /// unchanged and no events are returned when a batch fails.
    pub fn execute_transaction(
        project: &mut Project,
        label: impl Into<String>,
        commands: Vec<Command>,
    ) -> Result<TransactionOutcome, CommandError> {
        let revision = project.revision();
        Self::execute_transaction_at_revision(project, revision, label, commands)
    }

    /// Commits a batch only if the project still has the expected revision.
    ///
    /// # Errors
    ///
    /// Returns [`CommandError::RevisionConflict`] for stale callers, or another
    /// [`CommandError`] when validation fails. No failure mutates the project.
    pub fn execute_transaction_at_revision(
        project: &mut Project,
        expected_revision: u64,
        label: impl Into<String>,
        commands: Vec<Command>,
    ) -> Result<TransactionOutcome, CommandError> {
        if project.revision() != expected_revision {
            return Err(CommandError::RevisionConflict {
                expected: expected_revision,
                actual: project.revision(),
            });
        }
        let label = label.into();
        if label.trim().is_empty() {
            return Err(CommandError::EmptyField { field: "label" });
        }
        if commands.is_empty() {
            return Err(CommandError::EmptyTransaction);
        }
        let mut staged = project.clone();
        staged
            .commit_revision()
            .map_err(|error| CommandError::Commit(error.to_string()))?;
        let mut events = Vec::with_capacity(commands.len());
        for command in commands {
            events.push(Self::apply(&mut staged, command)?);
        }
        staged.retain_live_clip_audio();
        staged
            .validate()
            .map_err(|error| CommandError::Invariant(error.to_string()))?;
        let previous = std::mem::replace(project, staged);
        let expected_revision = project.revision();
        Ok(TransactionOutcome {
            events,
            undo: UndoRecord {
                label,
                previous,
                expected_revision,
            },
        })
    }

    /// Validates a batch and returns its planned events without committing.
    ///
    /// # Errors
    ///
    /// Returns [`CommandError`] if any command would fail. The supplied project
    /// is never mutated.
    pub fn validate_transaction(
        project: &Project,
        commands: Vec<Command>,
    ) -> Result<Vec<Event>, CommandError> {
        if commands.is_empty() {
            return Err(CommandError::EmptyTransaction);
        }
        let mut staged = project.clone();
        let events = commands
            .into_iter()
            .map(|command| Self::apply(&mut staged, command))
            .collect::<Result<Vec<_>, _>>()?;
        staged.retain_live_clip_audio();
        staged
            .validate()
            .map_err(|error| CommandError::Invariant(error.to_string()))?;
        Ok(events)
    }

    #[allow(clippy::too_many_lines)]
    fn apply(project: &mut Project, command: Command) -> Result<Event, CommandError> {
        match command {
            Command::ImportMedia { id, source_path } => import_media(project, id, source_path),
            Command::RelinkMedia {
                media_id,
                source_path,
            } => relink_media(project, media_id, source_path),
            Command::SetMediaProxy {
                media_id,
                proxy_path,
                source_fingerprint,
            } => set_media_proxy(project, media_id, proxy_path, source_fingerprint),
            Command::CreateSequence { id, name } => create_sequence(project, id, name),
            Command::AddTitle { sequence_id, title } => add_title(project, sequence_id, title),
            Command::UpdateTitle { sequence_id, title } => {
                update_title(project, sequence_id, title)
            }
            Command::DeleteTitle {
                sequence_id,
                title_id,
            } => delete_title(project, sequence_id, title_id),
            Command::SetSequenceFrameRate {
                sequence_id,
                frame_rate,
            } => set_sequence_frame_rate(project, sequence_id, frame_rate),
            Command::SetSequenceCanvas {
                sequence_id,
                canvas,
            } => set_sequence_canvas(project, sequence_id, canvas),
            Command::AddMarker {
                sequence_id,
                id,
                time,
                label,
            } => add_marker(project, sequence_id, id, time, label),
            Command::DeleteMarker {
                sequence_id,
                marker_id,
            } => delete_marker(project, sequence_id, marker_id),
            Command::AddTransition {
                sequence_id,
                id,
                outgoing_clip,
                incoming_clip,
                duration,
                alignment,
                kind,
            } => add_transition(
                project,
                sequence_id,
                Transition {
                    id,
                    outgoing_clip,
                    incoming_clip,
                    duration,
                    alignment,
                    kind,
                },
            ),
            Command::DeleteTransition {
                sequence_id,
                transition_id,
            } => delete_transition(project, sequence_id, transition_id),
            Command::CreateTrack {
                sequence_id,
                id,
                kind,
            } => create_track(project, sequence_id, id, kind),
            Command::DeleteTrack {
                sequence_id,
                track_id,
            } => tracks::delete_track(project, sequence_id, track_id),
            Command::MoveClipToTrack {
                sequence_id,
                clip_id,
                from_track_id,
                to_track_id,
                timeline_start,
            } => tracks::move_clip_to_track(
                project,
                &tracks::TrackMove {
                    sequence_id,
                    clip_id,
                    from_track_id,
                    to_track_id,
                    timeline_start,
                },
            ),
            Command::SetTrackLocked {
                sequence_id,
                track_id,
                locked,
            } => set_track_locked(project, sequence_id, track_id, locked),
            Command::SetTrackVisible {
                sequence_id,
                track_id,
                visible,
            } => set_track_visible(project, sequence_id, track_id, visible),
            Command::Audio(command) => audio::apply(project, command),
            Command::SetTrackMuted {
                sequence_id,
                track_id,
                muted,
            } => set_track_muted(project, sequence_id, track_id, muted),
            Command::ReorderTrack {
                sequence_id,
                track_id,
                destination_index,
            } => reorder_track(project, sequence_id, track_id, destination_index),
            Command::InsertClip {
                sequence_id,
                track_id,
                id,
                media_id,
                timeline_start,
                source_start,
                source_duration,
            } => insert_clip(
                project,
                ClipLocation {
                    sequence_id,
                    track_id,
                    id,
                    media_id,
                    timeline_start,
                    source_start,
                    source_duration,
                },
            ),
            Command::DuplicateClip {
                sequence_id,
                track_id,
                clip_id,
                new_clip_id,
                timeline_start,
                linked_ids,
                new_link_id,
            } => duplicate_linked(
                project,
                sequence_id,
                track_id,
                clip_id,
                new_clip_id,
                timeline_start,
                &linked_ids,
                new_link_id,
            ),
            Command::MoveClip {
                sequence_id,
                track_id,
                clip_id,
                timeline_start,
            } => move_linked(project, sequence_id, track_id, clip_id, timeline_start),
            Command::SlipClip {
                sequence_id,
                track_id,
                clip_id,
                source_delta,
            } => slip_clip(project, sequence_id, track_id, clip_id, source_delta),
            Command::RollEdit {
                sequence_id,
                track_id,
                left_clip_id,
                right_clip_id,
                delta,
            } => roll_edit(
                project,
                sequence_id,
                track_id,
                left_clip_id,
                right_clip_id,
                delta,
            ),
            Command::SlideEdit {
                sequence_id,
                track_id,
                previous_clip_id,
                clip_id,
                next_clip_id,
                delta,
            } => slide_edit(
                project,
                sequence_id,
                track_id,
                previous_clip_id,
                clip_id,
                next_clip_id,
                delta,
            ),
            Command::TrimClip {
                sequence_id,
                track_id,
                clip_id,
                timeline_start,
                source_start,
                source_duration,
            } => trim_linked(
                project,
                sequence_id,
                track_id,
                clip_id,
                timeline_start,
                source_start,
                source_duration,
            ),
            Command::SetClipTransform {
                sequence_id,
                track_id,
                clip_id,
                transform,
            } => set_clip_transform(project, sequence_id, track_id, clip_id, transform),
            Command::SetClipKeyframe {
                sequence_id,
                track_id,
                clip_id,
                property,
                time,
                value,
                interpolation,
            } => set_clip_keyframe(
                project,
                sequence_id,
                track_id,
                clip_id,
                PropertyKeyframe {
                    property,
                    time,
                    value,
                    interpolation,
                },
            ),
            Command::DeleteClipKeyframe {
                sequence_id,
                track_id,
                clip_id,
                property,
                time,
            } => delete_clip_keyframe(project, sequence_id, track_id, clip_id, property, time),
            Command::SplitClip {
                sequence_id,
                track_id,
                clip_id,
                right_clip_id,
                timeline_position,
                linked_ids,
                new_link_id,
            } => split_linked(
                project,
                sequence_id,
                track_id,
                clip_id,
                timeline_position,
                &SplitIds {
                    right_clip_id,
                    linked_ids: &linked_ids,
                    new_link_id,
                },
            ),
            Command::DeleteClip {
                sequence_id,
                track_id,
                clip_id,
            } => delete_linked(project, sequence_id, track_id, clip_id),
            Command::RippleDelete {
                sequence_id,
                track_id,
                clip_id,
            } => ripple_delete_linked(project, sequence_id, track_id, clip_id),
            Command::LinkClips {
                sequence_id,
                link_id,
                clip_ids,
            } => link_clips(project, sequence_id, link_id, &clip_ids),
            Command::UnlinkClips {
                sequence_id,
                link_id,
            } => unlink_clips(project, sequence_id, link_id),
            Command::MoveClips {
                sequence_id,
                clips,
                delta,
            } => move_clips(project, sequence_id, &clips, delta),
            Command::DeleteClips { sequence_id, clips } => {
                delete_clips(project, sequence_id, &clips)
            }
            Command::RippleTrim {
                sequence_id,
                track_id,
                clip_id,
                edge,
                delta,
            } => ripple_trim(project, sequence_id, track_id, clip_id, edge, delta),
            Command::InsertEdit {
                sequence_id,
                time,
                placements,
                split_ids,
                split_link_ids,
                link_id,
            } => insert_edit(
                project,
                &EditRequest {
                    sequence_id,
                    time,
                    placements: &placements,
                    split_ids: &split_ids,
                    link_id,
                },
                &split_link_ids,
            ),
            Command::OverwriteEdit {
                sequence_id,
                time,
                placements,
                split_ids,
                link_id,
            } => overwrite_edit(
                project,
                &EditRequest {
                    sequence_id,
                    time,
                    placements: &placements,
                    split_ids: &split_ids,
                    link_id,
                },
            ),
            Command::LiftRange {
                sequence_id,
                track_ids,
                start,
                end,
                split_ids,
            } => lift(
                project,
                &RangeRequest {
                    sequence_id,
                    track_ids: &track_ids,
                    start,
                    end,
                    split_ids: &split_ids,
                },
            ),
            Command::ExtractRange {
                sequence_id,
                track_ids,
                start,
                end,
                split_ids,
            } => extract(
                project,
                &RangeRequest {
                    sequence_id,
                    track_ids: &track_ids,
                    start,
                    end,
                    split_ids: &split_ids,
                },
            ),
            Command::PasteClips {
                sequence_id,
                payload,
                time,
                base_track_id,
                mode,
                clip_ids,
                link_ids,
                split_ids,
                split_link_ids,
            } => paste_clips(
                project,
                &PasteRequest {
                    sequence_id,
                    payload: &payload,
                    time,
                    base_track_id,
                    mode,
                    ids: PasteIds {
                        clips: &clip_ids,
                        links: &link_ids,
                        splits: &split_ids,
                        split_links: &split_link_ids,
                    },
                },
            ),
        }
    }
}

mod audio;
mod clipboard;
mod edits;
mod group;
mod lift;
mod linked_edit;
mod links;
mod ripple;
mod tracks;
mod undo;
pub use undo::{TransactionOutcome, UndoRecord};

pub use audio::{AudioCommand, AudioEvent};
pub use ripple::ClipEdge;
use ripple::ripple_trim;
mod operations;

pub use clipboard::{
    CLIPBOARD_VERSION, ClipboardClip, ClipboardLink, ClipboardPayload, PasteMode, copy_clips,
};
use clipboard::{PasteIds, PasteRequest, paste_clips};
pub use edits::{EditPlacement, SplitLinkId};
use edits::{EditRequest, insert_edit, overwrite_edit};
use group::{delete_clips, move_clips};
use lift::{RangeRequest, extract, lift};
pub use linked_edit::LinkedClipId;
use linked_edit::{SplitIds, duplicate_linked, split_linked};
use links::{
    delete_linked, link_clips, move_linked, ripple_delete_linked, trim_linked, unlink_clips,
};

use operations::{
    ClipLocation, add_marker, add_title, add_transition, create_sequence, create_track,
    delete_clip_keyframe, delete_marker, delete_title, delete_transition, import_media,
    insert_clip, relink_media, reorder_track, roll_edit, set_clip_keyframe, set_clip_transform,
    set_media_proxy, set_sequence_canvas, set_sequence_frame_rate, set_track_locked,
    set_track_muted, set_track_visible, slide_edit, slip_clip, update_title,
};

#[cfg(test)]
mod audio_tests;
#[cfg(test)]
mod clipboard_tests;
#[cfg(test)]
mod edits_tests;
#[cfg(test)]
mod group_tests;
#[cfg(test)]
mod lift_tests;
#[cfg(test)]
mod link_tests;
#[cfg(test)]
mod linked_edit_tests;
#[cfg(test)]
mod ripple_tests;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod track_tests;
