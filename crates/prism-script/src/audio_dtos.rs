//! Protocol shapes for the Task 8 audio mix control operations.

use super::protocol::{ProtocolError, RationalTimeDto};
use super::{ClipId, Command, Deserialize, SequenceId, Serialize, TrackId, Uuid};
use prism_commands::AudioCommand;

/// The `setTrackGain` operation: linear gain from 0 to 4 on an audio track.
#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TrackGainDto {
    /// Owning sequence.
    pub sequence_id: Uuid,
    /// Audio track to update.
    pub track_id: Uuid,
    /// New linear gain.
    pub gain: f32,
}

/// The `setTrackPan` operation: pan from -1 (left) to 1 (right).
#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TrackPanDto {
    /// Owning sequence.
    pub sequence_id: Uuid,
    /// Audio track to update.
    pub track_id: Uuid,
    /// New pan position.
    pub pan: f32,
}

/// The `setTrackEffects` operation.
#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TrackEffectsDto {
    /// Owning sequence.
    pub sequence_id: Uuid,
    /// Audio track to update.
    pub track_id: Uuid,
    /// Stereo width from 0 to 2, with 1 neutral.
    pub stereo_width: f32,
    /// Invert the polarity of both channels.
    pub invert_polarity: bool,
}

impl TrackEffectsDto {
    pub(super) fn into_command(self) -> Command {
        Command::Audio(AudioCommand::SetTrackEffects {
            sequence_id: SequenceId::from_uuid(self.sequence_id),
            track_id: TrackId::from_uuid(self.track_id),
            stereo_width: self.stereo_width,
            invert_polarity: self.invert_polarity,
        })
    }
}

/// The `setTrackLimiter` operation.
#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TrackLimiterDto {
    /// Owning sequence.
    pub sequence_id: Uuid,
    /// Audio track to update.
    pub track_id: Uuid,
    /// Ceiling in dBFS, or null to bypass.
    pub ceiling_db: Option<f32>,
}

impl TrackLimiterDto {
    pub(super) fn into_command(self) -> Command {
        Command::Audio(AudioCommand::SetTrackLimiter {
            sequence_id: SequenceId::from_uuid(self.sequence_id),
            track_id: TrackId::from_uuid(self.track_id),
            ceiling_db: self.ceiling_db,
        })
    }
}

/// Ducking settings in the `setTrackDucking` operation; omitted fields take
/// their defaults.
#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct DuckingDto {
    /// Attenuation while speech plays, 1 to 40 dB.
    #[serde(default = "default_depth")]
    pub depth_db: f32,
    /// Voice level counting as speech, -70 to -10 dBFS.
    #[serde(default = "default_threshold")]
    pub threshold_db: f32,
    /// Fall and rise time, 10 to 2000 ms.
    #[serde(default = "default_fade")]
    pub fade_ms: f32,
}

fn default_depth() -> f32 {
    prism_project::Ducking::default().depth_db
}

fn default_threshold() -> f32 {
    prism_project::Ducking::default().threshold_db
}

fn default_fade() -> f32 {
    prism_project::Ducking::default().fade_ms
}

impl From<prism_project::Ducking> for DuckingDto {
    fn from(ducking: prism_project::Ducking) -> Self {
        Self {
            depth_db: ducking.depth_db,
            threshold_db: ducking.threshold_db,
            fade_ms: ducking.fade_ms,
        }
    }
}

/// The `setTrackDucking` operation: mark a voice track, or set how a track
/// ducks under voice tracks.
#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TrackDuckingDto {
    /// Owning sequence.
    pub sequence_id: Uuid,
    /// Audio track to update.
    pub track_id: Uuid,
    /// Whether the track carries speech other tracks duck under.
    #[serde(default)]
    pub voice: bool,
    /// Ducking settings, or null for none. Not with `voice`.
    #[serde(default)]
    pub ducking: Option<DuckingDto>,
}

impl TrackDuckingDto {
    pub(super) fn into_command(self) -> Command {
        Command::Audio(AudioCommand::SetTrackDucking {
            sequence_id: SequenceId::from_uuid(self.sequence_id),
            track_id: TrackId::from_uuid(self.track_id),
            voice: self.voice,
            ducking: self.ducking.map(|ducking| prism_project::Ducking {
                depth_db: ducking.depth_db,
                threshold_db: ducking.threshold_db,
                fade_ms: ducking.fade_ms,
            }),
        })
    }
}

/// The `setTrackSolo` operation.
#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TrackSoloDto {
    /// Owning sequence.
    pub sequence_id: Uuid,
    /// Audio track to update.
    pub track_id: Uuid,
    /// New solo state.
    pub solo: bool,
}

/// The `setClipFades` operation: linear fades on an audio clip.
#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ClipFadesDto {
    /// Owning sequence.
    pub sequence_id: Uuid,
    /// Unlocked audio track holding the clip.
    pub track_id: Uuid,
    /// Clip to update.
    pub clip_id: Uuid,
    /// Fade-in length.
    pub fade_in: RationalTimeDto,
    /// Fade-out length.
    pub fade_out: RationalTimeDto,
}

/// The `setMasterGain` operation: linear sequence master gain from 0 to 4.
#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MasterGainDto {
    /// Sequence to update.
    pub sequence_id: Uuid,
    /// New linear gain.
    pub gain: f32,
}

impl TrackGainDto {
    pub(super) fn into_command(self) -> Command {
        Command::Audio(AudioCommand::SetTrackGain {
            sequence_id: SequenceId::from_uuid(self.sequence_id),
            track_id: TrackId::from_uuid(self.track_id),
            gain: self.gain,
        })
    }
}

impl TrackPanDto {
    pub(super) fn into_command(self) -> Command {
        Command::Audio(AudioCommand::SetTrackPan {
            sequence_id: SequenceId::from_uuid(self.sequence_id),
            track_id: TrackId::from_uuid(self.track_id),
            pan: self.pan,
        })
    }
}

impl TrackSoloDto {
    pub(super) fn into_command(self) -> Command {
        Command::Audio(AudioCommand::SetTrackSolo {
            sequence_id: SequenceId::from_uuid(self.sequence_id),
            track_id: TrackId::from_uuid(self.track_id),
            solo: self.solo,
        })
    }
}

impl ClipFadesDto {
    pub(super) fn into_command(self) -> Result<Command, ProtocolError> {
        Ok(Command::Audio(AudioCommand::SetClipFades {
            sequence_id: SequenceId::from_uuid(self.sequence_id),
            track_id: TrackId::from_uuid(self.track_id),
            clip_id: ClipId::from_uuid(self.clip_id),
            fade_in: self.fade_in.try_into()?,
            fade_out: self.fade_out.try_into()?,
        }))
    }
}

impl MasterGainDto {
    pub(super) fn into_command(self) -> Command {
        Command::Audio(AudioCommand::SetMasterGain {
            sequence_id: SequenceId::from_uuid(self.sequence_id),
            gain: self.gain,
        })
    }
}
