//! Clipboard copy and paste (Task 7).
//!
//! Copy is read-only: it returns a versioned payload that is never saved in
//! the project. Cut is copy followed by `DeleteClips` in one transaction.
//! Paste is a command; like every edit that creates objects, it takes an ID
//! for every clip and link it creates.

use super::edits::{Gap, Span, clear_range, ensure_transitions_intact, open_gap};
use super::group::expand_selection;
use super::linked_edit::id_mapping;
use super::links::{clip_end, link_clips, representable};
use super::operations::{ClipLocation, ensure_track_editable, insert_clip};
use super::ripple::ensure_no_overlaps;
use super::{
    AnimatedProperty, ClipId, ClipRef, ClipTransform, CommandError, Event, LinkId, LinkedClipId,
    MediaAssetId, Project, PropertyKeyframe, RationalTime, SequenceId, SplitLinkId, TrackId,
    TrackKind,
};
use prism_project::ClipFades;
use std::collections::{BTreeMap, BTreeSet};

/// The only clipboard payload version this engine reads and writes.
pub const CLIPBOARD_VERSION: u32 = 1;

/// One copied clip, positioned relative to the copied selection.
#[derive(Clone, Debug, PartialEq)]
pub struct ClipboardClip {
    /// Clip ID in the copied project; pastes map it to a new ID.
    pub source_id: ClipId,
    /// Track index relative to the topmost copied track.
    pub track_offset: usize,
    /// Kind of the copied clip's track; the paste target must match.
    pub track_kind: TrackKind,
    /// Start relative to the earliest copied clip.
    pub offset: RationalTime,
    /// Source media.
    pub media_id: MediaAssetId,
    /// Start in source time.
    pub source_start: RationalTime,
    /// Positive source duration.
    pub source_duration: RationalTime,
    /// Visual transform.
    pub transform: ClipTransform,
    /// Playback rate (1 is normal speed).
    pub speed: RationalTime,
    /// Clip-local keyframes.
    pub keyframes: Vec<PropertyKeyframe>,
    /// Audio fades; zero for video clips.
    pub fades: ClipFades,
    /// Held source frame (video clips only), if any.
    pub hold: Option<RationalTime>,
    /// Time remap points (video clips only), if any.
    pub time_remap: Option<Vec<prism_timeline::RetimePoint>>,
    /// Video effects, in the order they apply.
    pub effects: Vec<prism_project::VideoEffect>,
    /// How the clip combines with the tracks beneath it (video clips only).
    pub blend_mode: prism_project::ClipBlendMode,
    /// How the clip makes frames when retimed (video clips only).
    pub frame_sampling: prism_project::FrameSampling,
    /// Whether the clip keeps its pitch when re-timed (only audio clips may
    /// turn it off).
    pub maintain_pitch: bool,
    /// Whether the clip is shown and heard (#682).
    pub enabled: bool,
    /// What the clip holds (audio clips only).
    pub audio_type: Option<prism_project::AudioClipType>,
    /// The multicam source and angle the clip plays, if it is a multicam
    /// clip. A paste keeps it when the project has that source and the
    /// angle plays the clip's file.
    pub angle: Option<prism_project::ClipAngle>,
    /// Audio effects (audio clips only), in the order they apply.
    pub audio_effects: Vec<prism_project::AudioEffect>,
}

/// A link group among copied clips.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ClipboardLink {
    /// Link ID in the copied project; pastes map it to a new ID.
    pub source_id: LinkId,
    /// Copied member clips, by their `source_id`.
    pub clips: Vec<ClipId>,
}

