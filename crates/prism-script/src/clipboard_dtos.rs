//! Protocol shape of clipboard payloads and the `pasteClips` operation.
//!
//! Payloads convert in both directions so a host can serialize the result of
//! `prism_commands::copy_clips` and a script can send it back to paste.

use super::edit_dtos::SplitLinkIdDto;
use super::protocol::{
    AnimatedPropertyDto, ClipTransformDto, KeyframeInterpolationDto, LinkedClipIdDto,
    ProtocolError, RationalTimeDto, TrackKindDto,
};
use super::{
    AnimatedProperty, ClipId, ClipTransform, Command, Deserialize, KeyframeInterpolation, LinkId,
    MediaAssetId, RationalTime, SequenceId, Serialize, TrackId, TrackKind, Uuid,
};
use prism_commands::{ClipboardClip, ClipboardLink, ClipboardPayload, PasteMode};
use prism_project::{ClipFades, PropertyKeyframe};

/// One clip-local keyframe in a clipboard payload.
#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct KeyframeDto {
    /// Animated scalar property.
    pub property: AnimatedPropertyDto,
    /// Exact clip-local time.
    pub time: RationalTimeDto,
    /// Scalar value.
    pub value: f32,
    /// Outgoing segment interpolation.
    pub interpolation: KeyframeInterpolationDto,
}

/// One copied clip.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ClipboardClipDto {
    /// Clip ID in the copied project.
    pub source_id: Uuid,
    /// Track index relative to the topmost copied track.
    pub track_offset: usize,
    /// Kind of the copied clip's track.
    pub track_kind: TrackKindDto,
    /// Start relative to the earliest copied clip.
    pub offset: RationalTimeDto,
    /// Source media.
    pub media_id: Uuid,
    /// Start in source time.
    pub source_start: RationalTimeDto,
    /// Positive source duration.
    pub source_duration: RationalTimeDto,
    /// Visual transform.
    pub transform: ClipTransformDto,
    /// Playback rate; absent means normal speed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub speed: Option<RationalTimeDto>,
    /// Clip-local keyframes.
    #[serde(default)]
    pub keyframes: Vec<KeyframeDto>,
    /// Audio fade-in length; absent means none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fade_in: Option<RationalTimeDto>,
    /// Audio fade-out length; absent means none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fade_out: Option<RationalTimeDto>,
    /// Held source frame of a video clip; absent means it plays normally.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hold: Option<RationalTimeDto>,
    /// Time remap points of a video clip; absent means constant speed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub time_remap: Option<Vec<super::TimeRemapPointDto>>,
    /// How a video clip combines with the tracks beneath; absent means normal.
    #[serde(default, skip_serializing_if = "super::BlendModeDto::is_normal")]
    pub blend_mode: super::BlendModeDto,
    /// How a retimed video clip makes frames; absent means nearest.
    #[serde(default, skip_serializing_if = "super::FrameSamplingDto::is_nearest")]
    pub frame_sampling: super::FrameSamplingDto,
    /// Whether a re-timed audio clip keeps its pitch; absent means it does.
    #[serde(
        default = "super::pitch_dtos::keeps_pitch",
        skip_serializing_if = "super::pitch_dtos::is_kept"
    )]
    pub maintain_pitch: bool,
    /// Whether the clip is shown and heard (#682); absent means it is.
    #[serde(
        default = "super::clip_enable_dtos::enabled",
        skip_serializing_if = "super::clip_enable_dtos::is_enabled"
    )]
    pub enabled: bool,
    /// What an audio clip holds; absent when untyped.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub audio_type: Option<super::AudioTypeDto>,
    /// Video effects in the order they apply; absent means none.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub effects: Vec<super::VideoEffectDto>,
    /// Audio effects in the order they apply; absent means none.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub audio_effects: Vec<super::AudioEffectDto>,
    /// The multicam source and angle a multicam clip plays; absent for an
    /// ordinary clip.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub angle: Option<super::multicam_dtos::ClipAngleDto>,
}

/// A link group among copied clips.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ClipboardLinkDto {
    /// Link ID in the copied project.
    pub source_id: Uuid,
    /// Copied member clips, by `sourceId`.
    pub clip_ids: Vec<Uuid>,
}

/// A versioned clipboard payload.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ClipboardPayloadDto {
    /// Payload format version.
    pub version: u32,
    /// Copied clips.
    pub clips: Vec<ClipboardClipDto>,
    /// Link groups among the copied clips.
    #[serde(default)]
    pub links: Vec<ClipboardLinkDto>,
    /// LUT files used by copied effects.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub luts: Vec<super::LutDto>,
    /// Plugins and settings of copied plugin effects.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub audio_plugins: Vec<super::AudioPluginDto>,
}

