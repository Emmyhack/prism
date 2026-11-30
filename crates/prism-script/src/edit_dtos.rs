//! Protocol shapes for insert and overwrite edits.

use super::protocol::{LinkedClipIdDto, ProtocolError, RationalTimeDto};
use super::{
    ClipId, Command, Deserialize, LinkId, MediaAssetId, SequenceId, Serialize, TrackId, Uuid,
};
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

/// A time range on target tracks, for `liftRange` and `extractRange`.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RangeDto {
    /// Owning sequence.
    pub sequence_id: Uuid,
    /// Distinct unlocked target tracks.
    pub track_ids: Vec<Uuid>,
    /// Exact range start.
    pub start: RationalTimeDto,
    /// Exact range end, after `start`.
    pub end: RationalTimeDto,
    /// New IDs for the trailing part of clips spanning the whole range.
    #[serde(default)]
    pub split_ids: Vec<LinkedClipIdDto>,
}

impl RangeDto {
    /// Converts to `LiftRange`, or to `ExtractRange` when `extract` is set.
    pub(super) fn into_command(self, extract: bool) -> Result<Command, ProtocolError> {
        let sequence_id = SequenceId::from_uuid(self.sequence_id);
        let track_ids = self.track_ids.into_iter().map(TrackId::from_uuid).collect();
        let start = self.start.try_into()?;
        let end = self.end.try_into()?;
        let split_ids = self.split_ids.into_iter().map(Into::into).collect();
        Ok(if extract {
            Command::ExtractRange {
                sequence_id,
                track_ids,
                start,
                end,
                split_ids,
            }
        } else {
            Command::LiftRange {
                sequence_id,
                track_ids,
                start,
                end,
                split_ids,
            }
        })
    }
}