/// A versioned, self-contained copy of clips, transforms, keyframes and links.
#[derive(Clone, Debug, PartialEq)]
pub struct ClipboardPayload {
    /// Payload format version; see [`CLIPBOARD_VERSION`].
    pub version: u32,
    /// Copied clips ordered by track offset, then offset.
    pub clips: Vec<ClipboardClip>,
    /// Link groups among the copied clips.
    pub links: Vec<ClipboardLink>,
    /// LUT files used by copied effects.
    pub luts: BTreeMap<prism_core::LutId, String>,
    /// Plugins and settings of copied plugin effects, by their entries in
    /// the copied project; a paste gives each pasted effect a new entry.
    pub audio_plugins: BTreeMap<prism_core::AudioPluginId, prism_project::AudioPlugin>,
}

/// How a paste makes room for the pasted clips.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PasteMode {
    /// Split and ripple every unlocked track, as an insert edit does.
    Insert,
    /// Replace material on the target tracks, as an overwrite edit does.
    Overwrite,
}

/// Copies the selection plus every linked partner.
///
/// # Errors
///
/// Returns [`CommandError`] for an empty, duplicate or unknown selection, or
/// when a selected clip or partner sits on a locked track.
pub fn copy_clips(
    project: &Project,
    sequence_id: SequenceId,
    clips: &[ClipRef],
) -> Result<ClipboardPayload, CommandError> {
    let selected = expand_selection(project, sequence_id, clips)?;
    let sequence = project
        .sequences
        .get(&sequence_id)
        .ok_or(CommandError::SequenceNotFound)?;
    let mut found = Vec::new();
    for (index, track) in sequence.tracks.iter().enumerate() {
        let Some(ids) = selected.get(&track.id) else {
            continue;
        };
        for clip in track.clips.iter().filter(|clip| ids.contains(&clip.id)) {
            found.push((index, track.kind, clip));
        }
    }
    let top = found.iter().map(|(index, ..)| *index).min().unwrap_or(0);
    let earliest = found
        .iter()
        .map(|(.., clip)| clip.timeline_start)
        .min()
        .unwrap_or(RationalTime::ZERO);
    let mut copied = Vec::new();
    for (index, track_kind, clip) in found {
        copied.push(ClipboardClip {
            source_id: clip.id,
            track_offset: index - top,
            track_kind,
            offset: clip
                .timeline_start
                .checked_sub(earliest)
                .map_err(|_| representable("offset"))?,
            media_id: clip.media_id,
            source_start: clip.source_start,
            source_duration: clip.source_duration,
            transform: clip.transform,
            speed: clip.speed,
            keyframes: project.clip_keyframes(clip.id).to_vec(),
            fades: project.clip_fades(clip.id),
            hold: project.clip_hold(clip.id),
            time_remap: project.clip_time_remap(clip.id).map(<[_]>::to_vec),
            effects: project.clip_effects(clip.id).to_vec(),
            blend_mode: project.clip_blend_mode(clip.id),
            frame_sampling: project.clip_frame_sampling(clip.id),
            maintain_pitch: project.clip_maintains_pitch(clip.id),
            enabled: project.clip_enabled(clip.id),
            audio_type: project.clip_audio_type(clip.id),
            audio_effects: project.clip_audio_effects(clip.id).to_vec(),
            angle: project.clip_angle(clip.id),
        });
    }
    copied.sort_by_key(|clip| (clip.track_offset, clip.offset));
    let ids: BTreeSet<ClipId> = copied.iter().map(|clip| clip.source_id).collect();
    let links = project
        .clip_links()
        .filter(|link| link.sequence_id == sequence_id)
        .filter_map(|link| {
            let clips: Vec<ClipId> = link.clips.intersection(&ids).copied().collect();
            (clips.len() >= 2).then_some(ClipboardLink {
                source_id: link.id,
                clips,
            })
        })
        .collect();
    let luts = copied
        .iter()
        .flat_map(|clip| &clip.effects)
        .filter_map(|effect| {
            if let prism_project::VideoEffectKind::Lut { lut, .. } = effect.kind {
                return project.lut_path(lut).map(|path| (lut, path.to_owned()));
            }
            None
        })
        .collect();
    let audio_plugins = copied
        .iter()
        .flat_map(|clip| &clip.audio_effects)
        .filter_map(|effect| {
            if let prism_project::AudioEffectKind::Plugin { plugin } = effect.kind {
                return project
                    .audio_plugin(plugin)
                    .map(|entry| (plugin, entry.clone()));
            }
            None
        })
        .collect();
    Ok(ClipboardPayload {
        luts,
        audio_plugins,
        version: CLIPBOARD_VERSION,
        clips: copied,
        links,
    })
}

