//! Protocol shape for clip frame sampling (`docs/QUESTIONS.md`, "Smooth
//! slow motion (#565)").

use super::{ClipId, Command, Deserialize, SequenceId, Serialize, TrackId, Uuid};
use prism_project::FrameSampling;

/// How a retimed video clip makes the frames between its source frames.
#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum FrameSamplingDto {
    /// The nearest source frame.
    #[default]
    Nearest,
    /// The two neighbouring source frames mixed.
    Blend,
    /// New frames drawn along the motion.
    OpticalFlow,
}

impl FrameSamplingDto {
    /// Whether this is the default, so it can be left out of a snapshot.
    #[must_use]
    pub fn is_nearest(&self) -> bool {
        *self == Self::Nearest
    }
}

impl From<FrameSamplingDto> for FrameSampling {
    fn from(value: FrameSamplingDto) -> Self {
        match value {
            FrameSamplingDto::Nearest => Self::Nearest,
            FrameSamplingDto::Blend => Self::Blend,
            FrameSamplingDto::OpticalFlow => Self::OpticalFlow,
        }
    }
}

impl From<FrameSampling> for FrameSamplingDto {
    fn from(value: FrameSampling) -> Self {
        match value {
            FrameSampling::Nearest => Self::Nearest,
            FrameSampling::Blend => Self::Blend,
            FrameSampling::OpticalFlow => Self::OpticalFlow,
        }
    }
}

/// The `setClipFrameSampling` operation.
#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ClipFrameSamplingDto {
    /// Owning sequence.
    pub sequence_id: Uuid,
    /// Owning video track.
    pub track_id: Uuid,
    /// Clip to update.
    pub clip_id: Uuid,
    /// New setting.
    pub sampling: FrameSamplingDto,
}

impl ClipFrameSamplingDto {
    pub(super) fn into_command(self) -> Command {
        Command::SetClipFrameSampling {
            sequence_id: SequenceId::from_uuid(self.sequence_id),
            track_id: TrackId::from_uuid(self.track_id),
            clip_id: ClipId::from_uuid(self.clip_id),
            sampling: self.sampling.into(),
        }
    }
}
