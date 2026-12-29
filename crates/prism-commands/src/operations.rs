use super::{
    AnimatedProperty, Clip, ClipId, ClipTransform, CommandError, Event, Marker, MarkerId,
    MediaAsset, MediaAssetId, Project, PropertyKeyframe, ProxySourceFingerprint, RationalTime,
    Sequence, SequenceCanvas, SequenceId, Title, TitleId, Track, TrackId, TrackKind, Transition,
    TransitionId, TransitionKind,
};

pub(super) fn import_media(
    project: &mut Project,
    id: MediaAssetId,
    source_path: String,
) -> Result<Event, CommandError> {
    if source_path.trim().is_empty() {
        return Err(CommandError::EmptyField {
            field: "source_path",
        });
    }
    super::nesting::refuse_nest_path(&source_path)?;
    if project.media.contains_key(&id) {
        return Err(CommandError::DuplicateId);
    }
    if project
        .media
        .values()
        .any(|asset| asset.source_path == source_path)
    {
        return Err(CommandError::DuplicateMediaPath);
    }
    project.media.insert(
        id,
        MediaAsset {
            id,
            source_path,
            proxy_path: None,
            proxy_source_fingerprint: None,
        },
    );
    Ok(Event::MediaImported { id })
}

pub(super) fn set_media_proxy(
    project: &mut Project,
    media_id: MediaAssetId,
    proxy_path: Option<String>,
    source_fingerprint: Option<ProxySourceFingerprint>,
) -> Result<Event, CommandError> {
    super::nesting::refuse_nest_media(project, media_id)?;
    if proxy_path
        .as_deref()
        .is_some_and(|path| path.trim().is_empty())
    {
        return Err(CommandError::EmptyField {
            field: "proxy_path",
        });
    }
    if proxy_path.is_none() && source_fingerprint.is_some() {
        return Err(CommandError::InvalidProxyFingerprint);
    }
    if let Some(fingerprint) = &source_fingerprint
        && (fingerprint.byte_length == 0
            || fingerprint.sha256.len() != 64
            || !fingerprint
                .sha256
                .bytes()
                .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte)))
    {
        return Err(CommandError::InvalidProxyFingerprint);
    }
    let asset = project
        .media
        .get_mut(&media_id)
        .ok_or(CommandError::MediaNotFound)?;
    asset.proxy_path = proxy_path;
    asset.proxy_source_fingerprint = source_fingerprint;
    Ok(Event::MediaProxyUpdated { id: media_id })
}

pub(super) fn relink_media(
    project: &mut Project,
    media_id: MediaAssetId,
    source_path: String,
) -> Result<Event, CommandError> {
    if source_path.trim().is_empty() {
        return Err(CommandError::EmptyField {
            field: "source_path",
        });
    }
    super::nesting::refuse_nest_media(project, media_id)?;
    super::nesting::refuse_nest_path(&source_path)?;
    if project
        .media
        .iter()
        .any(|(id, asset)| *id != media_id && asset.source_path == source_path)
    {
        return Err(CommandError::DuplicateMediaPath);
    }
    let asset = project
        .media
        .get_mut(&media_id)
        .ok_or(CommandError::MediaNotFound)?;
    asset.source_path = source_path;
    // A different file has a different camera path.
    project.set_stabilisation_analysis(media_id, None);
    Ok(Event::MediaRelinked { id: media_id })
}

pub(super) fn set_stabilisation_analysis(
    project: &mut Project,
    media_id: MediaAssetId,
    analysis: Option<prism_project::StabilisationAnalysis>,
) -> Result<Event, CommandError> {
    let asset = project
        .media
        .get(&media_id)
        .ok_or(CommandError::MediaNotFound)?;
    if asset.is_nested_sequence() {
        return Err(CommandError::InvalidStabilisation(
            "A nested sequence has no source to analyse",
        ));
    }
    if analysis
        .as_ref()
        .is_some_and(|analysis| !analysis.is_valid())
    {
        return Err(CommandError::InvalidStabilisation(
            "The analysis is empty or holds numbers that are not finite",
        ));
    }
    project.set_stabilisation_analysis(media_id, analysis);
    Ok(Event::StabilisationAnalysed { id: media_id })
}

pub(super) fn create_sequence(
    project: &mut Project,
    id: SequenceId,
    name: String,
) -> Result<Event, CommandError> {
    if name.trim().is_empty() {
        return Err(CommandError::EmptyField { field: "name" });
    }
    if project.sequences.contains_key(&id) {
        return Err(CommandError::DuplicateId);
    }
    project.sequences.insert(
        id,
        Sequence {
            id,
            name,
            markers: Vec::new(),
            transitions: Vec::new(),
            titles: Vec::new(),
            tracks: Vec::new(),
        },
    );
    Ok(Event::SequenceCreated { id })
}

pub(super) fn add_title(
    project: &mut Project,
    sequence_id: SequenceId,
    title: Title,
) -> Result<Event, CommandError> {
    if !title.is_valid() {
        return Err(CommandError::InvalidTitle);
    }
    if project.sequences.values().any(|sequence| {
        sequence
            .titles
            .iter()
            .any(|existing| existing.id == title.id)
    }) {
        return Err(CommandError::DuplicateId);
    }
    let sequence = project
        .sequences
        .get_mut(&sequence_id)
        .ok_or(CommandError::SequenceNotFound)?;
    let id = title.id;
    let position = sequence
        .titles
        .partition_point(|existing| existing.start <= title.start);
    sequence.titles.insert(position, title);
    Ok(Event::TitleAdded { sequence_id, id })
}

pub(super) fn update_title(
    project: &mut Project,
    sequence_id: SequenceId,
    title: Title,
) -> Result<Event, CommandError> {
    if !title.is_valid() {
        return Err(CommandError::InvalidTitle);
    }
    let sequence = project
        .sequences
        .get_mut(&sequence_id)
        .ok_or(CommandError::SequenceNotFound)?;
    let position = sequence
        .titles
        .iter()
        .position(|existing| existing.id == title.id)
        .ok_or(CommandError::TitleNotFound)?;
    let id = title.id;
    sequence.titles.remove(position);
    let destination = sequence
        .titles
        .partition_point(|existing| existing.start <= title.start);
    sequence.titles.insert(destination, title);
    Ok(Event::TitleUpdated { sequence_id, id })
}

