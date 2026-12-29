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

mod events;
mod registry;

pub use events::Event;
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
    /// Renames a sequence.
    RenameSequence {
        /// Sequence to rename.
        sequence_id: SequenceId,
        /// New user-visible name.
        name: String,
    },
    /// Copies a sequence, with everything stored for it, as a new sequence.
    /// The copy's tracks, clips and other parts get IDs derived from `id`.
    DuplicateSequence {
        /// Sequence to copy.
        sequence_id: SequenceId,
        /// The copy's ID, selected before execution for deterministic replay.
        id: SequenceId,
        /// The copy's user-visible name.
        name: String,
    },
    /// Adds a media asset showing `sequence_id`, so clips can nest it in
    /// other sequences. A sequence nested anywhere cannot be deleted.
    NestSequence {
        /// The new asset's ID.
        id: MediaAssetId,
        /// Sequence to nest.
        sequence_id: SequenceId,
    },
    /// Adds an adjustment layer asset: media with no picture whose clips
    /// apply their effects and opacity to the video tracks beneath them.
    AddAdjustmentLayer {
        /// The new asset's ID.
        id: MediaAssetId,
    },
    /// Removes a sequence with its tracks, clips, markers, titles and
    /// captions, locked tracks included.
    DeleteSequence {
        /// Sequence to remove.
        sequence_id: SequenceId,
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
    /// Styles a title's text and places it (`docs/QUESTIONS.md`, "Title
    /// text styles and layers"); the default style removes the styling.
    SetTitleStyle {
        /// Owning sequence.
        sequence_id: SequenceId,
        /// Title to style.
        title_id: TitleId,
        /// The new style.
        style: prism_project::TitleStyle,
    },
    /// Animates a title (`docs/QUESTIONS.md`, "Animated titles and credit
    /// rolls"), keeping the rest of its style.
    SetTitleAnimation {
        /// Owning sequence.
        sequence_id: SequenceId,
        /// Title to animate.
        title_id: TitleId,
        /// The new animation; [`prism_project::TitleAnimation::NONE`]
        /// removes it.
        animation: prism_project::TitleAnimation,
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
    /// Sets whether a sequence shows drop-frame timecode
    /// (`docs/QUESTIONS.md`, "Drop-frame timecode"). Turning it on needs a
    /// 29.97 or 59.94 fps sequence; at other rates it is refused.
    SetSequenceTimecode {
        /// Sequence to update.
        sequence_id: SequenceId,
        /// Drop-frame, or non-drop-frame.
        drop_frame: bool,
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
    /// Changes a video transition to another video kind and sets its
    /// direction and softness, keeping its placement and duration
    /// (`docs/QUESTIONS.md`, "Wipe, push and slide transitions").
    SetTransitionStyle {
        /// Owning sequence.
        sequence_id: SequenceId,
        /// Video transition to update.
        transition_id: TransitionId,
        /// New video kind.
        kind: TransitionKind,
        /// Direction and softness; the defaults for kinds that do not move.
        settings: prism_project::TransitionSettings,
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
    /// Sets a clip's playback speed (1/10 to 10), and its linked partners'.
    /// The start and source range are kept, so the timeline length becomes
    /// `source_duration / speed`; keyframes and fades scale with it.
    SetClipSpeed {
        /// Owning sequence.
        sequence_id: SequenceId,
        /// Owning track.
        track_id: TrackId,
        /// Clip to retime.
        clip_id: ClipId,
        /// New speed: 1 normal, 1/2 half speed, 2 double speed.
        speed: RationalTime,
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
    /// Points a clip at other media and a new source start, keeping its
    /// timing, speed, transform, keyframes, fades and links (Reverse uses it).
    SetClipSource {
        /// Owning sequence.
        sequence_id: SequenceId,
        /// Owning track.
        track_id: TrackId,
        /// Clip to update.
        clip_id: ClipId,
        /// New media.
        media_id: MediaAssetId,
        /// New non-negative source start.
        source_start: RationalTime,
    },
    /// Adds a multicam source (`docs/QUESTIONS.md`, "Multicam (#508)"):
    /// 2 to 9 angles, each a media file in the project with the delay that
    /// lines it up with the others.
    CreateMulticamSource {
        /// The source.
        source: prism_project::MulticamSource,
    },
    /// Removes a multicam source no clip uses.
    RemoveMulticamSource {
        /// The source.
        id: prism_core::MulticamId,
    },
    /// Makes the sound of a multicam source's clips follow the picture's
    /// angle (`None`) or stay on one angle.
    SetMulticamSound {
        /// The source.
        id: prism_core::MulticamId,
        /// The angle whose sound plays, from 0, or `None`.
        sound_angle: Option<usize>,
    },
    /// Plays an angle of a multicam source in a clip, which keeps its place
    /// and length and shows the same moment from that angle. A clip of one
    /// of the source's files becomes a multicam clip. When the source's
    /// sound follows the picture, sound linked to a picture clip switches
    /// with it.
    SetClipAngle {
        /// Owning sequence.
        sequence_id: SequenceId,
        /// Owning track.
        track_id: TrackId,
        /// The clip.
        clip_id: ClipId,
        /// The multicam source.
        multicam_id: prism_core::MulticamId,
        /// The angle, from 0.
        angle: usize,
    },
    /// Holds a video clip on the frame at a source time (or releases it): the
    /// clip shows that frame for its whole length.
    SetClipHold {
        /// Owning sequence.
        sequence_id: SequenceId,
        /// Owning video track.
        track_id: TrackId,
        /// Clip to hold.
        clip_id: ClipId,
        /// Held source time, or `None` to play normally.
        hold: Option<RationalTime>,
    },
    /// Sets or removes a video clip's time remap (`docs/QUESTIONS.md`,
    /// "Time remapping"): control points that reshape how source time flows
    /// inside the clip without changing its length or source range.
    SetClipTimeRemap {
        /// Owning sequence.
        sequence_id: SequenceId,
        /// Owning video track.
        track_id: TrackId,
        /// Clip to remap.
        clip_id: ClipId,
        /// Control points, or `None` to play at the clip's constant speed.
        points: Option<Vec<prism_timeline::RetimePoint>>,
    },
    /// Sets how a video clip combines with the tracks beneath it. Normal
    /// covers them; the others mix (see `docs/QUESTIONS.md`, "Blend modes").
    SetClipBlendMode {
        /// Owning sequence.
        sequence_id: SequenceId,
        /// Owning video track.
        track_id: TrackId,
        /// Clip to update.
        clip_id: ClipId,
        /// New blend mode.
        mode: prism_project::ClipBlendMode,
    },
    /// Names a track, or clears its name when `name` is blank
    /// (`docs/QUESTIONS.md`, "Track names (#629)").
    RenameTrack {
        /// Owning sequence.
        sequence_id: SequenceId,
        /// Track to name.
        track_id: TrackId,
        /// The new name; blank for none.
        name: String,
    },
    /// Enables or disables clips (`docs/QUESTIONS.md`, "Clip Enable
    /// (#682)"): a disabled clip stays on the timeline but is left out of
    /// the picture and the mix. Clips on locked tracks are refused.
    SetClipsEnabled {
        /// Owning sequence.
        sequence_id: SequenceId,
        /// Clips to update, in that sequence.
        clip_ids: Vec<ClipId>,
        /// Whether they are shown and heard.
        enabled: bool,
    },
    /// Sets whether a re-timed audio clip keeps its pitch, or lets it
    /// follow its speed like tape (`docs/QUESTIONS.md`, "Maintain Audio
    /// Pitch (#572)").
    SetClipMaintainPitch {
        /// Owning sequence.
        sequence_id: SequenceId,
        /// Owning audio track.
        track_id: TrackId,
        /// Clip to update.
        clip_id: ClipId,
        /// Whether it keeps its pitch.
        maintain: bool,
    },
    /// Sets how a retimed video clip makes the frames between its source
    /// frames: nearest, blended or by optical flow (`docs/QUESTIONS.md`,
    /// "Smooth slow motion (#565)").
    SetClipFrameSampling {
        /// Owning sequence.
        sequence_id: SequenceId,
        /// Owning video track.
        track_id: TrackId,
        /// Clip to update.
        clip_id: ClipId,
        /// New setting.
        sampling: prism_project::FrameSampling,
    },
    /// Sets or clears what an audio clip holds (Dialogue, Music, SFX or
    /// Ambience; see `docs/QUESTIONS.md`, "Sound panel").
    SetClipAudioType {
        /// Owning sequence.
        sequence_id: SequenceId,
        /// Owning audio track.
        track_id: TrackId,
        /// Clip to update.
        clip_id: ClipId,
        /// New type; `None` clears it.
        kind: Option<prism_project::AudioClipType>,
    },
    /// Changes whether a track stays in sync when an edit on another track
    /// shifts later material.
    SetTrackSyncLock {
        /// Owning sequence.
        sequence_id: SequenceId,
        /// Track to update.
        track_id: TrackId,
        /// New sync-lock state.
        sync_locked: bool,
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
    /// Adds, renames or deletes a clip marker on source media.
    SourceMarker(SourceMarkerCommand),
    /// Moves a sequence or clip marker.
    Marker(MarkerCommand),
    /// Adds, updates, deletes or replaces captions.
    Caption(CaptionCommand),
    /// Lists a LUT file under `id` for LUT effects to use. A LUT no effect
    /// uses is dropped when the transaction commits, so add it in the same
    /// transaction as the effect that uses it.
    AddLut {
        /// New LUT identifier.
        id: prism_core::LutId,
        /// The LUT file.
        source_path: String,
    },
    /// Sets, or with `None` removes, the project's entry `id` for a plugin
    /// effect's plugin and settings. An entry no effect uses is dropped
    /// when the transaction commits, so add one in the same transaction as
    /// the effect that uses it.
    SetAudioPlugin {
        /// The entry.
        id: prism_core::AudioPluginId,
        /// The plugin and its settings.
        plugin: Option<prism_project::AudioPlugin>,
    },
    /// Replaces a source's transcript, timed in its own time; an empty
    /// list removes it (`docs/QUESTIONS.md`, "Source transcripts (#718)").
    SetMediaTranscript {
        /// Source asset transcribed.
        media_id: MediaAssetId,
        /// Its captions in order, apart.
        captions: Vec<prism_project::Caption>,
    },
    /// Updates project-local logging fields for a source asset.
    SetMediaLog {
        /// Source asset to update.
        id: MediaAssetId,
        /// Replacement logging fields.
        log: prism_project::MediaLog,
    },
    /// Sets how a source's fields are read, or `None` to read them from the
    /// file (Interpret Footage; `docs/QUESTIONS.md`, "Interpret Footage:
    /// field order (#652)").
    SetMediaFieldOrder {
        /// Source asset to interpret.
        media_id: MediaAssetId,
        /// Its field order, or `None` for what the file says.
        field_order: Option<prism_project::MediaFieldOrder>,
    },
    /// Sets the shape of a source's pixels, or `None` to read it from the
    /// file (Interpret Footage; `docs/QUESTIONS.md`, "Pixel aspect ratio
    /// (#656)").
    SetMediaPixelAspect {
        /// Source asset to interpret.
        media_id: MediaAssetId,
        /// Its pixel aspect, or `None` for what the file says.
        pixel_aspect: Option<prism_project::MediaPixelAspect>,
    },
    /// Reads a source at a frame rate set by hand, or `None` for its own
    /// (Interpret Footage; `docs/QUESTIONS.md`, "Interpret Footage: frame
    /// rate (#668)"). Clips of it keep their first frame and length.
    SetMediaFrameRate {
        /// Source asset to interpret.
        media_id: MediaAssetId,
        /// The rate to read it at, with the rate its file states.
        frame_rate: Option<prism_project::MediaFrameRate>,
    },
    /// Stores, or with `None` forgets, a source's Stabilise analysis
    /// (`docs/QUESTIONS.md`, "Stabilise"). A nested sequence has no source
    /// to analyse.
    SetStabilisationAnalysis {
        /// Analysed source.
        media_id: MediaAssetId,
        /// Its camera path, or `None`.
        analysis: Option<prism_project::StabilisationAnalysis>,
    },
    /// Creates a Project panel folder at a canonical bin path.
    CreateMediaBin {
        /// Folder path with existing ancestors.
        path: String,
    },
    /// Renames an existing bin and rewrites its descendants and assignments.
    RenameMediaBin {
        /// Current bin path.
        path: String,
        /// New leaf name in the same parent.
        name: String,
    },
    /// Removes a bin subtree and returns its media to the parent.
    RemoveMediaBin {
        /// Bin path to remove.
        path: String,
    },
    /// Moves a media asset to a Project panel folder or the project root.
    SetMediaBin {
        /// Media to organize.
        id: MediaAssetId,
        /// Destination folder path, or none for root.
        path: Option<String>,
    },
    /// Points LUT `id` at another file (a moved or replaced LUT).
    RelinkLut {
        /// The LUT.
        id: prism_core::LutId,
        /// The new file.
        source_path: String,
    },
    /// Adds, replaces or clears a marker's comment.
    SetMarkerComment {
        /// Sequence or source marker.
        marker_id: MarkerId,
        /// New comment. Empty clears it.
        comment: String,
    },
    /// Sets a marker range, or clears the range with zero.
    SetMarkerDuration {
        /// Marker to edit.
        marker_id: MarkerId,
        /// Non-negative marker duration.
        duration: RationalTime,
    },
    /// Sets a sequence or clip marker's colour.
    SetMarkerColor {
        /// Marker to colour.
        marker_id: MarkerId,
        /// New colour.
        color: prism_project::MarkerColor,
    },
    /// Replaces a video clip's effect stack; an empty list removes it.
    SetClipEffects {
        /// Owning sequence.
        sequence_id: SequenceId,
        /// Owning video track.
        track_id: TrackId,
        /// Clip to update.
        clip_id: ClipId,
        /// Effects in the order they apply.
        effects: Vec<prism_project::VideoEffect>,
    },
    /// Replaces an audio clip's effect stack; an empty list removes it.
    SetClipAudioEffects {
        /// Owning sequence.
        sequence_id: SequenceId,
        /// Unlocked audio track holding the clip.
        track_id: TrackId,
        /// Clip to update.
        clip_id: ClipId,
        /// Effects in the order they apply.
        effects: Vec<prism_project::AudioEffect>,
    },
    /// Replaces an audio track's insert effects (`docs/QUESTIONS.md`, "Track
    /// inserts"); an empty list removes them. A mix setting, so locked
    /// tracks accept it.
    SetTrackAudioEffects {
        /// Owning sequence.
        sequence_id: SequenceId,
        /// Audio track to update.
        track_id: TrackId,
        /// Effects in the order they apply, at most
        /// [`prism_project::MAX_TRACK_AUDIO_EFFECTS`].
        effects: Vec<prism_project::AudioEffect>,
    },
    /// Writes one automation pass of a track's fader (`docs/QUESTIONS.md`,
    /// "Continuous fader automation"): the gain points from `start` to `end`,
    /// both included, are replaced by `points`, which lie in that range in
    /// strictly increasing time. A mix setting, so locked tracks accept it.
    WriteTrackGainAutomation {
        /// Owning sequence.
        sequence_id: SequenceId,
        /// Audio track to update.
        track_id: TrackId,
        /// First replaced time.
        start: RationalTime,
        /// Last replaced time.
        end: RationalTime,
        /// The written points.
        points: Vec<prism_project::TrackGainKeyframe>,
    },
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
    /// Closes an empty range (a gap) on a track: later clips there, and on
    /// other unlocked, sync-locked tracks, move back by its length.
    RippleDeleteGap {
        /// Owning sequence.
        sequence_id: SequenceId,
        /// Track with the gap.
        track_id: TrackId,
        /// Exact gap start.
        start: RationalTime,
        /// Exact gap end, after `start`.
        end: RationalTime,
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
    /// Groups two or more clips, on any tracks, so they select and edit
    /// together (`docs/QUESTIONS.md`, "Clip groups").
    GroupClips {
        /// Sequence that owns every member clip.
        sequence_id: SequenceId,
        /// Stable ID assigned to the new group.
        group_id: prism_core::GroupId,
        /// Distinct member clips, none already in a group.
        clip_ids: Vec<ClipId>,
    },
    /// Dissolves a clip group; its clips stay on the timeline unchanged.
    UngroupClips {
        /// Sequence that owns the group.
        sequence_id: SequenceId,
        /// Group to dissolve.
        group_id: prism_core::GroupId,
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
    /// Ripple-deletes a multiselection plus linked partners in one step: each
    /// clip's track closes its gap, and other unlocked, sync-locked tracks
    /// close the same range (refused if one has a clip there).
    RippleDeleteClips {
        /// Owning sequence.
        sequence_id: SequenceId,
        /// Distinct selected clips.
        clips: Vec<ClipRef>,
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
    /// Moves the same edge of several clips by an exact delta as one ripple
    /// (multi-track trim): later material shifts once, from the earliest of
    /// the clips' ends, by the change in their equal durations.
    RippleTrimClips {
        /// Owning sequence.
        sequence_id: SequenceId,
        /// Clips to trim, at least one; linked partners sharing the edge
        /// follow.
        clips: Vec<ClipRef>,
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
        staged.retain_live_clip_holds();
        staged.retain_live_clip_angles();
        staged.retain_matching_time_remaps();
        staged.retain_live_clip_effects();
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
        staged.retain_live_clip_holds();
        staged.retain_live_clip_angles();
        staged.retain_matching_time_remaps();
        staged.retain_live_clip_effects();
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
            Command::RenameSequence { sequence_id, name } => {
                sequences::rename_sequence(project, sequence_id, name)
            }
            Command::DuplicateSequence {
                sequence_id,
                id,
                name,
            } => sequences::duplicate_sequence(project, sequence_id, id, name),
            Command::NestSequence { id, sequence_id } => {
                nesting::nest_sequence(project, id, sequence_id)
            }
            Command::AddAdjustmentLayer { id } => nesting::add_adjustment_layer(project, id),
            Command::DeleteSequence { sequence_id } => {
                sequences::delete_sequence(project, sequence_id)
            }
            Command::AddTitle { sequence_id, title } => add_title(project, sequence_id, title),
            Command::UpdateTitle { sequence_id, title } => {
                update_title(project, sequence_id, title)
            }
            Command::DeleteTitle {
                sequence_id,
                title_id,
            } => delete_title(project, sequence_id, title_id),
            Command::SetTitleStyle {
                sequence_id,
                title_id,
                style,
            } => operations::set_title_style(project, sequence_id, title_id, style),
            Command::SetTitleAnimation {
                sequence_id,
                title_id,
                animation,
            } => {
                let style = prism_project::TitleStyle {
                    animation,
                    ..project.title_style(title_id)
                };
                operations::set_title_style(project, sequence_id, title_id, style)
            }
            Command::SetSequenceFrameRate {
                sequence_id,
                frame_rate,
            } => set_sequence_frame_rate(project, sequence_id, frame_rate),
            Command::SetSequenceTimecode {
                sequence_id,
                drop_frame,
            } => operations::set_sequence_timecode(project, sequence_id, drop_frame),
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
            Command::SetTransitionStyle {
                sequence_id,
                transition_id,
                kind,
                settings,
            } => set_transition_style(project, sequence_id, transition_id, kind, settings),
            Command::CreateTrack {
                sequence_id,
                id,
                kind,
            } => create_track(project, sequence_id, id, kind),
            Command::DeleteTrack {
                sequence_id,
                track_id,
            } => tracks::delete_track(project, sequence_id, track_id),
            Command::SetClipSpeed {
                sequence_id,
                track_id,
                clip_id,
                speed,
            } => speed::set_clip_speed(project, sequence_id, track_id, clip_id, speed),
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
            Command::SetClipHold {
                sequence_id,
                track_id,
                clip_id,
                hold,
            } => set_clip_hold(project, sequence_id, track_id, clip_id, hold),
            Command::SetClipTimeRemap {
                sequence_id,
                track_id,
                clip_id,
                points,
            } => time_remap::set_clip_time_remap(project, sequence_id, track_id, clip_id, points),
            Command::SetClipBlendMode {
                sequence_id,
                track_id,
                clip_id,
                mode,
            } => set_clip_blend_mode(project, sequence_id, track_id, clip_id, mode),
            Command::SetClipFrameSampling {
                sequence_id,
                track_id,
                clip_id,
                sampling,
            } => set_clip_frame_sampling(project, sequence_id, track_id, clip_id, sampling),
            Command::SetClipMaintainPitch {
                sequence_id,
                track_id,
                clip_id,
                maintain,
            } => set_clip_maintain_pitch(project, sequence_id, track_id, clip_id, maintain),
            Command::SetClipsEnabled {
                sequence_id,
                clip_ids,
                enabled,
            } => operations::set_clips_enabled(project, sequence_id, &clip_ids, enabled),
            Command::RenameTrack {
                sequence_id,
                track_id,
                name,
            } => operations::rename_track(project, sequence_id, track_id, &name),
            Command::SetClipAudioType {
                sequence_id,
                track_id,
                clip_id,
                kind,
            } => set_clip_audio_type(project, sequence_id, track_id, clip_id, kind),
            Command::SetClipSource {
                sequence_id,
                track_id,
                clip_id,
                media_id,
                source_start,
            } => set_clip_source(
                project,
                sequence_id,
                track_id,
                clip_id,
                media_id,
                source_start,
            ),
            Command::SetTrackSyncLock {
                sequence_id,
                track_id,
                sync_locked,
            } => set_track_sync_lock(project, sequence_id, track_id, sync_locked),
            Command::SetTrackVisible {
                sequence_id,
                track_id,
                visible,
            } => set_track_visible(project, sequence_id, track_id, visible),
            Command::Audio(command) => audio::apply(project, command),
            Command::SourceMarker(command) => source_markers::apply(project, command),
            Command::Marker(command) => marker_moves::apply(project, command),
            Command::Caption(command) => captions::apply(project, command),
            Command::AddLut { id, source_path } => luts::add_lut(project, id, source_path),
            Command::SetAudioPlugin { id, plugin } => {
                project.set_audio_plugin(id, plugin);
                Ok(Event::AudioPluginChanged { id })
            }
            Command::RelinkLut { id, source_path } => luts::relink_lut(project, id, source_path),
            Command::CreateMediaBin { path } => {
                if project.media_bins().folders.contains(&path) {
                    return Err(CommandError::DuplicateMediaBin);
                }
                project.create_media_bin(path);
                Ok(Event::MediaBinsChanged)
            }
            Command::RenameMediaBin { path, name } => {
                media_bins::rename_media_bin(project, &path, &name)
            }
            Command::RemoveMediaBin { path } => {
                if !project.media_bins().folders.contains(&path) {
                    return Err(CommandError::MediaBinNotFound);
                }
                project.remove_media_bin(&path);
                Ok(Event::MediaBinsChanged)
            }
            Command::SetMediaBin { id, path } => {
                if !project.media.contains_key(&id) {
                    return Err(CommandError::MediaNotFound);
                }
                project.set_media_bin(id, path);
                Ok(Event::MediaBinsChanged)
            }
            Command::CreateMulticamSource { source } => {
                multicam::create_multicam_source(project, source)
            }
            Command::RemoveMulticamSource { id } => multicam::remove_multicam_source(project, id),
            Command::SetMulticamSound { id, sound_angle } => {
                multicam::set_multicam_sound(project, id, sound_angle)
            }
            Command::SetClipAngle {
                sequence_id,
                track_id,
                clip_id,
                multicam_id,
                angle,
            } => multicam::set_clip_angle(
                project,
                sequence_id,
                track_id,
                clip_id,
                multicam_id,
                angle,
            ),
            Command::SetStabilisationAnalysis { media_id, analysis } => {
                operations::set_stabilisation_analysis(project, media_id, analysis)
            }
            Command::SetMediaFieldOrder {
                media_id,
                field_order,
            } => {
                if !project.media.contains_key(&media_id) {
                    return Err(CommandError::MediaNotFound);
                }
                project.set_media_field_order(media_id, field_order);
                Ok(Event::MediaFieldOrderChanged {
                    id: media_id,
                    field_order,
                })
            }
            Command::SetMediaFrameRate {
                media_id,
                frame_rate,
            } => {
                if !project.media.contains_key(&media_id) {
                    return Err(CommandError::MediaNotFound);
                }
                project
                    .reinterpret_media_frame_rate(media_id, frame_rate)
                    .map_err(|_| CommandError::InvalidTime {
                        field: "frame rate",
                        constraint: "one that keeps every clip's times representable",
                    })?;
                Ok(Event::MediaFrameRateChanged {
                    id: media_id,
                    frame_rate,
                })
            }
            Command::SetMediaPixelAspect {
                media_id,
                pixel_aspect,
            } => {
                if !project.media.contains_key(&media_id) {
                    return Err(CommandError::MediaNotFound);
                }
                project.set_media_pixel_aspect(media_id, pixel_aspect);
                Ok(Event::MediaPixelAspectChanged {
                    id: media_id,
                    pixel_aspect,
                })
            }
            Command::SetMediaTranscript { media_id, captions } => {
                if !project.media.contains_key(&media_id) {
                    return Err(CommandError::MediaNotFound);
                }
                if !project.media_transcript_fits(media_id, &captions) {
                    return Err(CommandError::InvalidCaption(
                        "a transcript needs valid captions in order, apart",
                    ));
                }
                project.set_media_transcript(media_id, captions);
                Ok(Event::MediaTranscriptChanged { id: media_id })
            }
            Command::SetMediaLog { id, log } => {
                if !project.media.contains_key(&id) {
                    return Err(CommandError::MediaNotFound);
                }
                project.set_media_log(id, log);
                Ok(Event::MediaLogChanged { id })
            }
            Command::SetMarkerComment { marker_id, comment } => {
                marker_colors::set_marker_comment(project, marker_id, comment)
            }
            Command::SetMarkerDuration {
                marker_id,
                duration,
            } => marker_colors::set_marker_duration(project, marker_id, duration),
            Command::SetMarkerColor { marker_id, color } => {
                marker_colors::set_marker_color(project, marker_id, color)
            }
            Command::SetClipEffects {
                sequence_id,
                track_id,
                clip_id,
                effects,
            } => effects::set_clip_effects(project, sequence_id, track_id, clip_id, effects),
            Command::SetClipAudioEffects {
                sequence_id,
                track_id,
                clip_id,
                effects,
            } => effects::set_clip_audio_effects(project, sequence_id, track_id, clip_id, effects),
            Command::SetTrackAudioEffects {
                sequence_id,
                track_id,
                effects,
            } => audio::set_track_audio_effects(project, sequence_id, track_id, effects)
                .map(Event::AudioChanged),
            Command::WriteTrackGainAutomation {
                sequence_id,
                track_id,
                start,
                end,
                points,
            } => audio::write_track_gain_automation(
                project,
                (sequence_id, track_id),
                (start, end),
                &points,
            )
            .map(Event::AudioChanged),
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
                    speed: prism_project::NORMAL_SPEED,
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
            } => ripple_delete_clips(project, sequence_id, &[ClipRef { track_id, clip_id }]).map(
                |shifted_count| Event::ClipRippleDeleted {
                    id: clip_id,
                    shifted_count,
                },
            ),
            Command::RippleDeleteGap {
                sequence_id,
                track_id,
                start,
                end,
            } => ripple_gap::ripple_delete_gap(project, sequence_id, track_id, start, end).map(
                |shifted_count| Event::GapRippleDeleted {
                    track_id,
                    start,
                    end,
                    shifted_count,
                },
            ),
            Command::RippleDeleteClips { sequence_id, clips } => {
                ripple_delete_clips(project, sequence_id, &clips).map(|shifted_count| {
                    Event::ClipsRippleDeleted {
                        count: clips.len(),
                        shifted_count,
                    }
                })
            }
            Command::LinkClips {
                sequence_id,
                link_id,
                clip_ids,
            } => link_clips(project, sequence_id, link_id, &clip_ids),
            Command::UnlinkClips {
                sequence_id,
                link_id,
            } => unlink_clips(project, sequence_id, link_id),
            Command::GroupClips {
                sequence_id,
                group_id,
                clip_ids,
            } => clip_groups::group_clips(project, sequence_id, group_id, &clip_ids),
            Command::UngroupClips {
                sequence_id,
                group_id,
            } => clip_groups::ungroup_clips(project, sequence_id, group_id),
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
            Command::RippleTrimClips {
                sequence_id,
                clips,
                edge,
                delta,
            } => {
                let clips: Vec<_> = clips
                    .iter()
                    .map(|clip| (clip.track_id, clip.clip_id))
                    .collect();
                ripple::ripple_trim_clips(project, sequence_id, &clips, edge, delta)
            }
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
mod captions;
mod clip_groups;
mod clipboard;
mod edits;
mod effects;
mod error;
mod group;
mod keyframe_cut;
mod lift;
mod linked_edit;
mod links;
mod luts;
mod marker_colors;
mod marker_moves;
pub use marker_moves::MarkerCommand;
mod media_bins;
mod multicam;
mod ripple;
mod ripple_delete;
mod ripple_gap;
mod source_markers;
use ripple_delete::ripple_delete_clips;
mod nesting;
mod sequences;
mod speed;
mod time_remap;
mod tracks;
pub use error::CommandError;
mod undo;
pub use undo::{TransactionOutcome, UndoRecord};

pub use audio::{AudioCommand, AudioEvent};
pub use captions::{CaptionCommand, CaptionEvent};
use ripple::ripple_trim;
pub use ripple::{ClipEdge, ripple_tracks};
pub use source_markers::{SourceMarkerCommand, SourceMarkerEvent};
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
use links::{delete_linked, link_clips, move_linked, trim_linked, unlink_clips};

use operations::{
    ClipLocation, add_marker, add_title, add_transition, create_sequence, create_track,
    delete_clip_keyframe, delete_marker, delete_title, delete_transition, import_media,
    insert_clip, relink_media, reorder_track, roll_edit, set_clip_audio_type, set_clip_blend_mode,
    set_clip_frame_sampling, set_clip_hold, set_clip_keyframe, set_clip_maintain_pitch,
    set_clip_source, set_clip_transform, set_media_proxy, set_sequence_canvas,
    set_sequence_frame_rate, set_track_locked, set_track_muted, set_track_sync_lock,
    set_track_visible, set_transition_style, slide_edit, slip_clip, update_title,
};

#[cfg(test)]
mod adjustment_tests;
#[cfg(test)]
mod audio_effect_tests;
#[cfg(test)]
mod audio_tests;
#[cfg(test)]
mod audio_type_tests;
#[cfg(test)]
mod blend_tests;
#[cfg(test)]
mod caption_tests;
#[cfg(test)]
mod clip_enable_tests;
#[cfg(test)]
mod clip_source_tests;
#[cfg(test)]
mod clipboard_tests;
#[cfg(test)]
mod edits_tests;
#[cfg(test)]
mod effect_keyframe_tests;
#[cfg(test)]
mod effect_tests;
#[cfg(test)]
mod group_tests;
#[cfg(test)]
mod hold_tests;
#[cfg(test)]
mod lift_tests;
#[cfg(test)]
mod link_tests;
#[cfg(test)]
mod linked_edit_tests;
#[cfg(test)]
mod multicam_tests;
#[cfg(test)]
mod nesting_tests;
#[cfg(test)]
mod plugin_effect_tests;
#[cfg(test)]
mod ripple_delete_tests;
#[cfg(test)]
mod ripple_gap_tests;
#[cfg(test)]
mod ripple_tests;
#[cfg(test)]
mod sequence_duplicate_tests;
#[cfg(test)]
mod sequence_tests;
#[cfg(test)]
mod source_marker_tests;
#[cfg(test)]
mod speed_tests;
#[cfg(test)]
mod stabilise_tests;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod time_remap_tests;
#[cfg(test)]
mod timecode_tests;
#[cfg(test)]
mod track_tests;
#[cfg(test)]
mod transition_style_tests;