/// Identifiers a paste assigns. Every list must be complete and exact.
pub(super) struct PasteIds<'a> {
    /// A new ID for every payload clip.
    pub(super) clips: &'a [LinkedClipId],
    /// A new ID for every payload link.
    pub(super) links: &'a [SplitLinkId],
    /// Right-side (insert) or trailing-part (overwrite) IDs for split clips.
    pub(super) splits: &'a [LinkedClipId],
    /// Insert mode only: right-hand group IDs for split link groups.
    pub(super) split_links: &'a [SplitLinkId],
}

/// A paste request after its fields are unpacked.
pub(super) struct PasteRequest<'a> {
    pub(super) sequence_id: SequenceId,
    pub(super) payload: &'a ClipboardPayload,
    pub(super) time: RationalTime,
    pub(super) base_track_id: TrackId,
    pub(super) mode: PasteMode,
    pub(super) ids: PasteIds<'a>,
}

/// Resolves every payload clip to its target track and checks the targets.
fn targets(project: &Project, request: &PasteRequest<'_>) -> Result<Vec<TrackId>, CommandError> {
    let sequence = project
        .sequences
        .get(&request.sequence_id)
        .ok_or(CommandError::SequenceNotFound)?;
    let base = sequence
        .tracks
        .iter()
        .position(|track| track.id == request.base_track_id)
        .ok_or(CommandError::TrackNotFound)?;
    let mut resolved = Vec::new();
    for clip in &request.payload.clips {
        let track = base
            .checked_add(clip.track_offset)
            .and_then(|index| sequence.tracks.get(index))
            .ok_or(CommandError::TrackNotFound)?;
        if track.kind != clip.track_kind {
            return Err(CommandError::PasteTrackMismatch);
        }
        ensure_track_editable(track)?;
        resolved.push(track.id);
    }
    Ok(resolved)
}

/// Validates the payload and returns its extent (end of the latest clip).
fn extent(payload: &ClipboardPayload) -> Result<RationalTime, CommandError> {
    if payload.version != CLIPBOARD_VERSION || payload.clips.is_empty() {
        return Err(CommandError::InvalidClipboard);
    }
    let mut extent = RationalTime::ZERO;
    for clip in &payload.clips {
        if clip.offset.is_negative()
            || !clip.source_duration.is_positive()
            || !prism_project::Clip::is_valid_speed(clip.speed)
        {
            return Err(CommandError::InvalidClipboard);
        }
        let end = clip
            .offset
            .checked_add(timeline_length(clip)?)
            .map_err(|_| representable("offset"))?;
        extent = extent.max(end);
    }
    Ok(extent)
}