pub(super) fn set_title_style(
    project: &mut Project,
    sequence_id: SequenceId,
    title_id: TitleId,
    style: prism_project::TitleStyle,
) -> Result<Event, CommandError> {
    if !style.is_valid() {
        return Err(CommandError::InvalidTitle);
    }
    let sequence = project
        .sequences
        .get(&sequence_id)
        .ok_or(CommandError::SequenceNotFound)?;
    if !sequence.titles.iter().any(|title| title.id == title_id) {
        return Err(CommandError::TitleNotFound);
    }
    project.set_title_style(title_id, style);
    Ok(Event::TitleUpdated {
        sequence_id,
        id: title_id,
    })
}

pub(super) fn delete_title(
    project: &mut Project,
    sequence_id: SequenceId,
    title_id: TitleId,
) -> Result<Event, CommandError> {
    let sequence = project
        .sequences
        .get_mut(&sequence_id)
        .ok_or(CommandError::SequenceNotFound)?;
    let position = sequence
        .titles
        .iter()
        .position(|title| title.id == title_id)
        .ok_or(CommandError::TitleNotFound)?;
    sequence.titles.remove(position);
    project.retain_live_title_styles();
    Ok(Event::TitleDeleted {
        sequence_id,
        id: title_id,
    })
}

pub(super) fn set_sequence_frame_rate(
    project: &mut Project,
    sequence_id: SequenceId,
    frame_rate: RationalTime,
) -> Result<Event, CommandError> {
    project
        .set_sequence_frame_rate(sequence_id, frame_rate)
        .map_err(|error| CommandError::Invariant(error.to_string()))?;
    Ok(Event::SequenceFrameRateChanged {
        sequence_id,
        frame_rate,
    })
}

pub(super) fn set_sequence_timecode(
    project: &mut Project,
    sequence_id: SequenceId,
    drop_frame: bool,
) -> Result<Event, CommandError> {
    let rate = project
        .sequence_frame_rate(sequence_id)
        .ok_or(CommandError::SequenceNotFound)?;
    if drop_frame && !prism_timeline::Timecode::allows_drop_frame(rate) {
        return Err(CommandError::Invariant(
            "drop-frame timecode needs a 29.97 or 59.94 fps sequence".to_owned(),
        ));
    }
    project
        .set_sequence_drop_frame(sequence_id, drop_frame)
        .map_err(|error| CommandError::Invariant(error.to_string()))?;
    Ok(Event::SequenceTimecodeChanged {
        sequence_id,
        drop_frame,
    })
}

pub(super) fn set_sequence_canvas(
    project: &mut Project,
    sequence_id: SequenceId,
    canvas: SequenceCanvas,
) -> Result<Event, CommandError> {
    project
        .set_sequence_canvas(sequence_id, canvas)
        .map_err(|error| CommandError::Invariant(error.to_string()))?;
    Ok(Event::SequenceCanvasChanged {
        sequence_id,
        canvas,
    })
}

pub(super) fn add_marker(
    project: &mut Project,
    sequence_id: SequenceId,
    id: MarkerId,
    time: RationalTime,
    label: String,
) -> Result<Event, CommandError> {
    if !time.is_non_negative() {
        return Err(CommandError::InvalidTime {
            field: "marker_time",
            constraint: "non-negative",
        });
    }
    if label.trim().is_empty() {
        return Err(CommandError::EmptyField { field: "label" });
    }
    if project
        .sequences
        .values()
        .any(|sequence| sequence.markers.iter().any(|marker| marker.id == id))
        || project.source_marker(id).is_some()
    {
        return Err(CommandError::DuplicateId);
    }
    let sequence = project
        .sequences
        .get_mut(&sequence_id)
        .ok_or(CommandError::SequenceNotFound)?;
    let marker = Marker { id, time, label };
    let index = sequence
        .markers
        .partition_point(|existing| existing.time <= time);
    sequence.markers.insert(index, marker);
    Ok(Event::MarkerAdded { sequence_id, id })
}

pub(super) fn delete_marker(
    project: &mut Project,
    sequence_id: SequenceId,
    marker_id: MarkerId,
) -> Result<Event, CommandError> {
    let sequence = project
        .sequences
        .get_mut(&sequence_id)
        .ok_or(CommandError::SequenceNotFound)?;
    let index = sequence
        .markers
        .iter()
        .position(|marker| marker.id == marker_id)
        .ok_or(CommandError::MarkerNotFound)?;
    sequence.markers.remove(index);
    project.set_marker_comment(marker_id, String::new());
    Ok(Event::MarkerDeleted {
        sequence_id,
        id: marker_id,
    })
}

pub(super) fn add_transition(
    project: &mut Project,
    sequence_id: SequenceId,
    transition: Transition,
) -> Result<Event, CommandError> {
    if !transition.duration.is_positive() {
        return Err(CommandError::InvalidTime {
            field: "transition_duration",
            constraint: "positive",
        });
    }
    if project.sequences.values().any(|sequence| {
        sequence
            .transitions
            .iter()
            .any(|existing| existing.id == transition.id)
    }) {
        return Err(CommandError::DuplicateId);
    }
    let sequence = project
        .sequences
        .get_mut(&sequence_id)
        .ok_or(CommandError::SequenceNotFound)?;
    let track = sequence
        .tracks
        .iter()
        .find(|track| {
            track.kind == transition.kind.track_kind()
                && track
                    .clips
                    .iter()
                    .any(|clip| clip.id == transition.outgoing_clip)
                && track
                    .clips
                    .iter()
                    .any(|clip| clip.id == transition.incoming_clip)
        })
        .ok_or(CommandError::ClipNotFound)?;
    let outgoing = track
        .clips
        .iter()
        .find(|clip| clip.id == transition.outgoing_clip)
        .ok_or(CommandError::ClipNotFound)?;
    let incoming = track
        .clips
        .iter()
        .find(|clip| clip.id == transition.incoming_clip)
        .ok_or(CommandError::ClipNotFound)?;
    let outgoing_end = outgoing
        .timeline_end()
        .map_err(|_| CommandError::InvalidTime {
            field: "transition_boundary",
            constraint: "representable",
        })?;
    let handles = transition
        .handles()
        .map_err(|_| CommandError::InvalidTime {
            field: "transition_duration",
            constraint: "representable",
        })?;
    let timeline = |clip: &Clip| {
        clip.timeline_duration()
            .map_err(|error| CommandError::Commit(error.to_string()))
    };
    let preroll = incoming
        .source_span(handles.incoming_preroll)
        .map_err(|error| CommandError::Commit(error.to_string()))?;
    if incoming.timeline_start != outgoing_end
        || handles.before_cut > timeline(outgoing)?
        || handles.after_cut > timeline(incoming)?
        || preroll > incoming.source_start
    {
        return Err(CommandError::InvalidTransition);
    }
    let id = transition.id;
    sequence.transitions.push(transition);
    Ok(Event::TransitionAdded { sequence_id, id })
}

