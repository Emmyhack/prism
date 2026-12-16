//! Protocol shapes for captions (`docs/QUESTIONS.md`, "Captions").

use super::protocol::{ProtocolError, RationalTimeDto};
use super::{Command, Deserialize, SequenceId, Serialize, Uuid};
use prism_commands::CaptionCommand;
use prism_core::CaptionId;
use prism_project::Caption;

/// One caption on the wire: text shown from `start` for `duration`.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CaptionDto {
    /// Stable caption ID.
    pub id: Uuid,
    /// Exact sequence start.
    pub start: RationalTimeDto,
    /// Exact positive duration.
    pub duration: RationalTimeDto,
    /// Non-empty text; lines are separated by `\n`.
    pub text: String,
}

impl TryFrom<CaptionDto> for Caption {
    type Error = ProtocolError;

    fn try_from(value: CaptionDto) -> Result<Self, Self::Error> {
        Ok(Self {
            id: CaptionId::from_uuid(value.id),
            start: value.start.try_into()?,
            duration: value.duration.try_into()?,
            text: value.text,
            words: Vec::new(),
        })
    }
}

/// The `addCaption` and `updateCaption` operations.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CaptionChangeDto {
    /// Owning sequence.
    pub sequence_id: Uuid,
    /// The caption (its ID names it for `updateCaption`).
    pub caption: CaptionDto,
}

/// The `deleteCaption` operation.
#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CaptionDeleteDto {
    /// Owning sequence.
    pub sequence_id: Uuid,
    /// Caption to remove.
    pub caption_id: Uuid,
}

/// The `replaceCaptions` operation: every caption of a sequence at once.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CaptionReplaceDto {
    /// Owning sequence.
    pub sequence_id: Uuid,
    /// The new captions, in any order.
    pub captions: Vec<CaptionDto>,
}

impl CaptionChangeDto {
    pub(super) fn into_command(self, update: bool) -> Result<Command, ProtocolError> {
        let sequence_id = SequenceId::from_uuid(self.sequence_id);
        let caption = self.caption.try_into()?;
        Ok(Command::Caption(if update {
            CaptionCommand::Update {
                sequence_id,
                caption,
            }
        } else {
            CaptionCommand::Add {
                sequence_id,
                caption,
            }
        }))
    }
}

impl CaptionDeleteDto {
    pub(super) fn into_command(self) -> Command {
        Command::Caption(CaptionCommand::Delete {
            sequence_id: SequenceId::from_uuid(self.sequence_id),
            caption_id: CaptionId::from_uuid(self.caption_id),
        })
    }
}

impl CaptionReplaceDto {
    pub(super) fn into_command(self) -> Result<Command, ProtocolError> {
        Ok(Command::Caption(CaptionCommand::Replace {
            sequence_id: SequenceId::from_uuid(self.sequence_id),
            captions: self
                .captions
                .into_iter()
                .map(Caption::try_from)
                .collect::<Result<_, _>>()?,
        }))
    }
}

/// A caption as the project snapshot shows it.
pub(super) fn caption_dto(caption: &Caption) -> CaptionDto {
    CaptionDto {
        id: caption.id.as_uuid(),
        start: super::clipboard_dtos::time(caption.start),
        duration: super::clipboard_dtos::time(caption.duration),
        text: caption.text.clone(),
    }
}
