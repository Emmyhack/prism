//! A read-only project snapshot for scripts and recipes (Task 9).
//!
//! Scripts read the project in protocol shape, never through storage: the
//! host serializes this snapshot to a file and passes its path as
//! `PRISM_PROJECT_SNAPSHOT` when the `project.read` permission is granted.
//! Times are exact rationals; IDs are the ones operations accept.

use super::clipboard_dtos::{KeyframeDto, keyframe, time, transform};
use super::protocol::{ClipTransformDto, RationalTimeDto, TrackKindDto, TransitionAlignmentDto};
use super::title_dtos::TitleDto;
use super::{Serialize, Uuid};
use prism_project::{Project, TrackKind, TransitionAlignment};

/// The whole project.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectSnapshotDto {
    /// Snapshot format version.
    pub version: u32,
    /// Project name.
    pub name: String,
    /// Revision to send back as `expectedRevision`.
    pub revision: u64,
    /// Imported media.
    pub media: Vec<MediaSnapshotDto>,
    /// Sequences in identifier order.
    pub sequences: Vec<SequenceSnapshotDto>,
    /// LUT files that LUT effects use; omitted when there are none.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub luts: Vec<super::LutDto>,
    /// Plugin effects' plugins and settings; omitted when there are none.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub audio_plugins: Vec<super::AudioPluginDto>,
    /// Multicam sources; omitted when there are none.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub multicam_sources: Vec<super::MulticamSourceDto>,
}

/// One media asset.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MediaSnapshotDto {
    /// Media ID.
    pub id: Uuid,
    /// Source file path.
    pub source_path: String,
    /// Assigned proxy file, if any.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub proxy_path: Option<String>,
    /// The sequence this asset nests, when it is a nested sequence.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub nested_sequence_id: Option<Uuid>,
    /// Whether this asset is an adjustment layer; left out when it is not.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub adjustment_layer: bool,
    /// Clip markers on this media, in source-time order.
    pub markers: Vec<ClipMarkerSnapshotDto>,
}

/// A clip marker on source media.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ClipMarkerSnapshotDto {
    /// Marker ID.
    pub id: Uuid,
    /// Exact source time.
    pub time: RationalTimeDto,
    /// Label.
    pub label: String,
    /// Colour.
    pub color: super::marker_dtos::MarkerColorDto,
    /// Range duration, omitted for point markers.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub duration: Option<RationalTimeDto>,
    /// Comment, omitted when empty.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub comment: String,
}

/// One sequence.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SequenceSnapshotDto {
    /// Sequence ID.
    pub id: Uuid,
    /// Sequence name.
    pub name: String,
    /// Exact frames per second.
    pub frame_rate: RationalTimeDto,
    /// Whether it shows drop-frame timecode; omitted when not.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub drop_frame: bool,
    /// Canvas width in output pixels.
    pub width: u32,
    /// Canvas height in output pixels.
    pub height: u32,
    /// End of the last clip on any track.
    pub duration: RationalTimeDto,
    /// Linear master gain.
    pub master_gain: f32,
    /// Tracks, top to bottom.
    pub tracks: Vec<TrackSnapshotDto>,
    /// Markers in time order.
    pub markers: Vec<MarkerSnapshotDto>,
    /// Titles, in the shape `addTitle` accepts.
    pub titles: Vec<TitleDto>,
    /// Dissolve transitions.
    pub transitions: Vec<TransitionSnapshotDto>,
    /// Link groups.
    pub links: Vec<LinkSnapshotDto>,
    /// The active caption track's captions in time order.
    pub captions: Vec<super::CaptionDto>,
    /// Every caption track, the active one included (`docs/QUESTIONS.md`,
    /// "Caption tracks").
    pub caption_tracks: Vec<super::CaptionTrackSnapshotDto>,
    /// Position of the active caption track.
    pub active_caption_track: usize,
    /// Position of the track shown with the active one, if any.
    pub caption_track_shown_with: Option<usize>,
    /// The sequence's caption style, or null for the standard look.
    pub caption_style: Option<super::CaptionStyleDto>,
}

