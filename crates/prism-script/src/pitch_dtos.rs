//! Protocol shape for Maintain Audio Pitch (`docs/QUESTIONS.md`, "Maintain
//! Audio Pitch (#572)").

use super::{ClipId, Command, Deserialize, SequenceId, Serialize, TrackId, Uuid};

/// Pitch is kept unless a clip says otherwise.
pub(super) const fn keeps_pitch() -> bool {
    true
}

/// Whether a snapshot can leave `maintainPitch` out.
#[allow(clippy::trivially_copy_pass_by_ref)]
pub(super) const fn is_kept(maintain: &bool) -> bool {
    *maintain
}

/// The `setClipMaintainPitch` operation.
#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ClipMaintainPitchDto {
    /// Owning sequence.
    pub sequence_id: Uuid,
    /// Owning audio track.
    pub track_id: Uuid,
    /// Clip to update.
    pub clip_id: Uuid,
    /// Whether a re-timed clip keeps its pitch (true) or lets it follow its
    /// speed like tape (false).
    pub maintain: bool,
}

impl ClipMaintainPitchDto {
    pub(super) fn into_command(self) -> Command {
        Command::SetClipMaintainPitch {
            sequence_id: SequenceId::from_uuid(self.sequence_id),
            track_id: TrackId::from_uuid(self.track_id),
            clip_id: ClipId::from_uuid(self.clip_id),
            maintain: self.maintain,
        }
    }
}