pub(super) fn delete_transition(
    project: &mut Project,
    sequence_id: SequenceId,
    transition_id: TransitionId,
) -> Result<Event, CommandError> {
    let sequence = project
        .sequences
        .get_mut(&sequence_id)
        .ok_or(CommandError::SequenceNotFound)?;
    let index = sequence
        .transitions
        .iter()
        .position(|transition| transition.id == transition_id)
        .ok_or(CommandError::TransitionNotFound)?;
    sequence.transitions.remove(index);
    Ok(Event::TransitionDeleted {
        sequence_id,
        id: transition_id,
    })
}

/// Changes a video transition's kind and settings; refused for audio
/// crossfades, settings the kind does not take, or a transition touching a
/// locked track.
pub(super) fn set_transition_style(
    project: &mut Project,
    sequence_id: SequenceId,
    transition_id: TransitionId,
    kind: TransitionKind,
    settings: prism_project::TransitionSettings,
) -> Result<Event, CommandError> {
    let sequence = project
        .sequences
        .get_mut(&sequence_id)
        .ok_or(CommandError::SequenceNotFound)?;
    let index = sequence
        .transitions
        .iter()
        .position(|transition| transition.id == transition_id)
        .ok_or(CommandError::TransitionNotFound)?;
    let outgoing = sequence.transitions[index].outgoing_clip;
    if sequence.transitions[index].kind.track_kind() != TrackKind::Video
        || kind.track_kind() != TrackKind::Video
        || !settings.suits(kind)
    {
        return Err(CommandError::InvalidTransition);
    }
    let track = sequence
        .tracks
        .iter()
        .find(|track| track.clips.iter().any(|clip| clip.id == outgoing))
        .ok_or(CommandError::ClipNotFound)?;
    ensure_track_editable(track)?;
    sequence.transitions[index].kind = kind;
    project.set_transition_settings(transition_id, settings);
    Ok(Event::TransitionStyleChanged {
        id: transition_id,
        kind,
        settings,
    })
}

pub(super) fn create_track(
    project: &mut Project,
    sequence_id: SequenceId,
    id: TrackId,
    kind: TrackKind,
) -> Result<Event, CommandError> {
    let sequence = project
        .sequences
        .get_mut(&sequence_id)
        .ok_or(CommandError::SequenceNotFound)?;
    if sequence.tracks.iter().any(|track| track.id == id) {
        return Err(CommandError::DuplicateId);
    }
    sequence.tracks.push(Track {
        id,
        kind,
        clips: Vec::new(),
        locked: false,
        visible: true,
        muted: false,
    });
    Ok(Event::TrackCreated { sequence_id, id })
}

pub(super) fn set_track_locked(
    project: &mut Project,
    sequence_id: SequenceId,
    track_id: TrackId,
    locked: bool,
) -> Result<Event, CommandError> {
    let track = find_track_mut(project, sequence_id, track_id)?;
    track.locked = locked;
    Ok(Event::TrackLockChanged { track_id, locked })
}

/// Points a clip at other media and a new source start; everything else
/// about the clip stays.
pub(super) fn set_clip_source(
    project: &mut Project,
    sequence_id: SequenceId,
    track_id: TrackId,
    clip_id: ClipId,
    media_id: MediaAssetId,
    source_start: RationalTime,
) -> Result<Event, CommandError> {
    if !project.media.contains_key(&media_id) {
        return Err(CommandError::MediaNotFound);
    }
    if !source_start.is_non_negative() {
        return Err(CommandError::InvalidTime {
            field: "source_start",
            constraint: "non-negative",
        });
    }
    let track = find_track_mut(project, sequence_id, track_id)?;
    ensure_track_editable(track)?;
    let clip = track
        .clips
        .iter_mut()
        .find(|clip| clip.id == clip_id)
        .ok_or(CommandError::ClipNotFound)?;
    clip.media_id = media_id;
    clip.source_start = source_start;
    // A multicam clip given another angle's file plays that angle; given
    // any other file, it is an ordinary clip.
    let angle = project.clip_angle(clip_id).and_then(|current| {
        let angle = project
            .multicam_source(current.source)?
            .angle_of(media_id)?;
        Some(prism_project::ClipAngle { angle, ..current })
    });
    project.set_clip_angle(clip_id, angle);
    Ok(Event::ClipSourceChanged { id: clip_id })
}

/// Holds a video clip on a source frame, or releases it.
pub(super) fn set_clip_hold(
    project: &mut Project,
    sequence_id: SequenceId,
    track_id: TrackId,
    clip_id: ClipId,
    hold: Option<RationalTime>,
) -> Result<Event, CommandError> {
    let track = find_track_mut(project, sequence_id, track_id)?;
    ensure_track_editable(track)?;
    if track.kind != TrackKind::Video {
        return Err(CommandError::InvalidClipHold(
            "frame hold applies to video clips",
        ));
    }
    if !track.clips.iter().any(|clip| clip.id == clip_id) {
        return Err(CommandError::ClipNotFound);
    }
    if hold.is_some() && project.clip_time_remap(clip_id).is_some() {
        return Err(CommandError::InvalidClipHold(
            "remove the clip's time remap before holding a frame",
        ));
    }
    if hold.is_some_and(|time| !time.is_non_negative()) {
        return Err(CommandError::InvalidClipHold(
            "the held frame time must not be negative",
        ));
    }
    project.set_clip_hold(clip_id, hold);
    Ok(Event::ClipHoldChanged { id: clip_id, hold })
}