/// Pastes the payload at `time` from the base track down, assigning the
/// caller's IDs to every clip and link.
pub(super) fn paste_clips(
    project: &mut Project,
    request: &PasteRequest<'_>,
) -> Result<Event, CommandError> {
    let payload = request.payload;
    let extent = extent(payload)?;
    if request.time.is_negative() {
        return Err(CommandError::InvalidTime {
            field: "time",
            constraint: "non-negative",
        });
    }
    let tracks = targets(project, request)?;
    let sources: BTreeSet<ClipId> = payload.clips.iter().map(|clip| clip.source_id).collect();
    if sources.len() != payload.clips.len() {
        return Err(CommandError::InvalidClipboard);
    }
    let clip_ids = id_mapping(project, request.ids.clips, &sources, &[])?;
    let link_ids: BTreeMap<LinkId, LinkId> = request
        .ids
        .links
        .iter()
        .map(|entry| (entry.link_id, entry.new_link_id))
        .collect();
    let payload_links: BTreeSet<LinkId> = payload.links.iter().map(|link| link.source_id).collect();
    if link_ids.len() != request.ids.links.len() || !link_ids.keys().eq(payload_links.iter()) {
        return Err(CommandError::LinkedIdsMismatch);
    }
    let new_ids: Vec<ClipId> = clip_ids.values().copied().collect();
    match request.mode {
        PasteMode::Insert => open_gap(
            project,
            &Gap {
                sequence_id: request.sequence_id,
                edited: &tracks.iter().copied().collect(),
                time: request.time,
                shift: extent,
                split_ids: request.ids.splits,
                split_link_ids: request.ids.split_links,
                reserved: &new_ids,
            },
        )?,
        PasteMode::Overwrite => {
            if !request.ids.split_links.is_empty() {
                return Err(CommandError::LinkedIdsMismatch);
            }
            let end = request
                .time
                .checked_add(extent)
                .map_err(|_| representable("time"))?;
            let targets = tracks.iter().copied().collect();
            let span = Span {
                sequence_id: request.sequence_id,
                targets: &targets,
                start: request.time,
                end,
            };
            clear_range(project, &span, request.ids.splits, &new_ids)?;
        }
    }
    for (id, path) in &request.payload.luts {
        if project.lut_path(*id).is_none() {
            project.set_lut_path(*id, path.clone());
        }
    }
    place_clips(project, request, &tracks, &clip_ids)?;
    for link in &payload.links {
        let members: Vec<ClipId> = link
            .clips
            .iter()
            .map(|clip| clip_ids.get(clip).copied())
            .collect::<Option<_>>()
            .ok_or(CommandError::InvalidClipboard)?;
        let link_id = *link_ids
            .get(&link.source_id)
            .ok_or(CommandError::LinkedIdsMismatch)?;
        link_clips(project, request.sequence_id, link_id, &members)?;
    }
    ensure_no_overlaps(project, request.sequence_id)?;
    ensure_transitions_intact(project, request.sequence_id)?;
    Ok(Event::ClipsPasted {
        count: payload.clips.len(),
    })
}

