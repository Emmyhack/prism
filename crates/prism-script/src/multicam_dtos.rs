//! Protocol shape for multicam (`docs/QUESTIONS.md`, "Multicam (#508)").

use super::protocol::{ProtocolError, RationalTimeDto};
use super::{ClipId, Command, Deserialize, SequenceId, Serialize, TrackId, Uuid};
use prism_core::{MediaAssetId, MulticamId};
use prism_project::{ClipAngle, MulticamAngle, MulticamSource};

/// One angle of a multicam source.
#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MulticamAngleDto {
    /// The angle's media.
    pub media_id: Uuid,
    /// How far into the source's shared time this file starts; never
    /// negative.
    pub delay: RationalTimeDto,
}

/// The `createMulticamSource` operation, and a source in the snapshot.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MulticamSourceDto {
    /// The source's ID.
    pub id: Uuid,
    /// What the Project panel shows.
    pub name: String,
    /// 2 to 9 angles, angle 1 first.
    pub angles: Vec<MulticamAngleDto>,
    /// The angle (from 0) whose sound plays throughout; absent or null for
    /// the sound to follow the picture.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sound_angle: Option<usize>,
}

impl MulticamSourceDto {
    pub(super) fn into_command(self) -> Result<Command, ProtocolError> {
        Ok(Command::CreateMulticamSource {
            source: MulticamSource {
                id: MulticamId::from_uuid(self.id),
                name: self.name,
                angles: self
                    .angles
                    .into_iter()
                    .map(|angle| {
                        Ok(MulticamAngle {
                            media_id: MediaAssetId::from_uuid(angle.media_id),
                            delay: angle.delay.try_into()?,
                        })
                    })
                    .collect::<Result<_, ProtocolError>>()?,
                sound_angle: self.sound_angle,
            },
        })
    }
}

impl From<&MulticamSource> for MulticamSourceDto {
    fn from(source: &MulticamSource) -> Self {
        Self {
            id: source.id.as_uuid(),
            name: source.name.clone(),
            angles: source
                .angles
                .iter()
                .map(|angle| MulticamAngleDto {
                    media_id: angle.media_id.as_uuid(),
                    delay: super::clipboard_dtos::time(angle.delay),
                })
                .collect(),
            sound_angle: source.sound_angle,
        }
    }
}

/// The `removeMulticamSource` operation: remove a source no clip uses.
#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RemoveMulticamSourceDto {
    /// The source.
    pub id: Uuid,
}

impl RemoveMulticamSourceDto {
    pub(super) fn into_command(self) -> Command {
        Command::RemoveMulticamSource {
            id: MulticamId::from_uuid(self.id),
        }
    }
}

/// The `setMulticamSound` operation.
#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MulticamSoundDto {
    /// The source.
    pub id: Uuid,
    /// The angle (from 0) whose sound plays throughout; absent or null for
    /// the sound to follow the picture.
    #[serde(default)]
    pub sound_angle: Option<usize>,
}

impl MulticamSoundDto {
    pub(super) fn into_command(self) -> Command {
        Command::SetMulticamSound {
            id: MulticamId::from_uuid(self.id),
            sound_angle: self.sound_angle,
        }
    }
}

/// The `setClipAngle` operation: play an angle of a multicam source in a
/// clip.
#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ClipAngleChangeDto {
    /// Owning sequence.
    pub sequence_id: Uuid,
    /// Owning track.
    pub track_id: Uuid,
    /// The clip.
    pub clip_id: Uuid,
    /// The multicam source.
    pub multicam_id: Uuid,
    /// The angle, from 0.
    pub angle: usize,
}

impl ClipAngleChangeDto {
    pub(super) fn into_command(self) -> Command {
        Command::SetClipAngle {
            sequence_id: SequenceId::from_uuid(self.sequence_id),
            track_id: TrackId::from_uuid(self.track_id),
            clip_id: ClipId::from_uuid(self.clip_id),
            multicam_id: MulticamId::from_uuid(self.multicam_id),
            angle: self.angle,
        }
    }
}

/// Which multicam source and angle a clip plays.
#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ClipAngleDto {
    /// The multicam source.
    pub multicam_id: Uuid,
    /// The angle, from 0.
    pub angle: usize,
}

impl From<ClipAngle> for ClipAngleDto {
    fn from(angle: ClipAngle) -> Self {
        Self {
            multicam_id: angle.source.as_uuid(),
            angle: angle.angle,
        }
    }
}

impl From<ClipAngleDto> for ClipAngle {
    fn from(angle: ClipAngleDto) -> Self {
        Self {
            source: MulticamId::from_uuid(angle.multicam_id),
            angle: angle.angle,
        }
    }
}
