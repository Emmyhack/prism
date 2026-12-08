//! Protocol shape for clip blend modes (`docs/QUESTIONS.md`, "Blend modes").

use super::{ClipId, Command, Deserialize, SequenceId, Serialize, TrackId, Uuid};
use prism_project::ClipBlendMode;

/// How a video clip combines with the tracks beneath it.
#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum BlendModeDto {
    /// Covers the tracks beneath.
    #[default]
    Normal,
    /// Darkens: multiplies with the tracks beneath.
    Multiply,
    /// Lightens: the inverse of multiplying the inverses.
    Screen,
    /// Adds to the tracks beneath, clipped at white.
    Add,
    /// Multiplies the darks and screens the lights of the tracks beneath.
    Overlay,
}

impl BlendModeDto {
    /// Whether this is the default, so it can be left out of a snapshot.
    #[must_use]
    pub fn is_normal(&self) -> bool {
        *self == Self::Normal
    }
}

impl From<BlendModeDto> for ClipBlendMode {
    fn from(value: BlendModeDto) -> Self {
        match value {
            BlendModeDto::Normal => Self::Normal,
            BlendModeDto::Multiply => Self::Multiply,
            BlendModeDto::Screen => Self::Screen,
            BlendModeDto::Add => Self::Add,
            BlendModeDto::Overlay => Self::Overlay,
        }
    }
}

impl From<ClipBlendMode> for BlendModeDto {
    fn from(value: ClipBlendMode) -> Self {
        match value {
            ClipBlendMode::Normal => Self::Normal,
            ClipBlendMode::Multiply => Self::Multiply,
            ClipBlendMode::Screen => Self::Screen,
            ClipBlendMode::Add => Self::Add,
            ClipBlendMode::Overlay => Self::Overlay,
        }
    }
}

/// The `setClipBlendMode` operation.
#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ClipBlendModeDto {
    /// Owning sequence.
    pub sequence_id: Uuid,
    /// Owning video track.
    pub track_id: Uuid,
    /// Clip to update.
    pub clip_id: Uuid,
    /// New blend mode.
    pub mode: BlendModeDto,
}

impl ClipBlendModeDto {
    pub(super) fn into_command(self) -> Command {
        Command::SetClipBlendMode {
            sequence_id: SequenceId::from_uuid(self.sequence_id),
            track_id: TrackId::from_uuid(self.track_id),
            clip_id: ClipId::from_uuid(self.clip_id),
            mode: self.mode.into(),
        }
    }
}
