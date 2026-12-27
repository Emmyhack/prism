//! Protocol shape for changing a video transition: the direction of Wipe,
//! Push and Slide, the softness of Wipe, Iris and Clock Wipe, and the colour
//! of Dip to Color (`docs/QUESTIONS.md`, "Wipe, push and slide transitions"
//! and "Iris and clock wipes").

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
/// 0 to 50 percent, to wipe, the irises and clock wipe (default 0, a hard
/// edge); `color`, `#rrggbb`, to dip to color only (default black).
#[derive(Clone, Debug, Deserialize, Serialize)]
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
    /// Dip to color's colour as `#rrggbb`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
}

/// `colour` as `#rrggbb`.
#[must_use]
pub fn hex_colour([red, green, blue]: [u8; 3]) -> String {
    format!("#{red:02x}{green:02x}{blue:02x}")
}

/// `#rrggbb` (either case) as RGB.
fn parse_hex_colour(text: &str) -> Option<[u8; 3]> {
    let digits = text.strip_prefix('#')?;
    if digits.len() != 6 || !digits.chars().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    let channel = |at: usize| u8::from_str_radix(&digits[at..at + 2], 16).ok();
    Some([channel(0)?, channel(2)?, channel(4)?])
}

impl TransitionStyleChangeDto {
    pub(super) fn into_command(self) -> Result<Command, ProtocolError> {
        let kind = TransitionKind::from(self.kind);
        // A direction given to a kind that does not move is a mistake, even
        // the default one.
        if self.direction.is_some() && !kind.moves() {
            return Err(ProtocolError::InvalidTransitionStyle);
        }
        if (self.softness.is_some() && !kind.soft_edged())
            || (self.color.is_some() && kind != TransitionKind::DipToColour)
        {
            return Err(ProtocolError::InvalidTransitionStyle);
        }
        let colour = match &self.color {
            Some(text) => parse_hex_colour(text).ok_or(ProtocolError::InvalidTransitionStyle)?,
            None => [0; 3],
        };
        let settings = TransitionSettings {
            direction: self.direction.map(Into::into).unwrap_or_default(),
            softness: self.softness.unwrap_or(0),
            colour,
        };
        if !settings.suits(kind) {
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