/// One track. The flags mirror the project's own track state.
#[derive(Clone, Debug, Serialize)]
#[allow(clippy::struct_excessive_bools)]
#[serde(rename_all = "camelCase")]
pub struct TrackSnapshotDto {
    /// Track ID.
    pub id: Uuid,
    /// Video or audio.
    pub kind: TrackKindDto,
    /// Locked tracks reject edits.
    pub locked: bool,
    /// Sync-locked tracks shift with ripple edits on other tracks.
    pub sync_locked: bool,
    /// Video output enabled.
    pub visible: bool,
    /// Audio muted.
    pub muted: bool,
    /// Audio linear gain.
    pub gain: f32,
    /// Audio pan from -1 to 1.
    pub pan: f32,
    /// Audio solo.
    pub solo: bool,
    /// Stereo width, omitted at the neutral value of 1.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stereo_width: Option<f32>,
    /// Polarity inversion, present when enabled.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub invert_polarity: Option<bool>,
    /// Peak limiter ceiling in dBFS, omitted when bypassed.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub limiter_db: Option<f32>,
    /// Present and true on voice tracks that ducking listens to.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub voice: Option<bool>,
    /// How the track ducks under voice tracks, omitted when it does not.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ducking: Option<super::DuckingDto>,
    /// Insert effects in the order they apply; absent when there are none.
    #[serde(skip_serializing_if = "Vec::is_empty", default)]
    pub audio_effects: Vec<super::AudioEffectDto>,
    /// Clips in time order.
    pub clips: Vec<ClipSnapshotDto>,
}

/// One clip.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ClipSnapshotDto {
    /// Clip ID.
    pub id: Uuid,
    /// Source media.
    pub media_id: Uuid,
    /// Exact sequence start.
    pub timeline_start: RationalTimeDto,
    /// Exact source start.
    pub source_start: RationalTimeDto,
    /// Exact source duration; the clip lasts `source_duration / speed` on
    /// the timeline.
    pub source_duration: RationalTimeDto,
    /// Exact playback speed; 1 is normal.
    pub speed: RationalTimeDto,
    /// Held source frame of a video clip; absent when it plays normally.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hold: Option<RationalTimeDto>,
    /// Time remap points of a video clip; absent at constant speed.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub time_remap: Option<Vec<super::TimeRemapPointDto>>,
    /// How a video clip combines with the tracks beneath; absent when normal.
    #[serde(skip_serializing_if = "super::BlendModeDto::is_normal")]
    pub blend_mode: super::BlendModeDto,
    /// How a retimed video clip makes frames; absent when nearest.
    #[serde(skip_serializing_if = "super::FrameSamplingDto::is_nearest")]
    pub frame_sampling: super::FrameSamplingDto,
    /// Whether a re-timed audio clip keeps its pitch; absent when it does.
    #[serde(skip_serializing_if = "super::pitch_dtos::is_kept")]
    pub maintain_pitch: bool,
    /// Whether the clip is shown and heard (#682); absent means it is.
    #[serde(skip_serializing_if = "super::clip_enable_dtos::is_enabled")]
    pub enabled: bool,
    /// What an audio clip holds; absent when untyped.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub audio_type: Option<super::AudioTypeDto>,
    /// Video effects in the order they apply; absent when there are none.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub effects: Vec<super::VideoEffectDto>,
    /// Audio effects in the order they apply; absent when there are none.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub audio_effects: Vec<super::AudioEffectDto>,
    /// The multicam source and angle a multicam clip plays; absent for an
    /// ordinary clip.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub angle: Option<super::ClipAngleDto>,
    /// Visual transform.
    pub transform: ClipTransformDto,
    /// Audio fade-in length.
    pub fade_in: RationalTimeDto,
    /// Audio fade-out length.
    pub fade_out: RationalTimeDto,
    /// Clip-local keyframes, in the shape `setClipKeyframe` accepts.
    pub keyframes: Vec<KeyframeDto>,
}

/// One marker.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MarkerSnapshotDto {
    /// Marker ID.
    pub id: Uuid,
    /// Exact sequence time.
    pub time: RationalTimeDto,
    /// Label.
    pub label: String,
    /// Colour.
    pub color: super::marker_dtos::MarkerColorDto,
    /// Range duration, omitted for point markers.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub duration: Option<RationalTimeDto>,
    /// Comment, omitted when empty.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub comment: String,
}