/// Sets a video clip's blend mode.
pub(super) fn set_clip_blend_mode(
    project: &mut Project,
    sequence_id: SequenceId,
    track_id: TrackId,
    clip_id: ClipId,
    mode: prism_project::ClipBlendMode,
) -> Result<Event, CommandError> {
    let track = find_track_mut(project, sequence_id, track_id)?;
    ensure_track_editable(track)?;
    if track.kind != TrackKind::Video {
        return Err(CommandError::InvalidClipEffects(
            "blend modes apply to video clips",
        ));
    }
    if !track.clips.iter().any(|clip| clip.id == clip_id) {
        return Err(CommandError::ClipNotFound);
    }
    project.set_clip_blend_mode(clip_id, mode);
    Ok(Event::ClipBlendModeChanged { id: clip_id, mode })
}

/// Sets a video clip's frame sampling.
pub(super) fn set_clip_frame_sampling(
    project: &mut Project,
    sequence_id: SequenceId,
    track_id: TrackId,
    clip_id: ClipId,
    sampling: prism_project::FrameSampling,
) -> Result<Event, CommandError> {
    let track = find_track_mut(project, sequence_id, track_id)?;
    ensure_track_editable(track)?;
    if track.kind != TrackKind::Video {
        return Err(CommandError::InvalidClipEffects(
            "frame sampling applies to video clips",
        ));
    }
    if !track.clips.iter().any(|clip| clip.id == clip_id) {
        return Err(CommandError::ClipNotFound);
    }
    project.set_clip_frame_sampling(clip_id, sampling);
    Ok(Event::ClipFrameSamplingChanged {
        id: clip_id,
        sampling,
    })
}

/// Enables or disables clips of a sequence (#682).
pub(super) fn set_clips_enabled(
    project: &mut Project,
    sequence_id: SequenceId,
    clip_ids: &[ClipId],
    enabled: bool,
) -> Result<Event, CommandError> {
    let sequence = project
        .sequences
        .get(&sequence_id)
        .ok_or(CommandError::SequenceNotFound)?;
    if clip_ids.is_empty() {
        return Err(CommandError::ClipNotFound);
    }
    for clip_id in clip_ids {
        let track = sequence
            .tracks
            .iter()
            .find(|track| track.clips.iter().any(|clip| clip.id == *clip_id))
            .ok_or(CommandError::ClipNotFound)?;
        ensure_track_editable(track)?;
    }
    for clip_id in clip_ids {
        project.set_clip_enabled(*clip_id, enabled);
    }
    Ok(Event::ClipsEnabledChanged {
        ids: clip_ids.to_vec(),
        enabled,
    })
}

/// Sets whether an audio clip keeps its pitch when re-timed.
pub(super) fn set_clip_maintain_pitch(
    project: &mut Project,
    sequence_id: SequenceId,
    track_id: TrackId,
    clip_id: ClipId,
    maintain: bool,
) -> Result<Event, CommandError> {
    let track = find_track_mut(project, sequence_id, track_id)?;
    ensure_track_editable(track)?;
    if track.kind != TrackKind::Audio {
        return Err(CommandError::InvalidClipEffects(
            "Maintain Audio Pitch applies to audio clips",
        ));
    }
    if !track.clips.iter().any(|clip| clip.id == clip_id) {
        return Err(CommandError::ClipNotFound);
    }
    project.set_clip_maintain_pitch(clip_id, maintain);
    Ok(Event::ClipMaintainPitchChanged {
        id: clip_id,
        maintain,
    })
}

/// Names a track or clears its name. A locked track can be renamed: the
/// name changes no media.
pub(super) fn rename_track(
    project: &mut Project,
    sequence_id: SequenceId,
    track_id: TrackId,
    name: &str,
) -> Result<Event, CommandError> {
    find_track_mut(project, sequence_id, track_id)?;
    let name = name.trim();
    if name.chars().count() > prism_project::TRACK_NAME_LIMIT {
        return Err(CommandError::InvalidTrackName(
            "a track name is at most 64 characters",
        ));
    }
    if name.chars().any(char::is_control) {
        return Err(CommandError::InvalidTrackName(
            "a track name cannot hold control characters",
        ));
    }
    project.set_track_name(track_id, name);
    Ok(Event::TrackRenamed {
        id: track_id,
        name: project.track_name(track_id).map(str::to_owned),
    })
}

/// Sets or clears an audio clip's type.
pub(super) fn set_clip_audio_type(
    project: &mut Project,
    sequence_id: SequenceId,
    track_id: TrackId,
    clip_id: ClipId,
    kind: Option<prism_project::AudioClipType>,
) -> Result<Event, CommandError> {
    let track = find_track_mut(project, sequence_id, track_id)?;
    ensure_track_editable(track)?;
    if track.kind != TrackKind::Audio {
        return Err(CommandError::InvalidClipEffects(
            "audio types apply to audio clips",
        ));
    }
    if !track.clips.iter().any(|clip| clip.id == clip_id) {
        return Err(CommandError::ClipNotFound);
    }
    project.set_clip_audio_type(clip_id, kind);
    Ok(Event::ClipAudioTypeChanged { id: clip_id, kind })
}

/// Sync-lock is a track setting, so it may change on a locked track too.
pub(super) fn set_track_sync_lock(
    project: &mut Project,
    sequence_id: SequenceId,
    track_id: TrackId,
    sync_locked: bool,
) -> Result<Event, CommandError> {
    find_track_mut(project, sequence_id, track_id)?;
    project.set_sync_locked(track_id, sync_locked);
    Ok(Event::TrackSyncLockChanged {
        track_id,
        sync_locked,
    })
}

pub(super) fn set_track_visible(
    project: &mut Project,
    sequence_id: SequenceId,
    track_id: TrackId,
    visible: bool,
) -> Result<Event, CommandError> {
    let track = find_track_mut(project, sequence_id, track_id)?;
    track.visible = visible;
    Ok(Event::TrackVisibilityChanged { track_id, visible })
}

pub(super) fn set_track_muted(
    project: &mut Project,
    sequence_id: SequenceId,
    track_id: TrackId,
    muted: bool,
) -> Result<Event, CommandError> {
    let track = find_track_mut(project, sequence_id, track_id)?;
    track.muted = muted;
    Ok(Event::TrackMuteChanged { track_id, muted })
}

