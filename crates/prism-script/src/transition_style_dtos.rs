//! Protocol shape for changing a video transition and for the direction and
//! softness of Wipe, Push and Slide (`docs/QUESTIONS.md`, "Wipe, push and
//! slide transitions").

use super::{Command, Deserialize, ProtocolError, SequenceId, Serialize, TransitionKindDto, Uuid};
use prism_core::TransitionId;
use prism_project::{TransitionDirection, TransitionKind, TransitionSettings};

/// The way a wipe's edge or a pushed or sliding picture moves.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum TransitionDirectionDto {
    /// Toward the left.
    Left,
    /// Toward the right.
    Right,
    /// Upward.
    Up,
    /// Downward.
    Down,
}

impl From<TransitionDirectionDto> for TransitionDirection {
    fn from(value: TransitionDirectionDto) -> Self {
        match value {
            TransitionDirectionDto::Left => Self::Left,
            TransitionDirectionDto::Right => Self::Right,
            TransitionDirectionDto::Up => Self::Up,
            TransitionDirectionDto::Down => Self::Down,
        }
    }
}

impl From<TransitionDirection> for TransitionDirectionDto {
    fn from(value: TransitionDirection) -> Self {
        match value {
            TransitionDirection::Left => Self::Left,
            TransitionDirection::Right => Self::Right,
            TransitionDirection::Up => Self::Up,
            TransitionDirection::Down => Self::Down,
        }
    }
}

/// The `setTransitionStyle` operation: a video transition becomes `kind`.
/// `direction` applies to wipe, push and slide (default left); `softness`,
/// 0 to 50 percent, to wipe only (default 0, a hard edge).
#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TransitionStyleChangeDto {
    /// Owning sequence.
    pub sequence_id: Uuid,
    /// Video transition to update.
    pub transition_id: Uuid,
    /// New video kind.
    pub kind: TransitionKindDto,
    /// Direction of movement.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub direction: Option<TransitionDirectionDto>,
    /// Wipe edge softness in percent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub softness: Option<u8>,
}

impl TransitionStyleChangeDto {
    pub(super) fn into_command(self) -> Result<Command, ProtocolError> {
        let kind = TransitionKind::from(self.kind);
        // A direction given to a kind that does not move is a mistake, even
        // the default one.
        if self.direction.is_some() && !kind.moves() {
            return Err(ProtocolError::InvalidTransitionStyle);
        }
        let settings = TransitionSettings {
            direction: self.direction.map(Into::into).unwrap_or_default(),
            softness: self.softness.unwrap_or(0),
        };
        if (self.softness.is_some() && kind != TransitionKind::Wipe) || !settings.suits(kind) {
            return Err(ProtocolError::InvalidTransitionStyle);
        }
        Ok(Command::SetTransitionStyle {
            sequence_id: SequenceId::from_uuid(self.sequence_id),
            transition_id: TransitionId::from_uuid(self.transition_id),
            kind,
            settings,
        })
    }
}
