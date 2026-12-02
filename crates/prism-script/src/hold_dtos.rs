//! Protocol shape for frame hold (`docs/QUESTIONS.md`, "Frame hold").

use super::protocol::{ProtocolError, RationalTimeDto};
use super::{ClipId, Command, Deserialize, SequenceId, Serialize, TrackId, Uuid};

/// The `setClipHold` operation: hold a video clip on the frame at a source
/// time, or release it with `hold` omitted or null.
#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ClipHoldDto {
    /// Owning sequence.
    pub sequence_id: Uuid,
    /// Owning video track.
    pub track_id: Uuid,
    /// Clip to hold.
    pub clip_id: Uuid,
    /// Held source time; absent or null plays the clip normally.
    #[serde(default)]
    pub hold: Option<RationalTimeDto>,
}

impl ClipHoldDto {
    pub(super) fn into_command(self) -> Result<Command, ProtocolError> {
        Ok(Command::SetClipHold {
            sequence_id: SequenceId::from_uuid(self.sequence_id),
            track_id: TrackId::from_uuid(self.track_id),
            clip_id: ClipId::from_uuid(self.clip_id),
            hold: self.hold.map(TryInto::try_into).transpose()?,
        })
    }
}