pub(super) fn reorder_track(
    project: &mut Project,
    sequence_id: SequenceId,
    track_id: TrackId,
    destination_index: usize,
) -> Result<Event, CommandError> {
    let sequence = project
        .sequences
        .get_mut(&sequence_id)
        .ok_or(CommandError::SequenceNotFound)?;
    let current_index = sequence
        .tracks
        .iter()
        .position(|track| track.id == track_id)
        .ok_or(CommandError::TrackNotFound)?;
    if destination_index >= sequence.tracks.len() {
        return Err(CommandError::InvalidTrackIndex);
    }
    if current_index != destination_index {
        let track = sequence.tracks.remove(current_index);
        sequence.tracks.insert(destination_index, track);
    }
    Ok(Event::TrackReordered {
        sequence_id,
        track_id,
        destination_index,
    })
}

#[derive(Clone, Copy)]
pub(super) struct ClipLocation {
    pub(super) sequence_id: SequenceId,
    pub(super) track_id: TrackId,
    pub(super) id: ClipId,
    pub(super) media_id: MediaAssetId,
    pub(super) timeline_start: RationalTime,
    pub(super) source_start: RationalTime,
    pub(super) source_duration: RationalTime,
    /// Playback rate; new clips play at normal speed.
    pub(super) speed: RationalTime,
}

pub(super) fn insert_clip(
    project: &mut Project,
    location: ClipLocation,
) -> Result<Event, CommandError> {
    validate_clip_time(
        location.timeline_start,
        location.source_start,
        location.source_duration,
    )?;
    if !project.media.contains_key(&location.media_id) {
        return Err(CommandError::MediaNotFound);
    }
    let track = find_track_mut(project, location.sequence_id, location.track_id)?;
    if track.locked {
        return Err(CommandError::TrackLocked);
    }
    if track.clips.iter().any(|clip| clip.id == location.id) {
        return Err(CommandError::DuplicateId);
    }
    let clip = Clip {
        speed: location.speed,
        id: location.id,
        media_id: location.media_id,
        timeline_start: location.timeline_start,
        source_start: location.source_start,
        source_duration: location.source_duration,
        transform: ClipTransform::default(),
    };
    if !Clip::is_valid_speed(clip.speed) {
        return Err(CommandError::InvalidClipSpeed);
    }
    let length = clip
        .timeline_duration()
        .map_err(|error| CommandError::Commit(error.to_string()))?;
    ensure_range_available(track, location.timeline_start, length, None)?;
    track.clips.push(Clip {
        speed: location.speed,
        id: location.id,
        media_id: location.media_id,
        timeline_start: location.timeline_start,
        source_start: location.source_start,
        source_duration: location.source_duration,
        transform: ClipTransform::default(),
    });
    track.clips.sort_by_key(|clip| clip.timeline_start);
    Ok(Event::ClipInserted {
        track_id: location.track_id,
        id: location.id,
    })
}

pub(super) fn duplicate_clip(
    project: &mut Project,
    sequence_id: SequenceId,
    track_id: TrackId,
    clip_id: ClipId,
    new_clip_id: ClipId,
    timeline_start: RationalTime,
) -> Result<Event, CommandError> {
    let (media_id, source_start, source_duration, transform, speed) = {
        let track = find_track_mut(project, sequence_id, track_id)?;
        track
            .clips
            .iter()
            .find(|clip| clip.id == clip_id)
            .map(|clip| {
                (
                    clip.media_id,
                    clip.source_start,
                    clip.source_duration,
                    clip.transform,
                    clip.speed,
                )
            })
            .ok_or(CommandError::ClipNotFound)?
    };
    insert_clip(
        project,
        ClipLocation {
            sequence_id,
            track_id,
            id: new_clip_id,
            media_id,
            timeline_start,
            source_start,
            source_duration,
            speed,
        },
    )?;
    let track = find_track_mut(project, sequence_id, track_id)?;
    let duplicate = track
        .clips
        .iter_mut()
        .find(|clip| clip.id == new_clip_id)
        .ok_or(CommandError::ClipNotFound)?;
    duplicate.transform = transform;
    let keyframes = project.clip_keyframes(clip_id).to_vec();
    project.set_clip_keyframes(new_clip_id, keyframes);
    let fades = project.clip_fades(clip_id);
    project.set_clip_fades(new_clip_id, fades);
    project.copy_clip_hold(clip_id, new_clip_id);
    project.copy_clip_angle(clip_id, new_clip_id);
    project.copy_clip_time_remap(clip_id, new_clip_id);
    project.copy_clip_effects(clip_id, new_clip_id);
    Ok(Event::ClipDuplicated {
        source_id: clip_id,
        id: new_clip_id,
    })
}

pub(super) fn move_clip(
    project: &mut Project,
    sequence_id: SequenceId,
    track_id: TrackId,
    clip_id: ClipId,
    timeline_start: RationalTime,
) -> Result<Event, CommandError> {
    if !timeline_start.is_non_negative() {
        return Err(CommandError::InvalidTime {
            field: "timeline_start",
            constraint: "non-negative",
        });
    }
    let track = find_track_mut(project, sequence_id, track_id)?;
    if track.locked {
        return Err(CommandError::TrackLocked);
    }
    let duration = track
        .clips
        .iter()
        .find(|clip| clip.id == clip_id)
        .ok_or(CommandError::ClipNotFound)?
        .timeline_duration()
        .map_err(|error| CommandError::Commit(error.to_string()))?;
    ensure_range_available(track, timeline_start, duration, Some(clip_id))?;
    let clip = track
        .clips
        .iter_mut()
        .find(|clip| clip.id == clip_id)
        .ok_or(CommandError::ClipNotFound)?;
    clip.timeline_start = timeline_start;
    track.clips.sort_by_key(|clip| clip.timeline_start);
    Ok(Event::ClipMoved {
        id: clip_id,
        timeline_start,
    })
}

pub(super) fn slip_clip(
    project: &mut Project,
    sequence_id: SequenceId,
    track_id: TrackId,
    clip_id: ClipId,
    source_delta: RationalTime,
) -> Result<Event, CommandError> {
    let track = find_track_mut(project, sequence_id, track_id)?;
    ensure_track_editable(track)?;
    let clip = track
        .clips
        .iter_mut()
        .find(|clip| clip.id == clip_id)
        .ok_or(CommandError::ClipNotFound)?;
    let source_start =
        clip.source_start
            .checked_add(source_delta)
            .map_err(|_| CommandError::InvalidTime {
                field: "source_delta",
                constraint: "representable",
            })?;
    if !source_start.is_non_negative() {
        return Err(CommandError::InvalidTime {
            field: "source_delta",
            constraint: "source start must remain non-negative",
        });
    }
    clip.source_start = source_start;
    Ok(Event::ClipSlipped { id: clip_id })
}

