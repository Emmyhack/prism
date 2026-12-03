//! Protocol shape for pointing a clip at other media (`setClipSource`).

use super::protocol::{ProtocolError, RationalTimeDto};
use super::{ClipId, Command, Deserialize, MediaAssetId, SequenceId, Serialize, TrackId, Uuid};

/// The `setClipSource` operation: point a clip at other media and a new
/// source start, keeping its timing, speed, transform, keyframes, fades and
/// links (Studio's Reverse uses it with a reversed render).
#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ClipSourceDto {
    /// Owning sequence.
    pub sequence_id: Uuid,
    /// Owning track.
    pub track_id: Uuid,
    /// Clip to update.
    pub clip_id: Uuid,
    /// New media.
    pub media_id: Uuid,
    /// New non-negative source start.
    pub source_start: RationalTimeDto,
}

impl ClipSourceDto {
    pub(super) fn into_command(self) -> Result<Command, ProtocolError> {
        Ok(Command::SetClipSource {
            sequence_id: SequenceId::from_uuid(self.sequence_id),
            track_id: TrackId::from_uuid(self.track_id),
            clip_id: ClipId::from_uuid(self.clip_id),
            media_id: MediaAssetId::from_uuid(self.media_id),
            source_start: self.source_start.try_into()?,
        })
    }
}
