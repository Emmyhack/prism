//! Protocol shape for time remapping (`docs/QUESTIONS.md`, "Time remapping").

use super::clipboard_dtos::time;
use super::protocol::{ProtocolError, RationalTimeDto};
use super::{ClipId, Command, Deserialize, SequenceId, Serialize, TrackId, Uuid};
use prism_timeline::RetimePoint;

/// One control point: clip-local timeline `time` plays source `source`,
/// measured from the clip's source start.
#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TimeRemapPointDto {
    /// Clip-local timeline time.
    pub time: RationalTimeDto,
    /// Source time from the clip's source start.
    pub source: RationalTimeDto,
}

/// The `setClipTimeRemap` operation: reshape how source time flows inside a
/// video clip, or remove the remap with `points` omitted or null.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ClipTimeRemapDto {
    /// Owning sequence.
    pub sequence_id: Uuid,
    /// Owning video track.
    pub track_id: Uuid,
    /// Clip to remap.
    pub clip_id: Uuid,
    /// Control points in time order; absent or null removes the remap.
    #[serde(default)]
    pub points: Option<Vec<TimeRemapPointDto>>,
}

impl ClipTimeRemapDto {
    pub(super) fn into_command(self) -> Result<Command, ProtocolError> {
        Ok(Command::SetClipTimeRemap {
            sequence_id: SequenceId::from_uuid(self.sequence_id),
            track_id: TrackId::from_uuid(self.track_id),
            clip_id: ClipId::from_uuid(self.clip_id),
            points: self.points.map(|points| from_dtos(&points)).transpose()?,
        })
    }
}

/// Points from their protocol shape.
pub(super) fn from_dtos(points: &[TimeRemapPointDto]) -> Result<Vec<RetimePoint>, ProtocolError> {
    points
        .iter()
        .map(|point| {
            Ok(RetimePoint {
                timeline_time: point.time.try_into()?,
                source_time: point.source.try_into()?,
            })
        })
        .collect()
}

/// Points in their protocol shape.
pub(super) fn to_dtos(points: &[RetimePoint]) -> Vec<TimeRemapPointDto> {
    points
        .iter()
        .map(|point| TimeRemapPointDto {
            time: time(point.timeline_time),
            source: time(point.source_time),
        })
        .collect()
}