pub(super) fn roll_edit(
    project: &mut Project,
    sequence_id: SequenceId,
    track_id: TrackId,
    left_clip_id: ClipId,
    right_clip_id: ClipId,
    delta: RationalTime,
) -> Result<Event, CommandError> {
    let track = find_track_mut(project, sequence_id, track_id)?;
    ensure_track_editable(track)?;
    let left_index = track
        .clips
        .iter()
        .position(|clip| clip.id == left_clip_id)
        .ok_or(CommandError::ClipNotFound)?;
    let right_index = track
        .clips
        .iter()
        .position(|clip| clip.id == right_clip_id)
        .ok_or(CommandError::ClipNotFound)?;
    if right_index != left_index + 1 {
        return Err(CommandError::InvalidTime {
            field: "clip_boundary",
            constraint: "clips must be adjacent",
        });
    }
    let left_duration = track.clips[left_index].source_duration;
    let right_duration = track.clips[right_index].source_duration;
    // The cut moves by `delta` on the timeline; each side's source moves by
    // that times its own speed.
    let source_delta = |clip: &Clip| {
        clip.source_span(delta)
            .map_err(|_| CommandError::InvalidTime {
                field: "delta",
                constraint: "representable",
            })
    };
    let left_delta = source_delta(&track.clips[left_index])?;
    let right_delta = source_delta(&track.clips[right_index])?;
    let new_left_duration =
        left_duration
            .checked_add(left_delta)
            .map_err(|_| CommandError::InvalidTime {
                field: "delta",
                constraint: "representable",
            })?;
    let new_right_duration =
        right_duration
            .checked_sub(right_delta)
            .map_err(|_| CommandError::InvalidTime {
                field: "delta",
                constraint: "representable",
            })?;
    if !new_left_duration.is_positive() || !new_right_duration.is_positive() {
        return Err(CommandError::InvalidTime {
            field: "delta",
            constraint: "resulting durations must be positive",
        });
    }
    let right_source_start = track.clips[right_index]
        .source_start
        .checked_add(right_delta)
        .map_err(|_| CommandError::InvalidTime {
            field: "delta",
            constraint: "representable",
        })?;
    if !right_source_start.is_non_negative() {
        return Err(CommandError::InvalidTime {
            field: "delta",
            constraint: "source start must remain non-negative",
        });
    }
    track.clips[left_index].source_duration = new_left_duration;
    track.clips[right_index].timeline_start = track.clips[right_index]
        .timeline_start
        .checked_add(delta)
        .map_err(|_| CommandError::InvalidTime {
            field: "delta",
            constraint: "representable",
        })?;
    track.clips[right_index].source_start = right_source_start;
    track.clips[right_index].source_duration = new_right_duration;
    Ok(Event::ClipsRolled {
        left_clip_id,
        right_clip_id,
    })
}

pub(super) fn slide_edit(
    project: &mut Project,
    sequence_id: SequenceId,
    track_id: TrackId,
    previous_clip_id: ClipId,
    clip_id: ClipId,
    next_clip_id: ClipId,
    delta: RationalTime,
) -> Result<Event, CommandError> {
    let track = find_track_mut(project, sequence_id, track_id)?;
    ensure_track_editable(track)?;
    let previous_index = track
        .clips
        .iter()
        .position(|clip| clip.id == previous_clip_id)
        .ok_or(CommandError::ClipNotFound)?;
    let clip_index = track
        .clips
        .iter()
        .position(|clip| clip.id == clip_id)
        .ok_or(CommandError::ClipNotFound)?;
    let next_index = track
        .clips
        .iter()
        .position(|clip| clip.id == next_clip_id)
        .ok_or(CommandError::ClipNotFound)?;
    if clip_index != previous_index + 1 || next_index != clip_index + 1 {
        return Err(CommandError::InvalidTime {
            field: "clip_neighbors",
            constraint: "clips must be adjacent",
        });
    }
    let previous_duration = track.clips[previous_index].source_duration;
    let next_duration = track.clips[next_index].source_duration;
    // Neighbours' sources change by the timeline delta times their speeds.
    let source_delta = |clip: &Clip| {
        clip.source_span(delta)
            .map_err(|_| CommandError::InvalidTime {
                field: "delta",
                constraint: "representable",
            })
    };
    let previous_delta = source_delta(&track.clips[previous_index])?;
    let next_delta = source_delta(&track.clips[next_index])?;
    let new_previous_duration =
        previous_duration
            .checked_add(previous_delta)
            .map_err(|_| CommandError::InvalidTime {
                field: "delta",
                constraint: "representable",
            })?;
    let new_next_duration =
        next_duration
            .checked_sub(next_delta)
            .map_err(|_| CommandError::InvalidTime {
                field: "delta",
                constraint: "representable",
            })?;
    if !new_previous_duration.is_positive() || !new_next_duration.is_positive() {
        return Err(CommandError::InvalidTime {
            field: "delta",
            constraint: "neighbor durations must remain positive",
        });
    }
    let new_clip_start = track.clips[clip_index]
        .timeline_start
        .checked_add(delta)
        .map_err(|_| CommandError::InvalidTime {
            field: "delta",
            constraint: "representable",
        })?;
    if !new_clip_start.is_non_negative() {
        return Err(CommandError::InvalidTime {
            field: "delta",
            constraint: "clip start must remain non-negative",
        });
    }
    let new_next_source_start = track.clips[next_index]
        .source_start
        .checked_add(next_delta)
        .map_err(|_| CommandError::InvalidTime {
            field: "delta",
            constraint: "representable",
        })?;
    if !new_next_source_start.is_non_negative() {
        return Err(CommandError::InvalidTime {
            field: "delta",
            constraint: "source start must remain non-negative",
        });
    }
    track.clips[previous_index].source_duration = new_previous_duration;
    track.clips[clip_index].timeline_start = new_clip_start;
    track.clips[next_index].timeline_start = track.clips[next_index]
        .timeline_start
        .checked_add(delta)
        .map_err(|_| CommandError::InvalidTime {
            field: "delta",
            constraint: "representable",
        })?;
    track.clips[next_index].source_start = new_next_source_start;
    track.clips[next_index].source_duration = new_next_duration;
    Ok(Event::ClipsSlid { id: clip_id })
}