/// One dissolve between adjacent video clips.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TransitionSnapshotDto {
    /// Transition ID.
    pub id: Uuid,
    /// Outgoing clip.
    pub outgoing_clip: Uuid,
    /// Incoming clip.
    pub incoming_clip: Uuid,
    /// Exact duration.
    pub duration: RationalTimeDto,
    /// Placement relative to the cut.
    pub alignment: TransitionAlignmentDto,
    /// Transition operation.
    pub kind: super::TransitionKindDto,
    /// Direction of a wipe, push or slide.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub direction: Option<super::TransitionDirectionDto>,
    /// The edge softness in percent of a wipe, iris or clock wipe.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub softness: Option<u8>,
    /// A dip to color's colour as `#rrggbb`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
}

/// One link group.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LinkSnapshotDto {
    /// Link ID.
    pub id: Uuid,
    /// Member clips.
    pub clip_ids: Vec<Uuid>,
}

/// Current snapshot format version.
pub const PROJECT_SNAPSHOT_VERSION: u32 = 1;

fn clip_snapshot(project: &Project, clip: &prism_project::Clip) -> ClipSnapshotDto {
    let fades = project.clip_fades(clip.id);
    ClipSnapshotDto {
        id: clip.id.as_uuid(),
        media_id: clip.media_id.as_uuid(),
        timeline_start: time(clip.timeline_start),
        source_start: time(clip.source_start),
        source_duration: time(clip.source_duration),
        speed: time(clip.speed),
        hold: project.clip_hold(clip.id).map(time),
        time_remap: project
            .clip_time_remap(clip.id)
            .map(super::time_remap_dtos::to_dtos),
        blend_mode: project.clip_blend_mode(clip.id).into(),
        frame_sampling: project.clip_frame_sampling(clip.id).into(),
        maintain_pitch: project.clip_maintains_pitch(clip.id),
        enabled: project.clip_enabled(clip.id),
        audio_type: project.clip_audio_type(clip.id).map(Into::into),
        effects: project
            .clip_effects(clip.id)
            .iter()
            .copied()
            .map(Into::into)
            .collect(),
        audio_effects: project
            .clip_audio_effects(clip.id)
            .iter()
            .copied()
            .map(Into::into)
            .collect(),
        angle: project.clip_angle(clip.id).map(Into::into),
        transform: transform(clip.transform),
        fade_in: time(fades.fade_in),
        fade_out: time(fades.fade_out),
        keyframes: project
            .clip_keyframes(clip.id)
            .iter()
            .map(|key| keyframe(*key))
            .collect(),
    }
}

fn track_snapshot(project: &Project, track: &prism_project::Track) -> TrackSnapshotDto {
    let controls = project.track_audio(track.id);
    TrackSnapshotDto {
        id: track.id.as_uuid(),
        kind: match track.kind {
            TrackKind::Video => TrackKindDto::Video,
            TrackKind::Audio => TrackKindDto::Audio,
        },
        locked: track.locked,
        sync_locked: project.is_sync_locked(track.id),
        visible: track.visible,
        muted: track.muted,
        gain: controls.gain,
        pan: controls.pan,
        solo: controls.solo,
        stereo_width: ((controls.stereo_width - 1.0).abs() > f32::EPSILON)
            .then_some(controls.stereo_width),
        invert_polarity: controls.invert_polarity.then_some(true),
        limiter_db: controls.limiter_db,
        voice: controls.voice.then_some(true),
        ducking: controls.ducking.map(Into::into),
        audio_effects: project
            .track_audio_effects(track.id)
            .iter()
            .copied()
            .map(Into::into)
            .collect(),
        clips: track
            .clips
            .iter()
            .map(|clip| clip_snapshot(project, clip))
            .collect(),
    }
}

