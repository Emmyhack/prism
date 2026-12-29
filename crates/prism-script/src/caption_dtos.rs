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
    /// Its own caption style, or null (or missing) when it uses its track's
    /// (`docs/QUESTIONS.md`, "Caption styles for one caption").
    #[serde(default)]
    pub style: Option<super::CaptionStyleDto>,
    /// Who says it, or missing when no speaker is named
    /// (`docs/QUESTIONS.md`, "Speaker identification (#720)").
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub speaker: Option<String>,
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
            style: value.style.map(Into::into),
            speaker: value.speaker,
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
        style: caption.style.map(Into::into),
        speaker: caption.speaker.clone(),
    }
}

/// `addCaptionTrack`: an empty track after the others, made active
/// (`docs/QUESTIONS.md`, "Caption tracks"). Tracks are numbered from 0 in
/// the order the snapshot lists them.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CaptionTrackAddDto {
    /// Owning sequence.
    pub sequence_id: Uuid,
    /// Its name, unique within the sequence.
    pub name: String,
}

/// `selectCaptionTrack` and `deleteCaptionTrack`.
#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CaptionTrackIndexDto {
    /// Owning sequence.
    pub sequence_id: Uuid,
    /// Position of the track.
    pub index: usize,
}

/// `renameCaptionTrack`.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CaptionTrackRenameDto {
    /// Owning sequence.
    pub sequence_id: Uuid,
    /// Position of the track.
    pub index: usize,
    /// The new name, unique within the sequence.
    pub name: String,
}

/// `showCaptionTrackWith`: a second track Program and burn-in draw with
/// the active one, or null for none.
#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CaptionTrackShowDto {
    /// Owning sequence.
    pub sequence_id: Uuid,
    /// Position of the track, or null.
    pub index: Option<usize>,
}

/// `setCaptionTrackLanguage`: a track's ISO 639-2 language, or null.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CaptionTrackLanguageDto {
    /// Owning sequence.
    pub sequence_id: Uuid,
    /// Position of the track.
    pub index: usize,
    /// Three lowercase letters, such as `eng`, or null to clear it.
    pub language: Option<String>,
}

/// `replaceTrackCaptions`: every caption of one track, active or not.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CaptionTrackReplaceDto {
    /// Owning sequence.
    pub sequence_id: Uuid,
    /// Position of the track.
    pub index: usize,
    /// The new captions, in any order.
    pub captions: Vec<CaptionDto>,
}

impl CaptionTrackAddDto {
    pub(super) fn into_command(self) -> Command {
        Command::Caption(CaptionCommand::AddTrack {
            sequence_id: SequenceId::from_uuid(self.sequence_id),
            name: self.name,
        })
    }
}

impl CaptionTrackIndexDto {
    pub(super) fn into_command(self, delete: bool) -> Command {
        let (sequence_id, index) = (SequenceId::from_uuid(self.sequence_id), self.index);
        Command::Caption(if delete {
            CaptionCommand::RemoveTrack { sequence_id, index }
        } else {
            CaptionCommand::SelectTrack { sequence_id, index }
        })
    }
}

impl CaptionTrackRenameDto {
    pub(super) fn into_command(self) -> Command {
        Command::Caption(CaptionCommand::RenameTrack {
            sequence_id: SequenceId::from_uuid(self.sequence_id),
            index: self.index,
            name: self.name,
        })
    }
}

impl CaptionTrackShowDto {
    pub(super) fn into_command(self) -> Command {
        Command::Caption(CaptionCommand::ShowTrackWith {
            sequence_id: SequenceId::from_uuid(self.sequence_id),
            index: self.index,
        })
    }
}

impl CaptionTrackLanguageDto {
    pub(super) fn into_command(self) -> Command {
        Command::Caption(CaptionCommand::SetTrackLanguage {
            sequence_id: SequenceId::from_uuid(self.sequence_id),
            index: self.index,
            language: self.language,
        })
    }
}

impl CaptionTrackReplaceDto {
    pub(super) fn into_command(self) -> Result<Command, ProtocolError> {
        Ok(Command::Caption(CaptionCommand::ReplaceTrack {
            sequence_id: SequenceId::from_uuid(self.sequence_id),
            index: self.index,
            captions: self
                .captions
                .into_iter()
                .map(Caption::try_from)
                .collect::<Result<_, _>>()?,
        }))
    }
}

/// A caption track as the project snapshot shows it.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CaptionTrackSnapshotDto {
    /// The track's name.
    pub name: String,
    /// Its ISO 639-2 language, or null.
    pub language: Option<String>,
    /// Its own caption style, or null when it uses the sequence's.
    pub style: Option<super::CaptionStyleDto>,
    /// Its captions in time order.
    pub captions: Vec<CaptionDto>,
}

/// A sequence's caption tracks for the snapshot, the active one included.
pub(super) fn caption_track_dtos(
    project: &prism_project::Project,
    sequence_id: SequenceId,
) -> Vec<CaptionTrackSnapshotDto> {
    project
        .caption_tracks(sequence_id)
        .tracks
        .into_iter()
        .map(|track| CaptionTrackSnapshotDto {
            name: track.name,
            language: track.language,
            style: track.style.map(Into::into),
            captions: track.captions.iter().map(caption_dto).collect(),
        })
        .collect()
}