#[allow(clippy::too_many_arguments)]
pub(super) fn trim_clip(
    project: &mut Project,
    sequence_id: SequenceId,
    track_id: TrackId,
    clip_id: ClipId,
    timeline_start: RationalTime,
    source_start: RationalTime,
    source_duration: RationalTime,
) -> Result<Event, CommandError> {
    validate_clip_time(timeline_start, source_start, source_duration)?;
    // The new source range lasts `source_duration / speed` on the timeline;
    // keyframes are in clip-local timeline time.
    let speed = find_track_mut(project, sequence_id, track_id)?
        .clips
        .iter()
        .find(|clip| clip.id == clip_id)
        .ok_or(CommandError::ClipNotFound)?
        .speed;
    let length = if speed == prism_project::NORMAL_SPEED {
        source_duration
    } else {
        source_duration
            .checked_mul_ratio(prism_project::NORMAL_SPEED, speed)
            .map_err(|error| CommandError::Commit(error.to_string()))?
    };
    // A shorter clip keeps its animation up to the new end, holding the
    // value it had there.
    if project
        .clip_keyframes(clip_id)
        .iter()
        .any(|keyframe| keyframe.time >= length)
    {
        let frame = project
            .sequence_frame_duration(sequence_id)
            .ok_or(CommandError::SequenceNotFound)?;
        let keyframes = super::keyframe_cut::piece(
            project.clip_keyframes(clip_id),
            RationalTime::ZERO,
            length,
            frame,
        )?;
        project.set_clip_keyframes(clip_id, keyframes);
    }
    let track = find_track_mut(project, sequence_id, track_id)?;
    ensure_track_editable(track)?;
    ensure_range_available(track, timeline_start, length, Some(clip_id))?;
    let clip = track
        .clips
        .iter_mut()
        .find(|clip| clip.id == clip_id)
        .ok_or(CommandError::ClipNotFound)?;
    clip.timeline_start = timeline_start;
    clip.source_start = source_start;
    clip.source_duration = source_duration;
    track.clips.sort_by_key(|clip| clip.timeline_start);
    Ok(Event::ClipTrimmed { id: clip_id })
}

pub(super) fn set_clip_transform(
    project: &mut Project,
    sequence_id: SequenceId,
    track_id: TrackId,
    clip_id: ClipId,
    transform: ClipTransform,
) -> Result<Event, CommandError> {
    if !transform.is_valid() {
        return Err(CommandError::InvalidClipTransform);
    }
    let track = find_track_mut(project, sequence_id, track_id)?;
    if track.locked {
        return Err(CommandError::TrackLocked);
    }
    let clip = track
        .clips
        .iter_mut()
        .find(|clip| clip.id == clip_id)
        .ok_or(CommandError::ClipNotFound)?;
    clip.transform = transform;
    Ok(Event::ClipTransformChanged { id: clip_id })
}

pub(super) fn set_clip_keyframe(
    project: &mut Project,
    sequence_id: SequenceId,
    track_id: TrackId,
    clip_id: ClipId,
    keyframe: PropertyKeyframe,
) -> Result<Event, CommandError> {
    let (kind, duration) = {
        let track = find_track_mut(project, sequence_id, track_id)?;
        ensure_track_editable(track)?;
        let clip = track
            .clips
            .iter()
            .find(|clip| clip.id == clip_id)
            .ok_or(CommandError::ClipNotFound)?;
        (
            track.kind,
            clip.timeline_duration()
                .map_err(|error| CommandError::Commit(error.to_string()))?,
        )
    };
    let property_matches_track = match keyframe.property {
        AnimatedProperty::AudioGain => kind == TrackKind::Audio,
        // An effect keyframe needs that effect and setting, and a value in range.
        AnimatedProperty::Effect { effect, setting } => {
            project.effect_keyframe_fits(clip_id, effect, setting, keyframe.value)
        }
        _ => kind == TrackKind::Video,
    };
    if !keyframe.is_valid() || keyframe.time >= duration || !property_matches_track {
        return Err(CommandError::InvalidKeyframe);
    }
    let mut keyframes = project.clip_keyframes(clip_id).to_vec();
    if let Some(existing) = keyframes
        .iter_mut()
        .find(|existing| existing.property == keyframe.property && existing.time == keyframe.time)
    {
        *existing = keyframe;
    } else {
        keyframes.push(keyframe);
        keyframes.sort_by_key(|keyframe| (keyframe.property, keyframe.time));
    }
    project.set_clip_keyframes(clip_id, keyframes);
    Ok(Event::ClipKeyframeSet {
        id: clip_id,
        property: keyframe.property,
        time: keyframe.time,
    })
}

pub(super) fn delete_clip_keyframe(
    project: &mut Project,
    sequence_id: SequenceId,
    track_id: TrackId,
    clip_id: ClipId,
    property: AnimatedProperty,
    time: RationalTime,
) -> Result<Event, CommandError> {
    {
        let track = find_track_mut(project, sequence_id, track_id)?;
        ensure_track_editable(track)?;
        if !track.clips.iter().any(|clip| clip.id == clip_id) {
            return Err(CommandError::ClipNotFound);
        }
    }
    let mut keyframes = project.clip_keyframes(clip_id).to_vec();
    let position = keyframes
        .iter()
        .position(|keyframe| keyframe.property == property && keyframe.time == time)
        .ok_or(CommandError::KeyframeNotFound)?;
    keyframes.remove(position);
    project.set_clip_keyframes(clip_id, keyframes);
    Ok(Event::ClipKeyframeDeleted {
        id: clip_id,
        property,
        time,
    })
}

