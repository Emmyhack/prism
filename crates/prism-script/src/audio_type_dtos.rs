//! Protocol shape for audio clip types (`docs/QUESTIONS.md`, "Sound panel").

use super::{ClipId, Command, Deserialize, SequenceId, Serialize, TrackId, Uuid};
use prism_project::AudioClipType;

/// What an audio clip holds.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum AudioTypeDto {
    /// Speech: interviews, voice-over, presenters.
    Dialogue,
    /// Music beds and songs.
    Music,
    /// Sound effects.
    Sfx,
    /// Room tone and background atmosphere.
    Ambience,
}

impl From<AudioTypeDto> for AudioClipType {
    fn from(value: AudioTypeDto) -> Self {
        match value {
            AudioTypeDto::Dialogue => Self::Dialogue,
            AudioTypeDto::Music => Self::Music,
            AudioTypeDto::Sfx => Self::Sfx,
            AudioTypeDto::Ambience => Self::Ambience,
        }
    }
}

impl From<AudioClipType> for AudioTypeDto {
    fn from(value: AudioClipType) -> Self {
        match value {
            AudioClipType::Dialogue => Self::Dialogue,
            AudioClipType::Music => Self::Music,
            AudioClipType::Sfx => Self::Sfx,
            AudioClipType::Ambience => Self::Ambience,
        }
    }
}

/// The `setClipAudioType` operation.
#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ClipAudioTypeDto {
    /// Owning sequence.
    pub sequence_id: Uuid,
    /// Owning audio track.
    pub track_id: Uuid,
    /// Clip to update.
    pub clip_id: Uuid,
    /// New type; `null` clears it.
    pub audio_type: Option<AudioTypeDto>,
}

impl ClipAudioTypeDto {
    pub(super) fn into_command(self) -> Command {
        Command::SetClipAudioType {
            sequence_id: SequenceId::from_uuid(self.sequence_id),
            track_id: TrackId::from_uuid(self.track_id),
            clip_id: ClipId::from_uuid(self.clip_id),
            kind: self.audio_type.map(Into::into),
        }
    }
}