/// Paste mode on the wire.
#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum PasteModeDto {
    /// Split and ripple every unlocked track.
    Insert,
    /// Replace material on the target tracks.
    Overwrite,
}

/// The `pasteClips` operation.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PasteClipsDto {
    /// Owning sequence.
    pub sequence_id: Uuid,
    /// Payload to paste.
    pub payload: ClipboardPayloadDto,
    /// Exact time of the earliest pasted clip.
    pub time: RationalTimeDto,
    /// Target for payload track offset zero.
    pub base_track_id: Uuid,
    /// Insert or overwrite.
    pub mode: PasteModeDto,
    /// A new ID for every payload clip.
    pub clip_ids: Vec<LinkedClipIdDto>,
    /// A new ID for every payload link.
    #[serde(default)]
    pub link_ids: Vec<SplitLinkIdDto>,
    /// IDs for clips the paste splits.
    #[serde(default)]
    pub split_ids: Vec<LinkedClipIdDto>,
    /// Insert mode only: right-hand group IDs for split link groups.
    #[serde(default)]
    pub split_link_ids: Vec<SplitLinkIdDto>,
}

impl PasteClipsDto {
    /// Converts to `Command::PasteClips`.
    pub(super) fn into_command(self) -> Result<Command, ProtocolError> {
        Ok(Command::PasteClips {
            sequence_id: SequenceId::from_uuid(self.sequence_id),
            payload: self.payload.try_into()?,
            time: self.time.try_into()?,
            base_track_id: TrackId::from_uuid(self.base_track_id),
            mode: match self.mode {
                PasteModeDto::Insert => PasteMode::Insert,
                PasteModeDto::Overwrite => PasteMode::Overwrite,
            },
            clip_ids: self.clip_ids.into_iter().map(Into::into).collect(),
            link_ids: self.link_ids.into_iter().map(Into::into).collect(),
            split_ids: self.split_ids.into_iter().map(Into::into).collect(),
            split_link_ids: self.split_link_ids.into_iter().map(Into::into).collect(),
        })
    }
}

impl TryFrom<ClipboardPayloadDto> for ClipboardPayload {
    type Error = ProtocolError;

    fn try_from(value: ClipboardPayloadDto) -> Result<Self, Self::Error> {
        let mut clips = Vec::new();
        for clip in value.clips {
            let mut keyframes = Vec::new();
            for key in clip.keyframes {
                keyframes.push(PropertyKeyframe {
                    property: key.property.into(),
                    time: key.time.try_into()?,
                    value: key.value,
                    interpolation: key.interpolation.into(),
                });
            }
            clips.push(ClipboardClip {
                source_id: ClipId::from_uuid(clip.source_id),
                track_offset: clip.track_offset,
                track_kind: clip.track_kind.into(),
                offset: clip.offset.try_into()?,
                media_id: MediaAssetId::from_uuid(clip.media_id),
                source_start: clip.source_start.try_into()?,
                source_duration: clip.source_duration.try_into()?,
                transform: clip.transform.into(),
                speed: clip
                    .speed
                    .map_or(Ok(prism_project::NORMAL_SPEED), TryInto::try_into)?,
                keyframes,
                fades: ClipFades {
                    fade_in: clip
                        .fade_in
                        .map_or(Ok(RationalTime::ZERO), TryInto::try_into)?,
                    fade_out: clip
                        .fade_out
                        .map_or(Ok(RationalTime::ZERO), TryInto::try_into)?,
                },
                hold: clip.hold.map(TryInto::try_into).transpose()?,
                time_remap: clip
                    .time_remap
                    .as_deref()
                    .map(super::time_remap_dtos::from_dtos)
                    .transpose()?,
                blend_mode: clip.blend_mode.into(),
                frame_sampling: clip.frame_sampling.into(),
                maintain_pitch: clip.maintain_pitch,
                enabled: clip.enabled,
                audio_type: clip.audio_type.map(Into::into),
                effects: clip.effects.iter().cloned().map(Into::into).collect(),
                audio_effects: clip.audio_effects.iter().copied().map(Into::into).collect(),
                angle: clip.angle.map(Into::into),
            });
        }
        let links = value
            .links
            .into_iter()
            .map(|link| ClipboardLink {
                source_id: LinkId::from_uuid(link.source_id),
                clips: link.clip_ids.into_iter().map(ClipId::from_uuid).collect(),
            })
            .collect();
        Ok(Self {
            version: value.version,
            clips,
            links,
            luts: value
                .luts
                .into_iter()
                .map(|lut| (prism_core::LutId::from_uuid(lut.id), lut.source_path))
                .collect(),
            audio_plugins: value
                .audio_plugins
                .into_iter()
                .map(super::AudioPluginDto::into_entry)
                .collect(),
        })
    }
}

pub(super) fn time(value: RationalTime) -> RationalTimeDto {
    RationalTimeDto {
        value: value.value(),
        timescale: value.timescale(),
    }
}

