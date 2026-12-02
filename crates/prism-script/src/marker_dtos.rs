//! Protocol shapes for clip markers on source media
//! (`docs/QUESTIONS.md`, "Clip markers").

use super::protocol::{ProtocolError, RationalTimeDto};
use super::{Command, Deserialize, MarkerId, MediaAssetId, Serialize, Uuid};
use prism_commands::SourceMarkerCommand;

/// The `addClipMarker` operation: marks a media file at an exact source time.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AddClipMarkerDto {
    /// New marker ID, unused by any sequence or clip marker.
    pub id: Uuid,
    /// Marked media.
    pub media_id: Uuid,
    /// Exact, non-negative source time.
    pub time: RationalTimeDto,
    /// Non-empty label.
    pub label: String,
}

/// The `renameClipMarker` operation.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RenameClipMarkerDto {
    /// Marker to rename.
    pub marker_id: Uuid,
    /// New non-empty label.
    pub label: String,
}

/// The `deleteClipMarker` operation.
#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DeleteClipMarkerDto {
    /// Marker to remove.
    pub marker_id: Uuid,
}

impl AddClipMarkerDto {
    pub(super) fn into_command(self) -> Result<Command, ProtocolError> {
        Ok(Command::SourceMarker(SourceMarkerCommand::Add {
            id: MarkerId::from_uuid(self.id),
            media_id: MediaAssetId::from_uuid(self.media_id),
            time: self.time.try_into()?,
            label: self.label,
        }))
    }
}

impl RenameClipMarkerDto {
    pub(super) fn into_command(self) -> Command {
        Command::SourceMarker(SourceMarkerCommand::Rename {
            marker_id: MarkerId::from_uuid(self.marker_id),
            label: self.label,
        })
    }
}

impl DeleteClipMarkerDto {
    pub(super) fn into_command(self) -> Command {
        Command::SourceMarker(SourceMarkerCommand::Delete {
            marker_id: MarkerId::from_uuid(self.marker_id),
        })
    }
}
