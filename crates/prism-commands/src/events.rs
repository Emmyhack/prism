//! Events the command engine emits after successful state transitions.

use super::{AudioEvent, CaptionEvent, SourceMarkerEvent};
use prism_core::{
    ClipId, LinkId, MarkerId, MediaAssetId, SequenceId, TitleId, TrackId, TransitionId,
};
use prism_project::{AnimatedProperty, SequenceCanvas};
use prism_timeline::RationalTime;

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
    /// A sequence was renamed.
    SequenceRenamed {
        /// Renamed sequence.
        id: SequenceId,
    },
    /// A sequence was copied.
    SequenceDuplicated {
        /// Copied sequence.
        source_id: SequenceId,
        /// The new copy.
        id: SequenceId,
        /// Clips copied with it.
        clip_count: usize,
    },
    /// A sequence was made available as media for nesting.
    SequenceNested {
        /// The new media asset.
        id: MediaAssetId,
        /// The sequence it shows.
        sequence_id: SequenceId,
    },
    /// An adjustment layer asset was added.
    AdjustmentLayerAdded {
        /// The new media asset.
        id: MediaAssetId,
    },
    /// A sequence was removed.
    SequenceDeleted {
        /// Removed sequence.
        id: SequenceId,
        /// Clips that went with it.
        clip_count: usize,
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
    /// A sequence's timecode numbering changed.
    SequenceTimecodeChanged {
        /// Updated sequence.
        sequence_id: SequenceId,
        /// Whether it shows drop-frame timecode.
        drop_frame: bool,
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
    /// A clip's media or source start changed.
    ClipSourceChanged {
        /// Updated clip.
        id: ClipId,
    },
    /// A multicam source was added, changed or removed.
    MulticamSourceChanged {
        /// The source.
        id: prism_core::MulticamId,
    },
    /// A clip now plays another multicam angle.
    ClipAngleChanged {
        /// Updated clip.
        id: ClipId,
        /// The angle, from 0.
        angle: usize,
    },
    /// A source's Stabilise analysis was stored or forgotten.
    StabilisationAnalysed {
        /// The source.
        id: prism_core::MediaAssetId,
    },
    /// A source's field order was set by hand, or returned to the file's.
    MediaFieldOrderChanged {
        /// Interpreted source asset.
        id: prism_core::MediaAssetId,
        /// Its field order, or `None` for what the file says.
        field_order: Option<prism_project::MediaFieldOrder>,
    },
    /// A source's frame rate was set by hand, or returned to the file's.
    MediaFrameRateChanged {
        /// Interpreted source asset.
        id: prism_core::MediaAssetId,
        /// Its frame rate, or `None` for the file's own.
        frame_rate: Option<prism_project::MediaFrameRate>,
    },
    /// A source's pixel aspect was set by hand, or returned to the file's.
    MediaPixelAspectChanged {
        /// Interpreted source asset.
        id: prism_core::MediaAssetId,
        /// Its pixel aspect, or `None` for what the file says.
        pixel_aspect: Option<prism_project::MediaPixelAspect>,
    },
    /// A source's transcript was replaced or removed (#718).
    MediaTranscriptChanged {
        /// Transcribed source asset.
        id: prism_core::MediaAssetId,
    },
    /// Logging fields changed for a source asset.
    MediaLogChanged {
        /// Updated source asset.
        id: prism_core::MediaAssetId,
    },
    /// A LUT was listed or pointed at another file.
    LutChanged {
        /// The LUT.
        id: prism_core::LutId,
    },
    /// A plugin effect's plugin or settings were set or removed.
    AudioPluginChanged {
        /// The project's entry.
        id: prism_core::AudioPluginId,
    },
    /// A sequence or clip marker's colour changed.
    MarkerColorChanged {
        /// Updated marker.
        id: MarkerId,
    },
    /// Project panel folders or their media memberships changed.
    MediaBinsChanged,
    /// A sequence or clip marker moved.
    MarkerMoved {
        /// Moved marker.
        id: MarkerId,
    },
    /// A marker comment changed.
    MarkerCommentChanged {
        /// Updated marker.
        id: MarkerId,
    },
    /// A sequence or source marker's duration changed.
    MarkerDurationChanged {
        /// Updated marker.
        id: MarkerId,
    },
    /// A clip's video effects changed.
    ClipEffectsChanged {
        /// Updated clip.
        id: ClipId,
    },
    /// A clip's frame hold changed.
    ClipHoldChanged {
        /// Updated clip.
        id: ClipId,
        /// Held source time, or `None`.
        hold: Option<RationalTime>,
    },
    /// A clip's time remap was set or removed.
    ClipTimeRemapChanged {
        /// Updated clip.
        id: ClipId,
        /// How many control points it has; zero when removed.
        points: usize,
    },
    /// A video transition's kind or settings changed.
    TransitionStyleChanged {
        /// Updated transition.
        id: prism_core::TransitionId,
        /// New kind.
        kind: prism_project::TransitionKind,
        /// New direction and softness.
        settings: prism_project::TransitionSettings,
    },
    /// A video clip's blend mode changed.
    ClipBlendModeChanged {
        /// Updated clip.
        id: ClipId,
        /// New blend mode.
        mode: prism_project::ClipBlendMode,
    },
    /// A track was named, or its name cleared.
    TrackRenamed {
        /// Renamed track.
        id: TrackId,
        /// Its name; `None` when cleared.
        name: Option<String>,
    },
    /// Clips were enabled or disabled (#682).
    ClipsEnabledChanged {
        /// Updated clips.
        ids: Vec<ClipId>,
        /// Whether they are shown and heard.
        enabled: bool,
    },
    /// Whether an audio clip keeps its pitch when re-timed changed.
    ClipMaintainPitchChanged {
        /// Updated clip.
        id: ClipId,
        /// Whether it keeps its pitch.
        maintain: bool,
    },
    /// A video clip's frame sampling changed.
    ClipFrameSamplingChanged {
        /// Updated clip.
        id: ClipId,
        /// New setting.
        sampling: prism_project::FrameSampling,
    },
    /// An audio clip's type changed.
    ClipAudioTypeChanged {
        /// Updated clip.
        id: ClipId,
        /// New type; `None` when cleared.
        kind: Option<prism_project::AudioClipType>,
    },
    /// A track's sync-lock state changed.
    TrackSyncLockChanged {
        /// Track whose sync-lock changed.
        track_id: TrackId,
        /// New sync-lock state.
        sync_locked: bool,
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
    /// A clip marker on source media changed.
    SourceMarkerChanged(SourceMarkerEvent),
    /// A sequence's captions changed.
    CaptionChanged(CaptionEvent),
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
    /// A clip's speed changed.
    ClipSpeedChanged {
        /// Retimed clip.
        id: ClipId,
        /// New speed.
        speed: RationalTime,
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
    /// A gap was closed.
    GapRippleDeleted {
        /// Track that had the gap.
        track_id: TrackId,
        /// Gap start.
        start: RationalTime,
        /// Gap end.
        end: RationalTime,
        /// Number of clips moved on that track.
        shifted_count: usize,
    },
    /// A multiselection was ripple-deleted.
    ClipsRippleDeleted {
        /// Number of clips selected.
        count: usize,
        /// Number of clips shifted on their own tracks.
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
    /// A clip group was made.
    ClipsGrouped {
        /// New group identifier.
        id: prism_core::GroupId,
        /// Number of member clips.
        clip_count: usize,
    },
    /// A clip group was dissolved.
    ClipsUngrouped {
        /// Dissolved group identifier.
        id: prism_core::GroupId,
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
