//! Protocol shapes for insert and overwrite edits.

use super::protocol::{ProtocolError, RationalTimeDto};
use super::{ClipId, Deserialize, LinkId, MediaAssetId, Serialize, TrackId, Uuid};
use prism_commands::{EditPlacement, SplitLinkId};

/// One source range placed on one target track.
#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EditPlacementDto {
    /// Target track; must be unlocked.
    pub track_id: Uuid,
    /// Caller-chosen ID for the new clip.
    pub clip_id: Uuid,
    /// Source media.
    pub media_id: Uuid,
    /// Start in source time.
    pub source_start: RationalTimeDto,
    /// Positive source duration, equal across one edit's placements.
    pub source_duration: RationalTimeDto,
}

impl TryFrom<EditPlacementDto> for EditPlacement {
    type Error = ProtocolError;

    fn try_from(value: EditPlacementDto) -> Result<Self, Self::Error> {
        Ok(Self {
            track_id: TrackId::from_uuid(value.track_id),
            clip_id: ClipId::from_uuid(value.clip_id),
            media_id: MediaAssetId::from_uuid(value.media_id),
            source_start: value.source_start.try_into()?,
            source_duration: value.source_duration.try_into()?,
        })
    }
}

/// The new link ID for the right-hand side of a group an insert splits.
#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SplitLinkIdDto {
    /// Existing group that keeps the material before the edit point.
    pub link_id: Uuid,
    /// Caller-chosen ID for the group formed after the edit point.
    pub new_link_id: Uuid,
}

impl From<SplitLinkIdDto> for SplitLinkId {
    fn from(value: SplitLinkIdDto) -> Self {
        Self {
            link_id: LinkId::from_uuid(value.link_id),
            new_link_id: LinkId::from_uuid(value.new_link_id),
        }
    }
}

/// Converts every placement, failing on the first invalid time.
pub(super) fn placements(
    values: Vec<EditPlacementDto>,
) -> Result<Vec<EditPlacement>, ProtocolError> {
    values.into_iter().map(EditPlacement::try_from).collect()
}
