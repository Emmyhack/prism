//! Protocol shape for Clip Enable (`docs/QUESTIONS.md`, "Clip Enable
//! (#682)").

use super::{ClipId, Command, Deserialize, SequenceId, Serialize, Uuid};

/// Clips are enabled unless a snapshot says otherwise.
pub(super) const fn enabled() -> bool {
    true
}

/// Whether a snapshot can leave `enabled` out.
#[allow(clippy::trivially_copy_pass_by_ref)]
pub(super) const fn is_enabled(enabled: &bool) -> bool {
    *enabled
}

/// The `setClipsEnabled` operation.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ClipsEnabledDto {
    /// Owning sequence.
    pub sequence_id: Uuid,
    /// Clips to update, in that sequence.
    pub clip_ids: Vec<Uuid>,
    /// Whether they are shown and heard (true) or left out of the picture
    /// and the mix (false).
    pub enabled: bool,
}

impl ClipsEnabledDto {
    pub(super) fn into_command(self) -> Command {
        Command::SetClipsEnabled {
            sequence_id: SequenceId::from_uuid(self.sequence_id),
            clip_ids: self.clip_ids.into_iter().map(ClipId::from_uuid).collect(),
            enabled: self.enabled,
        }
    }
}