impl From<&ClipboardPayload> for ClipboardPayloadDto {
    fn from(value: &ClipboardPayload) -> Self {
        Self {
            version: value.version,
            luts: value
                .luts
                .iter()
                .map(|(id, path)| super::LutDto {
                    id: id.as_uuid(),
                    source_path: path.clone(),
                })
                .collect(),
            audio_plugins: value
                .audio_plugins
                .iter()
                .map(|(id, plugin)| super::AudioPluginDto::new(*id, plugin))
                .collect(),
            clips: value
                .clips
                .iter()
                .map(|clip| ClipboardClipDto {
                    source_id: clip.source_id.as_uuid(),
                    track_offset: clip.track_offset,
                    track_kind: match clip.track_kind {
                        TrackKind::Video => TrackKindDto::Video,
                        TrackKind::Audio => TrackKindDto::Audio,
                    },
                    offset: time(clip.offset),
                    media_id: clip.media_id.as_uuid(),
                    source_start: time(clip.source_start),
                    source_duration: time(clip.source_duration),
                    transform: transform(clip.transform),
                    speed: (clip.speed != prism_project::NORMAL_SPEED).then(|| time(clip.speed)),
                    keyframes: clip.keyframes.iter().map(|key| keyframe(*key)).collect(),
                    fade_in: (clip.fades.fade_in != RationalTime::ZERO)
                        .then(|| time(clip.fades.fade_in)),
                    fade_out: (clip.fades.fade_out != RationalTime::ZERO)
                        .then(|| time(clip.fades.fade_out)),
                    hold: clip.hold.map(time),
                    time_remap: clip
                        .time_remap
                        .as_deref()
                        .map(super::time_remap_dtos::to_dtos),
                    blend_mode: clip.blend_mode.into(),
                    frame_sampling: clip.frame_sampling.into(),
                    maintain_pitch: clip.maintain_pitch,
                    enabled: clip.enabled,
                    audio_type: clip.audio_type.map(Into::into),
                    effects: clip.effects.iter().copied().map(Into::into).collect(),
                    audio_effects: clip.audio_effects.iter().copied().map(Into::into).collect(),
                    angle: clip.angle.map(Into::into),
                })
                .collect(),
            links: value
                .links
                .iter()
                .map(|link| ClipboardLinkDto {
                    source_id: link.source_id.as_uuid(),
                    clip_ids: link.clips.iter().map(|id| id.as_uuid()).collect(),
                })
                .collect(),
        }
    }
}

pub(super) fn transform(value: ClipTransform) -> ClipTransformDto {
    ClipTransformDto {
        position_x: value.position_x,
        position_y: value.position_y,
        scale_x: value.scale_x,
        scale_y: value.scale_y,
        rotation_degrees: value.rotation_degrees,
        anchor_x: value.anchor_x,
        anchor_y: value.anchor_y,
        opacity: value.opacity,
        crop_left: value.crop_left,
        crop_top: value.crop_top,
        crop_right: value.crop_right,
        crop_bottom: value.crop_bottom,
    }
}

pub(super) fn keyframe(value: PropertyKeyframe) -> KeyframeDto {
    KeyframeDto {
        property: match value.property {
            AnimatedProperty::PositionX => AnimatedPropertyDto::PositionX,
            AnimatedProperty::PositionY => AnimatedPropertyDto::PositionY,
            AnimatedProperty::ScaleX => AnimatedPropertyDto::ScaleX,
            AnimatedProperty::ScaleY => AnimatedPropertyDto::ScaleY,
            AnimatedProperty::Rotation => AnimatedPropertyDto::Rotation,
            AnimatedProperty::Opacity => AnimatedPropertyDto::Opacity,
            AnimatedProperty::AudioGain => AnimatedPropertyDto::AudioGain,
            AnimatedProperty::Effect { effect, setting } => AnimatedPropertyDto::Effect {
                index: effect,
                setting,
            },
        },
        time: time(value.time),
        value: value.value,
        interpolation: match value.interpolation {
            KeyframeInterpolation::Hold => KeyframeInterpolationDto::Hold,
            KeyframeInterpolation::Linear => KeyframeInterpolationDto::Linear,
            KeyframeInterpolation::EaseIn => KeyframeInterpolationDto::EaseIn,
            KeyframeInterpolation::EaseOut => KeyframeInterpolationDto::EaseOut,
            KeyframeInterpolation::EaseInOut => KeyframeInterpolationDto::EaseInOut,
            KeyframeInterpolation::Bezier(ease) => {
                let [out_x, out_y, in_x, in_y] = ease.fractions();
                KeyframeInterpolationDto::Bezier {
                    out_x,
                    out_y,
                    in_x,
                    in_y,
                }
            }
        },
    }
}