fn place_clips(
    project: &mut Project,
    request: &PasteRequest<'_>,
    tracks: &[TrackId],
    clip_ids: &BTreeMap<ClipId, ClipId>,
) -> Result<(), CommandError> {
    for (clip, track_id) in request.payload.clips.iter().zip(tracks) {
        let id = *clip_ids
            .get(&clip.source_id)
            .ok_or(CommandError::LinkedIdsMismatch)?;
        let start = request
            .time
            .checked_add(clip.offset)
            .map_err(|_| representable("time"))?;
        insert_clip(
            project,
            ClipLocation {
                sequence_id: request.sequence_id,
                track_id: *track_id,
                id,
                media_id: clip.media_id,
                timeline_start: start,
                source_start: clip.source_start,
                source_duration: clip.source_duration,
                speed: clip.speed,
            },
        )?;
        let placed = project
            .sequences
            .get_mut(&request.sequence_id)
            .and_then(|sequence| sequence.tracks.iter_mut().find(|t| t.id == *track_id))
            .and_then(|track| track.clips.iter_mut().find(|c| c.id == id))
            .ok_or(CommandError::ClipNotFound)?;
        if !clip.transform.is_valid() {
            return Err(CommandError::InvalidClipTransform);
        }
        placed.transform = clip.transform;
        // Keyframe and fade times are clip-local timeline times.
        let length = timeline_length(clip)?;
        let fits_track = |key: &PropertyKeyframe| match key.property {
            AnimatedProperty::AudioGain => clip.track_kind == TrackKind::Audio,
            AnimatedProperty::Effect { .. } => true,
            _ => clip.track_kind == TrackKind::Video,
        };
        if clip_end(placed).is_err()
            || clip
                .keyframes
                .iter()
                .any(|key| !key.is_valid() || key.time >= length || !fits_track(key))
        {
            return Err(CommandError::InvalidKeyframe);
        }
        project.set_clip_keyframes(id, clip.keyframes.clone());
        if clip.fades != ClipFades::default()
            && (clip.track_kind != TrackKind::Audio || !clip.fades.fits(length))
        {
            return Err(CommandError::InvalidClipboard);
        }
        project.set_clip_fades(id, clip.fades);
        if clip.hold.is_some() && clip.track_kind != TrackKind::Video {
            return Err(CommandError::InvalidClipboard);
        }
        project.set_clip_hold(id, clip.hold);
        if clip.time_remap.is_some() && clip.track_kind != TrackKind::Video {
            return Err(CommandError::InvalidClipboard);
        }
        project.set_clip_time_remap(id, clip.time_remap.clone());
        if !clip.effects.is_empty() && clip.track_kind != TrackKind::Video {
            return Err(CommandError::InvalidClipboard);
        }
        project.set_clip_effects(id, clip.effects.clone());
        if clip.blend_mode != prism_project::ClipBlendMode::Normal
            && clip.track_kind != TrackKind::Video
        {
            return Err(CommandError::InvalidClipboard);
        }
        project.set_clip_blend_mode(id, clip.blend_mode);
        if clip.frame_sampling != prism_project::FrameSampling::Nearest
            && clip.track_kind != TrackKind::Video
        {
            return Err(CommandError::InvalidClipboard);
        }
        project.set_clip_frame_sampling(id, clip.frame_sampling);
        if !clip.maintain_pitch && clip.track_kind != TrackKind::Audio {
            return Err(CommandError::InvalidClipboard);
        }
        project.set_clip_maintain_pitch(id, clip.maintain_pitch);
        project.set_clip_enabled(id, clip.enabled);
        if clip.audio_type.is_some() && clip.track_kind != TrackKind::Audio {
            return Err(CommandError::InvalidClipboard);
        }
        project.set_clip_audio_type(id, clip.audio_type);
        paste_audio_effects(project, &request.payload.audio_plugins, clip, id)?;
        let angle = clip.angle.filter(|angle| {
            project
                .multicam_source(angle.source)
                .and_then(|source| source.angles.get(angle.angle))
                .is_some_and(|played| played.media_id == clip.media_id)
        });
        project.set_clip_angle(id, angle);
    }
    Ok(())
}

/// Gives pasted clip `id` the copied clip's audio effects, its plugin
/// effects with new entries, copies of the payload's.
fn paste_audio_effects(
    project: &mut Project,
    plugins: &BTreeMap<prism_core::AudioPluginId, prism_project::AudioPlugin>,
    clip: &ClipboardClip,
    id: ClipId,
) -> Result<(), CommandError> {
    if !clip.audio_effects.is_empty() && clip.track_kind != TrackKind::Audio {
        return Err(CommandError::InvalidClipboard);
    }
    let mut effects = clip.audio_effects.clone();
    for effect in &mut effects {
        if let prism_project::AudioEffectKind::Plugin { plugin } = effect.kind {
            let entry = plugins.get(&plugin).ok_or(CommandError::InvalidClipboard)?;
            let copy = prism_project::copied_plugin_id(id.as_uuid(), plugin);
            project.set_audio_plugin(copy, Some(entry.clone()));
            effect.kind = prism_project::AudioEffectKind::Plugin { plugin: copy };
        }
    }
    project.set_clip_audio_effects(id, effects);
    Ok(())
}

/// How long a copied clip lasts on the timeline at its speed.
fn timeline_length(clip: &ClipboardClip) -> Result<RationalTime, CommandError> {
    if clip.speed == prism_project::NORMAL_SPEED {
        return Ok(clip.source_duration);
    }
    clip.source_duration
        .checked_mul_ratio(prism_project::NORMAL_SPEED, clip.speed)
        .map_err(|_| representable("source_duration"))
}