pub(super) fn split_clip(
    project: &mut Project,
    sequence_id: SequenceId,
    track_id: TrackId,
    clip_id: ClipId,
    right_clip_id: ClipId,
    timeline_position: RationalTime,
) -> Result<Event, CommandError> {
    let original_keyframes = project.clip_keyframes(clip_id).to_vec();
    let track = find_track_mut(project, sequence_id, track_id)?;
    ensure_track_editable(track)?;
    if track.clips.iter().any(|clip| clip.id == right_clip_id) {
        return Err(CommandError::DuplicateId);
    }
    let index = track
        .clips
        .iter()
        .position(|clip| clip.id == clip_id)
        .ok_or(CommandError::ClipNotFound)?;
    let original = track.clips[index].clone();
    let original_end = original
        .timeline_end()
        .map_err(|error| CommandError::Commit(error.to_string()))?;
    if timeline_position <= original.timeline_start || timeline_position >= original_end {
        return Err(CommandError::InvalidTime {
            field: "timeline_position",
            constraint: "strictly inside the clip",
        });
    }
    // The cut is in timeline time; at a speed other than 1 the source time on
    // each side is that length times the speed.
    let left_duration = timeline_position
        .checked_sub(original.timeline_start)
        .map_err(|error| CommandError::Commit(error.to_string()))?;
    let left_source = original
        .source_span(left_duration)
        .map_err(|error| CommandError::Commit(error.to_string()))?;
    let right_source_start = original
        .source_start
        .checked_add(left_source)
        .map_err(|error| CommandError::Commit(error.to_string()))?;
    let right_duration = original
        .source_duration
        .checked_sub(left_source)
        .map_err(|error| CommandError::Commit(error.to_string()))?;
    track.clips[index].source_duration = left_source;
    track.clips.insert(
        index + 1,
        Clip {
            speed: original.speed,
            id: right_clip_id,
            media_id: original.media_id,
            timeline_start: timeline_position,
            source_start: right_source_start,
            source_duration: right_duration,
            transform: original.transform,
        },
    );
    let frame = project
        .sequence_frame_duration(sequence_id)
        .ok_or(CommandError::SequenceNotFound)?;
    let whole = original_end
        .checked_sub(original.timeline_start)
        .map_err(|error| CommandError::Commit(error.to_string()))?;
    let left_keyframes = super::keyframe_cut::piece(
        &original_keyframes,
        RationalTime::ZERO,
        left_duration,
        frame,
    )?;
    let right_keyframes =
        super::keyframe_cut::piece(&original_keyframes, left_duration, whole, frame)?;
    project.set_clip_keyframes(clip_id, left_keyframes);
    project.set_clip_keyframes(right_clip_id, right_keyframes);
    project.partition_clip_fades(clip_id, Some(clip_id), Some(right_clip_id));
    project.copy_clip_hold(clip_id, right_clip_id);
    project.copy_clip_angle(clip_id, right_clip_id);
    project.copy_clip_effects(clip_id, right_clip_id);
    Ok(Event::ClipSplit {
        left_id: clip_id,
        right_id: right_clip_id,
    })
}

pub(super) fn delete_clip(
    project: &mut Project,
    sequence_id: SequenceId,
    track_id: TrackId,
    clip_id: ClipId,
) -> Result<Event, CommandError> {
    {
        let track = find_track_mut(project, sequence_id, track_id)?;
        ensure_track_editable(track)?;
        let index = track
            .clips
            .iter()
            .position(|clip| clip.id == clip_id)
            .ok_or(CommandError::ClipNotFound)?;
        track.clips.remove(index);
    }
    project.remove_clip_keyframes(clip_id);
    project.detach_clip_from_link(clip_id);
    Ok(Event::ClipDeleted { id: clip_id })
}

pub(super) fn ripple_delete(
    project: &mut Project,
    sequence_id: SequenceId,
    track_id: TrackId,
    clip_id: ClipId,
) -> Result<Event, CommandError> {
    let shifted_count = {
        let track = find_track_mut(project, sequence_id, track_id)?;
        ensure_track_editable(track)?;
        let index = track
            .clips
            .iter()
            .position(|clip| clip.id == clip_id)
            .ok_or(CommandError::ClipNotFound)?;
        let removed = track.clips.remove(index);
        let removed_length = removed
            .timeline_duration()
            .map_err(|error| CommandError::Commit(error.to_string()))?;
        let mut shifted_count = 0;
        for clip in track
            .clips
            .iter_mut()
            .filter(|clip| clip.timeline_start > removed.timeline_start)
        {
            clip.timeline_start =
                clip.timeline_start
                    .checked_sub(removed_length)
                    .map_err(|_| CommandError::InvalidTime {
                        field: "timeline_start",
                        constraint: "representable",
                    })?;
            shifted_count += 1;
        }
        shifted_count
    };
    project.remove_clip_keyframes(clip_id);
    project.detach_clip_from_link(clip_id);
    Ok(Event::ClipRippleDeleted {
        id: clip_id,
        shifted_count,
    })
}

pub(super) fn ensure_track_editable(track: &Track) -> Result<(), CommandError> {
    if track.locked {
        return Err(CommandError::TrackLocked);
    }
    Ok(())
}

pub(super) fn find_track_mut(
    project: &mut Project,
    sequence_id: SequenceId,
    track_id: TrackId,
) -> Result<&mut Track, CommandError> {
    project
        .sequences
        .get_mut(&sequence_id)
        .ok_or(CommandError::SequenceNotFound)?
        .tracks
        .iter_mut()
        .find(|track| track.id == track_id)
        .ok_or(CommandError::TrackNotFound)
}

pub(super) fn validate_clip_time(
    timeline_start: RationalTime,
    source_start: RationalTime,
    source_duration: RationalTime,
) -> Result<(), CommandError> {
    for (field, value) in [
        ("timeline_start", timeline_start),
        ("source_start", source_start),
    ] {
        if !value.is_non_negative() {
            return Err(CommandError::InvalidTime {
                field,
                constraint: "non-negative",
            });
        }
    }
    if !source_duration.is_positive() {
        return Err(CommandError::InvalidTime {
            field: "source_duration",
            constraint: "positive",
        });
    }
    Ok(())
}

pub(super) fn ensure_range_available(
    track: &Track,
    start: RationalTime,
    duration: RationalTime,
    ignored_clip: Option<ClipId>,
) -> Result<(), CommandError> {
    let end = start
        .checked_add(duration)
        .map_err(|error| CommandError::Commit(error.to_string()))?;
    for clip in &track.clips {
        if ignored_clip == Some(clip.id) {
            continue;
        }
        let clip_end = clip
            .timeline_end()
            .map_err(|error| CommandError::Commit(error.to_string()))?;
        if start < clip_end && clip.timeline_start < end {
            return Err(CommandError::ClipOverlap);
        }
    }
    Ok(())
}
