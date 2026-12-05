//! Protocol shapes for clip markers on source media
//! (`docs/QUESTIONS.md`, "Clip markers").

use super::protocol::{ProtocolError, RationalTimeDto};
use super::{Command, Deserialize, MarkerId, MediaAssetId, Serialize, Uuid};
use prism_commands::SourceMarkerCommand;
use prism_project::MarkerColor;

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

/// A marker colour on the wire: `"amber"` (the default), `"red"`, `"rose"`,
/// `"violet"`, `"blue"`, `"cyan"`, `"green"` or `"yellow"`.
#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum MarkerColorDto {
    /// The default.
    Amber,
    /// Red.
    Red,
    /// Rose.
    Rose,
    /// Violet.
    Violet,
    /// Blue.
    Blue,
    /// Cyan.
    Cyan,
    /// Green.
    Green,
    /// Yellow.
    Yellow,
}

impl From<MarkerColorDto> for MarkerColor {
    fn from(value: MarkerColorDto) -> Self {
        match value {
            MarkerColorDto::Amber => Self::Amber,
            MarkerColorDto::Red => Self::Red,
            MarkerColorDto::Rose => Self::Rose,
            MarkerColorDto::Violet => Self::Violet,
            MarkerColorDto::Blue => Self::Blue,
            MarkerColorDto::Cyan => Self::Cyan,
            MarkerColorDto::Green => Self::Green,
            MarkerColorDto::Yellow => Self::Yellow,
        }
    }
}

impl From<MarkerColor> for MarkerColorDto {
    fn from(value: MarkerColor) -> Self {
        match value {
            MarkerColor::Amber => Self::Amber,
            MarkerColor::Red => Self::Red,
            MarkerColor::Rose => Self::Rose,
            MarkerColor::Violet => Self::Violet,
            MarkerColor::Blue => Self::Blue,
            MarkerColor::Cyan => Self::Cyan,
            MarkerColor::Green => Self::Green,
            MarkerColor::Yellow => Self::Yellow,
        }
    }
}

/// The `setMarkerColor` operation: colours a sequence or clip marker.
#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MarkerColorChangeDto {
    /// Marker to colour (sequence or clip marker).
    pub marker_id: Uuid,
    /// New colour.
    pub color: MarkerColorDto,
}

impl MarkerColorChangeDto {
    pub(super) fn into_command(self) -> Command {
        Command::SetMarkerColor {
            marker_id: MarkerId::from_uuid(self.marker_id),
            color: self.color.into(),
        }
    }
}

/// The `setMarkerDuration` operation for sequence and source markers.
#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MarkerDurationChangeDto {
    /// Marker to resize.
    pub marker_id: Uuid,
    /// Exact duration. Zero restores a point marker.
    pub duration: RationalTimeDto,
}

impl MarkerDurationChangeDto {
    pub(super) fn into_command(self) -> Result<Command, ProtocolError> {
        Ok(Command::SetMarkerDuration {
            marker_id: MarkerId::from_uuid(self.marker_id),
            duration: self.duration.try_into()?,
        })
    }
}

/// The `setMarkerComment` operation for either kind of marker.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MarkerCommentChangeDto {
    /// Marker to update.
    pub marker_id: Uuid,
    /// New comment. An empty string clears it.
    pub comment: String,
}

impl MarkerCommentChangeDto {
    pub(super) fn into_command(self) -> Command {
        Command::SetMarkerComment {
            marker_id: MarkerId::from_uuid(self.marker_id),
            comment: self.comment,
        }
    }
}
