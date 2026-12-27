//! Command failures.

use super::ClipLinkViolation;
use thiserror::Error;

/// Structured command failure.
#[derive(Debug, Error, Eq, PartialEq)]
pub enum CommandError {
    /// A track name breaks the naming rules.
    #[error("invalid track name: {0}")]
    InvalidTrackName(&'static str),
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
    /// A bin already exists at the requested path.
    #[error("a bin already exists at this path")]
    DuplicateMediaBin,
    /// The requested bin does not exist.
    #[error("bin not found")]
    MediaBinNotFound,
    /// A bin name is invalid.
    #[error("enter a bin name without slashes or control characters")]
    InvalidMediaBinName,
    /// A marker cannot have a negative duration.
    #[error("marker duration must be non-negative")]
    InvalidMarkerDuration,
    /// Marker comment exceeds its length limit or contains NUL.
    #[error("marker comments must be at most 4096 UTF-8 bytes and contain no NUL")]
    InvalidMarkerComment,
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
    /// A multicam source or angle switch was refused, with the reason.
    #[error("{0}")]
    InvalidMulticam(String),
    /// A Stabilise analysis was refused, with the reason.
    #[error("{0}")]
    InvalidStabilisation(&'static str),
    /// A LUT ID was not found.
    #[error("LUT not found")]
    LutNotFound,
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
    /// A ripple delete would cut through a clip on another sync-locked track.
    #[error(
        "a sync-locked track has a clip in the deleted range; delete it too or turn off that track's sync-lock"
    )]
    SyncLockedClipInRange,
    /// A gap to close has a clip in it, or nothing after it.
    #[error("not a gap: {0}")]
    NotAGap(&'static str),
    /// A caption is invalid or would overlap another.
    #[error("invalid caption: {0}")]
    InvalidCaption(&'static str),
    /// The caption does not exist.
    #[error("caption does not exist")]
    CaptionNotFound,
    /// A frame hold targets a non-video clip or a negative time.
    #[error("invalid frame hold: {0}")]
    InvalidClipHold(&'static str),
    /// A time remap targets a non-video or held clip, or does not fit it.
    #[error("invalid time remap: {0}")]
    InvalidTimeRemap(&'static str),
    /// A clip effect change targets a non-video clip or has bad settings.
    #[error("invalid clip effects: {0}")]
    InvalidClipEffects(&'static str),
    /// Two clips would occupy intersecting ranges on one track.
    #[error("clip overlaps another clip on the track")]
    ClipOverlap,
    /// Transition clips are not adjacent or the duration exceeds a clip.
    #[error("transition clips must be adjacent and contain the transition duration")]
    InvalidTransition,
    /// A nested sequence would be made, changed or removed in a way the
    /// project cannot hold.
    #[error("invalid nested sequence: {0}")]
    InvalidNest(&'static str),
    /// An adjustment layer would be imported, relinked or proxied.
    #[error("invalid adjustment layer: {0}")]
    InvalidAdjustmentLayer(&'static str),
    /// A stable ID already exists.
    #[error("object identifier already exists")]
    DuplicateId,
    /// The link group does not exist in the sequence.
    #[error("link not found")]
    LinkNotFound,
    /// The clip group does not exist in the sequence.
    #[error("group not found")]
    GroupNotFound,
    /// A clip group would have fewer than two clips, or a clip in two
    /// groups.
    #[error("invalid clip group: {0}")]
    InvalidGroup(&'static str),
    /// A linked split or duplicate did not name exactly one new clip ID per
    /// affected member, or a new link ID was missing or unexpected.
    #[error(
        "linked edit needs one new clip ID per affected linked clip, and a new link ID exactly when a new group forms"
    )]
    LinkedIdsMismatch,
    /// A clipboard payload has an unsupported version or invalid contents.
    #[error("clipboard payload is invalid or from an unsupported version")]
    InvalidClipboard,
    /// A clip speed is outside 1/10 to 10.
    #[error("clip speed must be from 10% to 1000%")]
    InvalidClipSpeed,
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