fn sequence_snapshot(project: &Project, sequence: &prism_project::Sequence) -> SequenceSnapshotDto {
    let canvas = project.sequence_canvas(sequence.id);
    SequenceSnapshotDto {
        id: sequence.id.as_uuid(),
        name: sequence.name.clone(),
        frame_rate: time(
            project
                .sequence_frame_rate(sequence.id)
                .unwrap_or(prism_project::DEFAULT_SEQUENCE_FRAME_RATE),
        ),
        drop_frame: project
            .sequence_timecode(sequence.id)
            .is_some_and(|timecode| timecode.is_drop_frame()),
        width: canvas.map_or(1920, |canvas| canvas.width),
        height: canvas.map_or(1080, |canvas| canvas.height),
        duration: time(
            sequence
                .duration()
                .unwrap_or(prism_timeline::RationalTime::ZERO),
        ),
        master_gain: project.master_gain(sequence.id),
        tracks: sequence
            .tracks
            .iter()
            .map(|track| track_snapshot(project, track))
            .collect(),
        markers: sequence
            .markers
            .iter()
            .map(|marker| MarkerSnapshotDto {
                id: marker.id.as_uuid(),
                time: time(marker.time),
                label: marker.label.clone(),
                color: project.marker_color(marker.id).into(),
                duration: marker_duration(project, marker.id),
                comment: project.marker_comment(marker.id).to_owned(),
            })
            .collect(),
        titles: sequence.titles.iter().map(TitleDto::from).collect(),
        transitions: sequence
            .transitions
            .iter()
            .map(|transition| TransitionSnapshotDto {
                kind: transition.kind.into(),
                direction: transition
                    .kind
                    .moves()
                    .then(|| project.transition_settings(transition.id).direction.into()),
                softness: transition
                    .kind
                    .soft_edged()
                    .then(|| project.transition_settings(transition.id).softness),
                color: (transition.kind == prism_project::TransitionKind::DipToColour).then(|| {
                    super::transition_style_dtos::hex_colour(
                        project.transition_settings(transition.id).colour,
                    )
                }),
                id: transition.id.as_uuid(),
                outgoing_clip: transition.outgoing_clip.as_uuid(),
                incoming_clip: transition.incoming_clip.as_uuid(),
                duration: time(transition.duration),
                alignment: match transition.alignment {
                    TransitionAlignment::StartAtCut => TransitionAlignmentDto::StartAtCut,
                    TransitionAlignment::Centered => TransitionAlignmentDto::Centered,
                    TransitionAlignment::EndAtCut => TransitionAlignmentDto::EndAtCut,
                },
            })
            .collect(),
        captions: project
            .captions(sequence.id)
            .iter()
            .map(super::caption_dtos::caption_dto)
            .collect(),
        caption_tracks: super::caption_dtos::caption_track_dtos(project, sequence.id),
        active_caption_track: project.caption_track_names(sequence.id).1,
        caption_track_shown_with: project.caption_track_shown_with(sequence.id),
        caption_style: project.caption_style(sequence.id).map(Into::into),
        links: project
            .clip_links()
            .filter(|link| link.sequence_id == sequence.id)
            .map(|link| LinkSnapshotDto {
                id: link.id.as_uuid(),
                clip_ids: link.clips.iter().map(|id| id.as_uuid()).collect(),
            })
            .collect(),
    }
}

impl From<&Project> for ProjectSnapshotDto {
    fn from(project: &Project) -> Self {
        Self {
            version: PROJECT_SNAPSHOT_VERSION,
            name: project.name.clone(),
            revision: project.revision(),
            media: project
                .media
                .values()
                .map(|media| MediaSnapshotDto {
                    id: media.id.as_uuid(),
                    source_path: media.source_path.clone(),
                    proxy_path: media.proxy_path.clone(),
                    nested_sequence_id: media.nested_sequence().map(prism_core::Id::as_uuid),
                    adjustment_layer: media.is_adjustment_layer(),
                    markers: project
                        .media_markers(media.id)
                        .into_iter()
                        .map(|marker| ClipMarkerSnapshotDto {
                            id: marker.id.as_uuid(),
                            time: time(marker.time),
                            label: marker.label.clone(),
                            color: project.marker_color(marker.id).into(),
                            duration: marker_duration(project, marker.id),
                            comment: project.marker_comment(marker.id).to_owned(),
                        })
                        .collect(),
                })
                .collect(),
            luts: project
                .luts()
                .iter()
                .map(|(id, path)| super::LutDto {
                    id: id.as_uuid(),
                    source_path: path.clone(),
                })
                .collect(),
            audio_plugins: project
                .audio_plugins()
                .iter()
                .map(|(id, plugin)| super::AudioPluginDto::new(*id, plugin))
                .collect(),
            multicam_sources: project.multicam_sources().map(Into::into).collect(),
            sequences: project
                .sequences
                .values()
                .map(|sequence| sequence_snapshot(project, sequence))
                .collect(),
        }
    }
}

fn marker_duration(project: &Project, id: prism_core::MarkerId) -> Option<RationalTimeDto> {
    let duration = project.marker_duration(id);
    duration.is_positive().then(|| time(duration))
}
