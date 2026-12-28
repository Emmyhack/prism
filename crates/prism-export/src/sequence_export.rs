//! Complete multitrack sequence planning and feature-gated `FFmpeg` execution.

use super::blend_export::{SequenceBlendWindow, blend_windows, write_track_composite};
use super::format::VideoEncoder;
use super::mix_export::MixAudioFile;
use super::remap_export::{push_remapped_segments, remap_piece_at};
use super::{
    BasicMp4Exporter, ExportCancellation, ExportError, ExportFormat, ExportPreset, ExportReport,
    SingleAudioTrackExportPlan, TemporaryExport, format_timestamp, plan_single_audio_track,
    run_encoder, temporary_output_path, validate_output_path, validate_temporary_output,
    validate_temporary_output_with_audio,
};
use prism_audio::MIX_SAMPLE_RATE;
use prism_core::{ClipId, MediaAssetId, SequenceId, TrackId};
use prism_project::{
    ClipTransform, Project, Sequence, SequenceCanvas, Title, Track, TrackKind, Transition,
    TransitionKind, VideoEffect,
};
use prism_render::{
    CpuFrame, ffmpeg_clip_transform_filter, ffmpeg_effect_filters,
    ffmpeg_timed_clip_transform_filter, render_styled_titles,
};
use prism_timeline::RationalTime;
use std::{
    ffi::OsString,
    fmt::Write as _,
    fs::File,
    io::{BufWriter, Write as _},
    path::{Path, PathBuf},
    process::Command,
};

/// Output settings for complete multitrack sequence export.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SequenceMp4ExportRequest {
    /// Final encoded width in pixels.
    pub width: u32,
    /// Final encoded height in pixels.
    pub height: u32,
    /// Exact output frame rate. Frames are sampled on this grid with nearest
    /// timestamp selection after each source is decoded.
    pub frame_rate: RationalTime,
    /// Target H.264 bitrate in kilobits per second.
    pub video_bitrate_kbps: u32,
    /// Target AAC bitrate in kilobits per second.
    pub audio_bitrate_kbps: u32,
    /// New final output path.
    pub output: PathBuf,
}

impl SequenceMp4ExportRequest {
    /// Creates a complete-sequence request from a fixed built-in preset.
    #[must_use]
    pub fn from_preset(preset: ExportPreset, output: PathBuf) -> Self {
        let (width, height, frame_rate, video_bitrate_kbps) = preset.settings();
        Self {
            width,
            height,
            frame_rate,
            video_bitrate_kbps,
            audio_bitrate_kbps: preset.audio_bitrate_kbps(),
            output,
        }
    }

    /// Creates a source-match request after media inspection supplies exact
    /// source geometry and frame rate.
    #[must_use]
    pub fn source_match(
        width: u32,
        height: u32,
        frame_rate: RationalTime,
        video_bitrate_kbps: u32,
        output: PathBuf,
    ) -> Self {
        Self::custom(width, height, frame_rate, video_bitrate_kbps, 192, output)
    }

    /// Creates a custom request with caller-selected settings.
    #[must_use]
    pub fn custom(
        width: u32,
        height: u32,
        frame_rate: RationalTime,
        video_bitrate_kbps: u32,
        audio_bitrate_kbps: u32,
        output: PathBuf,
    ) -> Self {
        Self {
            width,
            height,
            frame_rate,
            video_bitrate_kbps,
            audio_bitrate_kbps,
            output,
        }
    }
}

/// One contiguous visual segment in a composed video track.
#[derive(Clone, Debug, PartialEq)]
pub enum SequenceVideoSegment {
    /// Transparent track time with no active clip.
    Gap {
        /// Exact sequence start.
        timeline_start: RationalTime,
        /// Exact positive duration.
        duration: RationalTime,
    },
    /// One visible source range.
    Clip {
        /// Authoritative clip identifier.
        clip_id: ClipId,
        /// Referenced media.
        media_id: MediaAssetId,
        /// Exact sequence start.
        timeline_start: RationalTime,
        /// Exact source start.
        source_start: RationalTime,
        /// Exact positive timeline duration.
        duration: RationalTime,
        /// Clip speed; the source read is `duration * speed`.
        speed: RationalTime,
        /// Nondestructive visual transform.
        transform: ClipTransform,
        /// Frame hold: `source_start` is the held frame, shown for the
        /// whole duration.
        held: bool,
        /// Video effects in the order they apply.
        effects: Vec<VideoEffect>,
    },
    /// Video transition rendered from two source ranges and their handles:
    /// a dissolve, a dip, or a wipe, push or slide (`docs/QUESTIONS.md`,
    /// "Dip transitions" and "Wipe, push and slide transitions").
    Dissolve {
        /// How the two clips are mixed.
        kind: TransitionKind,
        /// Direction and softness of a moving kind.
        settings: prism_project::TransitionSettings,
        /// Outgoing clip.
        outgoing_clip: ClipId,
        /// Incoming clip.
        incoming_clip: ClipId,
        /// Outgoing media.
        outgoing_media: MediaAssetId,
        /// Incoming media.
        incoming_media: MediaAssetId,
        /// Exact sequence start of the transition window.
        timeline_start: RationalTime,
        /// Exact outgoing source start including post-roll.
        outgoing_source_start: RationalTime,
        /// Exact incoming source start including pre-roll.
        incoming_source_start: RationalTime,
        /// Exact transition duration.
        duration: RationalTime,
        /// Outgoing clip speed.
        outgoing_speed: RationalTime,
        /// Incoming clip speed.
        incoming_speed: RationalTime,
        /// Required outgoing media after its visible range.
        outgoing_postroll: RationalTime,
        /// Time at the start of the window shown as the incoming clip's first
        /// frame, because its source has no earlier media.
        incoming_hold: RationalTime,
        /// Time at the end of the window shown as the outgoing clip's last
        /// frame, because its source has no later media. Set at export, when
        /// source lengths are probed.
        outgoing_hold: RationalTime,
        /// Outgoing clip visual transform.
        outgoing_transform: ClipTransform,
        /// Incoming clip visual transform.
        incoming_transform: ClipTransform,
        /// Outgoing clip video effects.
        outgoing_effects: Vec<VideoEffect>,
        /// Incoming clip video effects.
        incoming_effects: Vec<VideoEffect>,
    },
}

/// Deterministic visual plan for one visible video track.
#[derive(Clone, Debug, PartialEq)]
pub struct SequenceVideoTrackPlan {
    /// Authoritative track identifier.
    pub track_id: TrackId,
    /// Contiguous segments covering the complete sequence duration.
    pub segments: Vec<SequenceVideoSegment>,
    /// Where the track's clips blend with a mode other than Normal.
    pub blend_windows: Vec<SequenceBlendWindow>,
    /// The track's adjustment layer clips (`docs/QUESTIONS.md`,
    /// "Adjustment layers"), which show as gaps in `segments` and apply
    /// their effects to the tracks beneath.
    pub adjustments: Vec<super::adjustment_export::AdjustmentWindow>,
}

/// Deterministic audible plan for one unmuted audio track.
#[derive(Clone, Debug, PartialEq)]
pub struct SequenceAudioTrackPlan {
    /// Authoritative track identifier.
    pub track_id: TrackId,
    /// Existing exact clip/gap plan; the filter pads its tail to sequence end.
    pub plan: SingleAudioTrackExportPlan,
}

/// Complete active-track interpretation of a sequence.
#[derive(Clone, Debug, PartialEq)]
pub struct SequenceExportPlan {
    /// Authoritative sequence identifier.
    pub sequence_id: SequenceId,
    /// Full sequence duration, including gaps and inactive-track tail time.
    pub duration: RationalTime,
    /// Persisted output-pixel coordinate space.
    pub canvas: SequenceCanvas,
    /// Visible video tracks in authoritative track order.
    pub video_tracks: Vec<SequenceVideoTrackPlan>,
    /// Unmuted audio tracks in authoritative track order.
    pub audio_tracks: Vec<SequenceAudioTrackPlan>,
    /// Sequence-level titles in authoritative render order.
    pub titles: Vec<Title>,
    /// Text styles for those titles; a title without one is drawn plainly.
    pub title_styles: std::collections::BTreeMap<prism_core::TitleId, prism_project::TitleStyle>,
    /// Captions burned in after the titles, each with its time window
    /// (empty unless burn-in is chosen).
    pub captions: Vec<(Title, prism_project::TitleStyle)>,
    /// The project's LUT files, for LUT effects.
    pub luts: std::collections::BTreeMap<prism_core::LutId, String>,
}

/// Plans all visible video and unmuted audio tracks without launching tools.
///
/// # Errors
///
/// Returns [`ExportError`] for missing sequences, empty output, invalid layout,
/// unavailable incoming preroll, or exact-time overflow.
pub fn plan_sequence_export(
    project: &Project,
    sequence_id: SequenceId,
) -> Result<SequenceExportPlan, ExportError> {
    let sequence = project
        .sequences
        .get(&sequence_id)
        .ok_or(ExportError::SequenceNotFound)?;
    let duration = sequence.duration()?;
    super::nest_export::refuse_nests(project, sequence)?;
    let canvas = project
        .sequence_canvas(sequence_id)
        .ok_or(ExportError::SequenceNotFound)?;
    if !duration.is_positive() {
        return Err(ExportError::EmptyPlan);
    }
    let mut video_tracks = Vec::new();
    let mut audio_tracks = Vec::new();
    for track in &sequence.tracks {
        match track.kind {
            TrackKind::Video if track.visible && !track.clips.is_empty() => {
                video_tracks.push(plan_video_track(project, sequence, track, duration)?);
            }
            TrackKind::Audio if !track.muted && !track.clips.is_empty() => {
                audio_tracks.push(SequenceAudioTrackPlan {
                    track_id: track.id,
                    plan: plan_single_audio_track(project, sequence_id, track.id)?,
                });
            }
            TrackKind::Video | TrackKind::Audio => {}
        }
    }
    // An audio-only sequence (a podcast) exports over a black picture.
    if video_tracks.is_empty() && audio_tracks.is_empty() && sequence.titles.is_empty() {
        return Err(ExportError::EmptyPlan);
    }
    Ok(SequenceExportPlan {
        sequence_id,
        duration,
        canvas,
        video_tracks,
        audio_tracks,
        titles: sequence.titles.clone(),
        title_styles: sequence
            .titles
            .iter()
            .filter_map(|title| Some((title.id, project.title_styles().get(&title.id)?.clone())))
            .collect(),
        captions: Vec::new(),
        luts: project.luts().clone(),
    })
}

fn plan_video_track(
    project: &Project,
    sequence: &Sequence,
    track: &Track,
    sequence_duration: RationalTime,
) -> Result<SequenceVideoTrackPlan, ExportError> {
    let mut segments = Vec::new();
    let mut adjustments = Vec::new();
    let mut cursor = RationalTime::ZERO;
    for (index, clip) in track.clips.iter().enumerate() {
        let incoming = index
            .checked_sub(1)
            .and_then(|previous| transition_between(sequence, track.clips[previous].id, clip.id));
        let outgoing = track
            .clips
            .get(index.saturating_add(1))
            .and_then(|next| transition_between(sequence, clip.id, next.id));
        if project.is_adjustment_media(clip.media_id) {
            // No picture of its own: the gap before the next clip covers it.
            if incoming.is_some() || outgoing.is_some() {
                return Err(ExportError::TransitionOnAdjustmentLayer(clip.id));
            }
            adjustments.extend(super::adjustment_export::adjustment_windows(
                project,
                sequence.id,
                clip,
            )?);
            continue;
        }
        if let Some(next) = outgoing.and_then(|_| track.clips.get(index.saturating_add(1)))
            && project.is_adjustment_media(next.media_id)
        {
            return Err(ExportError::TransitionOnAdjustmentLayer(next.id));
        }
        let incoming_after = incoming
            .map(Transition::handles)
            .transpose()?
            .map_or(RationalTime::ZERO, |handles| handles.after_cut);
        let outgoing_before = outgoing
            .map(Transition::handles)
            .transpose()?
            .map_or(RationalTime::ZERO, |handles| handles.before_cut);
        let normal_start = clip.timeline_start.checked_add(incoming_after)?;
        if cursor < normal_start {
            push_gap(&mut segments, cursor, normal_start.checked_sub(cursor)?)?;
        }
        let clip_end = clip.timeline_end()?;
        let normal_end = clip_end.checked_sub(outgoing_before)?;
        if normal_end > normal_start {
            let source_start = clip
                .source_start
                .checked_add(clip.source_span(incoming_after)?)?;
            push_clip_segments(
                &mut segments,
                project,
                sequence.id,
                clip,
                normal_start,
                source_start,
                normal_end.checked_sub(normal_start)?,
            )?;
        }
        if let Some(transition) = outgoing {
            let next = track
                .clips
                .get(index.saturating_add(1))
                .ok_or(ExportError::InvalidTrackLayout)?;
            if project.clip_hold(clip.id).is_some() || project.clip_hold(next.id).is_some() {
                return Err(ExportError::DissolveOnHeldClip);
            }
            if [clip.id, next.id]
                .iter()
                .any(|id| project.clip_time_remap(*id).is_some())
            {
                return Err(ExportError::DissolveOnRemappedClip);
            }
            segments.push(dissolve_segment(
                project, clip, next, transition, normal_end,
            )?);
            cursor = normal_end.checked_add(transition.duration)?;
        } else {
            cursor = clip_end;
        }
    }
    if cursor < sequence_duration {
        push_gap(
            &mut segments,
            cursor,
            sequence_duration.checked_sub(cursor)?,
        )?;
    }
    Ok(SequenceVideoTrackPlan {
        track_id: track.id,
        blend_windows: blend_windows(project, &segments)?,
        segments,
        adjustments,
    })
}

/// The dissolve from `clip` into `next` starting at `normal_end`. Handles are
/// timeline lengths; each clip reads them as `handle * speed` of source.
fn dissolve_segment(
    project: &Project,
    clip: &prism_project::Clip,
    next: &prism_project::Clip,
    transition: &Transition,
    normal_end: RationalTime,
) -> Result<SequenceVideoSegment, ExportError> {
    let handles = transition.handles()?;
    // Missing media before the incoming clip is held on its first frame.
    let wanted_start = next
        .source_start
        .checked_sub(next.source_span(handles.incoming_preroll)?)?;
    let (incoming_source_start, incoming_hold) = if wanted_start.is_negative() {
        (
            RationalTime::ZERO,
            super::retime::timeline_span(
                RationalTime::ZERO.checked_sub(wanted_start)?,
                next.speed,
            )?,
        )
    } else {
        (wanted_start, RationalTime::ZERO)
    };
    if incoming_hold >= transition.duration {
        return Err(ExportError::SourceHandleUnavailable(next.id));
    }
    Ok(SequenceVideoSegment::Dissolve {
        kind: transition.kind,
        settings: project.transition_settings(transition.id),
        outgoing_clip: clip.id,
        incoming_clip: next.id,
        outgoing_media: clip.media_id,
        incoming_media: next.media_id,
        timeline_start: normal_end,
        outgoing_source_start: clip
            .source_start
            .checked_add(clip.source_duration)?
            .checked_sub(clip.source_span(handles.before_cut)?)?,
        incoming_source_start,
        duration: transition.duration,
        outgoing_speed: clip.speed,
        incoming_speed: next.speed,
        outgoing_postroll: handles.outgoing_postroll,
        incoming_hold,
        outgoing_hold: RationalTime::ZERO,
        // Through a dissolve each side's correction holds where it is at
        // the cut, as keyframed Motion does.
        outgoing_transform: stabilised(
            project,
            clip,
            project.evaluate_clip_transform(clip, normal_end.checked_sub(clip.timeline_start)?),
            clip.source_start
                .checked_add(clip.source_span(normal_end.checked_sub(clip.timeline_start)?)?)?,
        ),
        incoming_transform: stabilised(
            project,
            next,
            project.evaluate_clip_transform(
                next,
                normal_end
                    .checked_sub(next.timeline_start)
                    .unwrap_or(RationalTime::ZERO),
            ),
            next.source_start,
        ),
        outgoing_effects: project.clip_effects(clip.id).to_vec(),
        incoming_effects: project.clip_effects(next.id).to_vec(),
    })
}

fn push_clip_segments(
    segments: &mut Vec<SequenceVideoSegment>,
    project: &Project,
    sequence_id: SequenceId,
    clip: &prism_project::Clip,
    timeline_start: RationalTime,
    source_start: RationalTime,
    duration: RationalTime,
) -> Result<(), ExportError> {
    let hold = project.clip_hold(clip.id);
    // A stabilised clip moves on every frame, as a keyframed one does.
    if project.clip_keyframes(clip.id).is_empty() && project.clip_stabilisation(clip).is_none() {
        if push_remapped_segments(segments, project, clip, timeline_start, duration)? {
            return Ok(());
        }
        segments.push(SequenceVideoSegment::Clip {
            clip_id: clip.id,
            media_id: clip.media_id,
            timeline_start,
            source_start: hold.unwrap_or(source_start),
            duration,
            speed: clip.speed,
            transform: clip.transform,
            held: hold.is_some(),
            effects: project.clip_effects(clip.id).to_vec(),
        });
        return Ok(());
    }
    let frame_duration = project
        .sequence_frame_duration(sequence_id)
        .ok_or(ExportError::InvalidVideoSettings)?;
    let mut elapsed = RationalTime::ZERO;
    while elapsed < duration {
        let remaining = duration.checked_sub(elapsed)?;
        let segment_duration = remaining.min(frame_duration);
        let segment_timeline = timeline_start.checked_add(elapsed)?;
        let local_time = segment_timeline.checked_sub(clip.timeline_start)?;
        let piece = remap_piece_at(project, clip, local_time, segment_duration)?;
        let segment_source = match (hold, piece) {
            (Some(frame), _) => frame,
            (None, Some(piece)) => clip.source_start.checked_add(piece.source_offset)?,
            (None, None) => source_start.checked_add(clip.source_span(elapsed)?)?,
        };
        segments.push(SequenceVideoSegment::Clip {
            clip_id: clip.id,
            media_id: clip.media_id,
            timeline_start: segment_timeline,
            source_start: segment_source,
            duration: segment_duration,
            speed: piece.map_or(clip.speed, |piece| piece.speed),
            transform: stabilised(
                project,
                clip,
                project.evaluate_clip_transform(clip, local_time),
                segment_source,
            ),
            held: hold.is_some() || piece.is_some_and(|piece| piece.held),
            effects: project.evaluate_clip_effects(clip, local_time),
        });
        elapsed = elapsed.checked_add(segment_duration)?;
    }
    Ok(())
}

/// `transform` with `clip`'s Stabilise correction for `source_time` on top,
/// on the canvas of the sequence holding it (`docs/QUESTIONS.md`,
/// "Stabilise").
fn stabilised(
    project: &Project,
    clip: &prism_project::Clip,
    transform: prism_project::ClipTransform,
    source_time: RationalTime,
) -> prism_project::ClipTransform {
    if project.clip_stabilise(clip.id).is_none() {
        return transform;
    }
    let canvas = project
        .sequences
        .values()
        .find(|sequence| {
            sequence
                .tracks
                .iter()
                .any(|track| track.clips.iter().any(|other| other.id == clip.id))
        })
        .and_then(|sequence| project.sequence_canvas(sequence.id));
    canvas.map_or(transform, |canvas| {
        project.stabilised_transform(clip, transform, source_time, (canvas.width, canvas.height))
    })
}

fn transition_between(
    sequence: &Sequence,
    outgoing: ClipId,
    incoming: ClipId,
) -> Option<&Transition> {
    sequence.transitions.iter().find(|transition| {
        transition.outgoing_clip == outgoing && transition.incoming_clip == incoming
    })
}

fn push_gap(
    segments: &mut Vec<SequenceVideoSegment>,
    timeline_start: RationalTime,
    duration: RationalTime,
) -> Result<(), ExportError> {
    if !duration.is_positive() {
        return Err(ExportError::InvalidTrackLayout);
    }
    segments.push(SequenceVideoSegment::Gap {
        timeline_start,
        duration,
    });
    Ok(())
}

impl BasicMp4Exporter {
    /// Renders all active sequence tracks with composition, dissolves and audio mixing.
    ///
    /// # Errors
    ///
    /// Returns [`ExportError`] for invalid plans/settings/handles, tool failure,
    /// cancellation, output validation, or atomic finalization failure.
    pub fn export_sequence(
        &self,
        project: &Project,
        sequence_id: SequenceId,
        request: &SequenceMp4ExportRequest,
    ) -> Result<ExportReport, ExportError> {
        self.export_sequence_with_control(project, sequence_id, request, None, |_| {})
    }

    /// Complete sequence export with captions and loudness options (see
    /// [`super::SequenceExportOptions`]).
    ///
    /// # Errors
    ///
    /// Returns the same errors as [`Self::export_sequence`], plus
    /// [`ExportError::SidecarExists`] before any work when a caption file
    /// (or the loudness report) would replace a file,
    /// [`ExportError::UnknownCaptionTrack`] when the chosen caption tracks
    /// name one the sequence does not have, and
    /// [`ExportError::InvalidLoudnessTarget`].
    pub fn export_sequence_with_options<F>(
        &self,
        project: &Project,
        sequence_id: SequenceId,
        request: &SequenceMp4ExportRequest,
        options: &super::SequenceExportOptions,
        cancellation: Option<&ExportCancellation>,
        progress: F,
    ) -> Result<super::SequenceExport, ExportError>
    where
        F: Fn(u8),
    {
        let captions = &options.captions;
        if options.loudness.is_some_and(|target| !target.is_valid()) {
            return Err(ExportError::InvalidLoudnessTarget);
        }
        progress(0);
        // Interpret Footage (#652) before any picture is read.
        super::deinterlace::apply_interpretations(project);
        check_outputs(project, sequence_id, request, options)?;
        let format = options.format;
        super::alpha_export::check(format, options.alpha)?;
        let chosen = self.format_encoder(options)?;
        if cancellation.is_some_and(ExportCancellation::is_cancelled) {
            return Err(ExportError::Cancelled);
        }
        // Sources read at an assumed frame rate play as speed (#668).
        let conformed = super::frame_rates::conform(project)?;
        let project = conformed.as_ref().unwrap_or(project);
        let analysed = self.with_stabilise_analyses(project, cancellation)?;
        let project = analysed.as_ref().unwrap_or(project);
        let nests = super::nest_export::NestRenders::render(
            self,
            project,
            sequence_id,
            request.frame_rate,
            cancellation,
        )?;
        let project = nests.project().unwrap_or(project);
        let mut plan = plan_sequence_export(project, sequence_id)?;
        if format.is_audio_only() {
            return self.export_sequence_audio(
                project,
                sequence_id,
                (request, options),
                plan.duration,
                cancellation,
                progress,
            );
        }
        self.prepare_picture(project, sequence_id, (request, captions), &mut plan)?;
        let encoder = chosen.map_or_else(|| self.h264().map(VideoEncoder::H264), Ok)?;
        progress(10);
        let temporary = temporary_output_path(&request.output)?;
        let guard = TemporaryExport::new(temporary);
        let mix_audio = MixAudioFile::render(
            (&self.ffmpeg, &self.ffprobe),
            project,
            sequence_id,
            plan.duration,
            guard.path(),
            cancellation,
        )?;
        let loudness = match (options.loudness, &mix_audio) {
            (Some(target), Some(mix)) => Some(mix.normalise(target, options.limiter)?),
            _ => None,
        };
        let audio = mix_audio.as_ref().map(MixAudioFile::path);
        let picture = self.encode_picture(
            project,
            (&plan, request, options),
            (guard.path(), audio),
            encoder,
            cancellation,
            &progress,
        )?;
        // Caption tracks, then stems after the mix (#676), in the file.
        let embedded_stems = self.embed_tracks(
            (project, sequence_id, plan.duration),
            (guard.path(), &request.output),
            (options, format, request.audio_bitrate_kbps),
            mix_audio.is_some(),
            cancellation,
        )?;
        progress(90);
        let report = if mix_audio.is_none() {
            validate_temporary_output(&self.ffprobe, guard.path(), &request.output)?
        } else {
            validate_temporary_output_with_audio(&self.ffprobe, guard.path(), &request.output)?
        };
        guard.finalize(&request.output)?;
        if captions.sidecar {
            super::captions::write_sidecar(project, sequence_id, &request.output, captions)?;
        }
        let loudness_report =
            super::loudness_export::write_report(options, loudness, &request.output)?;
        drop(mix_audio);
        // Stems carried in the file are not written beside it.
        let beside = (!options.stems_in_file).then_some(options.stems);
        let stems = super::stems::write(
            (&self.ffmpeg, &self.ffprobe),
            project,
            (sequence_id, plan.duration),
            (&request.output, beside.unwrap_or_default()),
            cancellation,
        )?;
        progress(100);
        Ok(super::SequenceExport {
            report,
            loudness,
            loudness_report,
            picture,
            stems,
            embedded_stems,
        })
    }
}

/// Refuses, before any work, a request that is invalid or would replace a
/// file: the output, a caption file, the loudness report or a stem.
fn check_outputs(
    project: &Project,
    sequence_id: SequenceId,
    request: &SequenceMp4ExportRequest,
    options: &super::SequenceExportOptions,
) -> Result<(), ExportError> {
    validate_sequence_request(request)?;
    validate_output_path(&request.output)?;
    super::captions::check_sidecar(&options.captions, project, sequence_id, &request.output)?;
    super::loudness_export::check_report(options, &request.output)?;
    super::stems::check(
        project,
        sequence_id,
        &request.output,
        (options.stems, options.stems_in_file, options.format),
    )
}

impl BasicMp4Exporter {
    /// Adds the caption tracks `options` embeds to the finished `video`,
    /// then the stems as audio streams after the mix when `options` asks
    /// for them in the file (#676); returns the stems' names.
    fn embed_tracks(
        &self,
        (project, sequence_id, duration): (&Project, SequenceId, RationalTime),
        (video, output): (&Path, &Path),
        (options, format, kbps): (&super::SequenceExportOptions, ExportFormat, u32),
        has_mix: bool,
        cancellation: Option<&ExportCancellation>,
    ) -> Result<Vec<String>, ExportError> {
        if options.captions.embed {
            super::embedded_captions::embed(
                &self.ffmpeg,
                (project, sequence_id),
                &options.captions,
                format,
                video,
            )?;
        }
        if !options.stems_in_file {
            return Ok(Vec::new());
        }
        super::stems::embed(
            (&self.ffmpeg, &self.ffprobe),
            project,
            (sequence_id, duration),
            (video, output, options.stems, usize::from(has_mix)),
            (format, kbps),
            cancellation,
        )
    }

    /// Composites and encodes the picture: on the GPU when asked and the
    /// GPU path draws the plan, otherwise with `FFmpeg`'s filter graph.
    fn encode_picture(
        &self,
        project: &Project,
        (plan, request, options): (
            &SequenceExportPlan,
            &SequenceMp4ExportRequest,
            &super::SequenceExportOptions,
        ),
        (output, audio): (&Path, Option<&Path>),
        encoder: VideoEncoder,
        cancellation: Option<&ExportCancellation>,
        progress: &dyn Fn(u8),
    ) -> Result<super::PictureRenderer, ExportError> {
        let format = options.format;
        // Without a GPU adapter the standard export is faster than
        // compositing every frame on the CPU (#554).
        let mut gpu = None;
        let declined = options
            .render_on_gpu
            .then(|| {
                // Transparency is composited by FFmpeg (#648).
                let alpha = options.alpha.then_some(super::alpha_export::GPU_DECLINED);
                alpha
                    .or_else(|| super::gpu_export::unsupported(plan))
                    .or_else(|| match prism_gpu::GpuRenderer::new() {
                        Ok(renderer) => {
                            gpu = Some(renderer);
                            None
                        }
                        Err(_) => Some(super::gpu_export::NO_GPU),
                    })
            })
            .flatten();
        if let Some(gpu) = gpu {
            let job = super::gpu_export_run::Job {
                ffmpeg: &self.ffmpeg,
                request,
                audio,
                output_arguments: output_arguments(request, audio.is_some(), (format, encoder)),
                output,
                cancellation,
            };
            super::deinterlace::learn_field_orders(&self.ffprobe, project);
            let pieces = super::gpu_export::pieces(project, plan, request)?;
            return super::gpu_export_run::run(
                &job,
                plan,
                (pieces, prism_gpu::FrameRenderer::on(gpu)),
                progress,
            );
        }
        self.encode_with_graph(
            project,
            (plan, request),
            (output, audio),
            (format, encoder, options.alpha),
            cancellation,
        )?;
        Ok(declined.map_or(super::PictureRenderer::Ffmpeg, |why| {
            super::PictureRenderer::FfmpegInstead(why.to_owned())
        }))
    }

    /// Composites and encodes the picture with `FFmpeg`'s filter graph.
    fn encode_with_graph(
        &self,
        project: &Project,
        (plan, request): (&SequenceExportPlan, &SequenceMp4ExportRequest),
        (output, audio): (&Path, Option<&Path>),
        (format, encoder, alpha): (ExportFormat, VideoEncoder, bool),
        cancellation: Option<&ExportCancellation>,
    ) -> Result<(), ExportError> {
        let title_layers =
            TitleLayerFiles::render(&self.ffmpeg, plan, request, output, cancellation)?;
        let mut arguments = build_arguments(
            project,
            plan,
            request,
            output,
            title_layers.layers(),
            audio,
            (format, encoder),
        )?;
        super::deinterlace::deinterlace_arguments(Some(&self.ffprobe), &mut arguments);
        if alpha {
            super::alpha_export::make_transparent(&mut arguments);
        }
        let mut command = Command::new(&self.ffmpeg);
        command.args(arguments);
        let result = run_encoder(command, cancellation)?;
        if !result.status.success() {
            return Err(ExportError::Encoder {
                status: result.status.code().unwrap_or(-1),
                stderr: String::from_utf8_lossy(&result.stderr).into_owned(),
            });
        }
        Ok(())
    }
}

/// The encoder, audio and container arguments the export graph's output
/// takes, for the GPU path's encoder.
fn output_arguments(
    request: &SequenceMp4ExportRequest,
    audio: bool,
    (format, encoder): (ExportFormat, VideoEncoder),
) -> Vec<OsString> {
    let mut arguments: Vec<OsString> = encoder
        .arguments(request.video_bitrate_kbps)
        .into_iter()
        .map(OsString::from)
        .collect();
    if audio {
        arguments.extend(
            format
                .audio_arguments(request.audio_bitrate_kbps)
                .into_iter()
                .map(OsString::from),
        );
    }
    arguments.extend(format.container_arguments().into_iter().map(OsString::from));
    arguments
}

impl BasicMp4Exporter {
    /// `project` with an analysis of every stabilised source that has
    /// none, made here, so a clip stabilised by a script exports at once
    /// (`docs/QUESTIONS.md`, "Stabilise"); `None` when none was missing.
    fn with_stabilise_analyses(
        &self,
        project: &Project,
        cancellation: Option<&ExportCancellation>,
    ) -> Result<Option<Project>, ExportError> {
        super::stabilise_analysis::with_missing_analyses(
            (&self.ffmpeg, &self.ffprobe),
            project,
            cancellation,
        )
    }

    /// Writes the sequence frame at `time` as a PNG at the canvas size,
    /// composited exactly as a video export renders it: every visible track,
    /// transforms, keyframes, dissolves and titles. An existing file is
    /// never replaced.
    ///
    /// # Errors
    ///
    /// Returns an error when the time is outside the sequence, the plan is
    /// invalid, the output exists, or `FFmpeg` fails.
    pub fn export_sequence_frame(
        &self,
        project: &Project,
        sequence_id: SequenceId,
        time: RationalTime,
        frame_rate: RationalTime,
        output: &Path,
    ) -> Result<(), ExportError> {
        validate_output_path(output)?;
        super::deinterlace::apply_interpretations(project);
        let conformed = super::frame_rates::conform(project)?;
        let project = conformed.as_ref().unwrap_or(project);
        let analysed = self.with_stabilise_analyses(project, None)?;
        let project = analysed.as_ref().unwrap_or(project);
        let mut plan = plan_sequence_export(project, sequence_id)?;
        if time.is_negative() || time >= plan.duration {
            return Err(ExportError::InvalidVideoSettings);
        }
        let request = SequenceMp4ExportRequest {
            width: plan.canvas.width,
            height: plan.canvas.height,
            frame_rate,
            video_bitrate_kbps: 1_000,
            audio_bitrate_kbps: 128,
            output: output.to_path_buf(),
        };
        validate_sequence_request(&request)?;
        validate_lut_sources(&plan)?;
        resolve_outgoing_holds(self, project, &mut plan)?;
        let temporary = temporary_output_path(output)?;
        let guard = TemporaryExport::new(temporary);
        let title_layers =
            TitleLayerFiles::render(&self.ffmpeg, &plan, &request, guard.path(), None)?;
        let mut arguments = build_arguments(
            project,
            &plan,
            &request,
            guard.path(),
            title_layers.layers(),
            None,
            (ExportFormat::H264Mp4, VideoEncoder::H264(self.h264()?)),
        )?;
        super::deinterlace::deinterlace_arguments(Some(&self.ffprobe), &mut arguments);
        // Keep the inputs and the composited picture; replace the video
        // encoder with one PNG frame at `time`.
        let picture = arguments
            .iter()
            .position(|argument| argument == "[outv]")
            .ok_or(ExportError::InvalidTrackLayout)?;
        arguments.truncate(picture + 1);
        arguments.extend([
            OsString::from("-ss"),
            OsString::from(format_timestamp(time)?),
        ]);
        self.write_png(arguments, guard, output)
    }

    /// Writes the first video stream at a source timestamp to an original-size PNG.
    ///
    /// # Errors
    ///
    /// Returns an error if the source or timestamp is invalid, the output
    /// already exists, or the decoder cannot produce a frame.
    pub fn export_source_frame(
        &self,
        source: &Path,
        time: RationalTime,
        output: &Path,
    ) -> Result<(), ExportError> {
        validate_output_path(output)?;
        if !source.is_file() {
            return Err(ExportError::InvalidSource(source.to_path_buf()));
        }
        if time.is_negative() {
            return Err(ExportError::InvalidVideoSettings);
        }
        let guard = TemporaryExport::new(temporary_output_path(output)?);
        let arguments = vec![
            OsString::from("-v"),
            OsString::from("error"),
            OsString::from("-ss"),
            OsString::from(format_timestamp(time)?),
            OsString::from("-i"),
            source.as_os_str().to_owned(),
            OsString::from("-map"),
            OsString::from("0:V:0"),
        ];
        self.write_png(arguments, guard, output)
    }

    fn write_png(
        &self,
        mut arguments: Vec<OsString>,
        guard: TemporaryExport,
        output: &Path,
    ) -> Result<(), ExportError> {
        arguments.extend([
            OsString::from("-frames:v"),
            OsString::from("1"),
            OsString::from("-c:v"),
            OsString::from("png"),
            OsString::from("-f"),
            OsString::from("image2"),
            OsString::from("-update"),
            OsString::from("1"),
            OsString::from("-y"),
            guard.path().as_os_str().to_owned(),
        ]);
        let mut command = Command::new(&self.ffmpeg);
        command.args(arguments);
        let result = run_encoder(command, None)?;
        if !result.status.success() || !guard.path().is_file() {
            return Err(ExportError::Encoder {
                status: result.status.code().unwrap_or(-1),
                stderr: String::from_utf8_lossy(&result.stderr).into_owned(),
            });
        }
        guard.finalize(output)?;
        Ok(())
    }
}

impl BasicMp4Exporter {
    /// Readies `plan` for a picture: the request matches the canvas, LUT
    /// files exist, dissolve holds are resolved and burned-in captions are
    /// laid out.
    fn prepare_picture(
        &self,
        project: &Project,
        sequence_id: SequenceId,
        (request, captions): (&SequenceMp4ExportRequest, &super::CaptionExport),
        plan: &mut SequenceExportPlan,
    ) -> Result<(), ExportError> {
        if request.width != plan.canvas.width || request.height != plan.canvas.height {
            return Err(ExportError::SequenceCanvasMismatch {
                canvas_width: plan.canvas.width,
                canvas_height: plan.canvas.height,
                requested_width: request.width,
                requested_height: request.height,
            });
        }
        validate_lut_sources(plan)?;
        resolve_outgoing_holds(self, project, plan)?;
        if captions.burn_in {
            let height =
                usize::try_from(request.height).map_err(|_| ExportError::InvalidVideoSettings)?;
            plan.captions =
                super::captions::caption_overlays(project, sequence_id, height, captions.style);
        }
        Ok(())
    }

    /// Checks `options.format` can be written before any work: captions in
    /// the picture need a picture, and its encoders must be offered. Returns
    /// the video encoder, or None for H.264 (detected as before, when the
    /// encode starts) and audio-only formats.
    fn format_encoder(
        &self,
        options: &super::SequenceExportOptions,
    ) -> Result<Option<VideoEncoder>, ExportError> {
        let format = options.format;
        if format.is_audio_only() && (options.captions.burn_in || options.captions.embed) {
            return Err(ExportError::CaptionsNeedPicture);
        }
        if format == ExportFormat::H264Mp4 {
            return Ok(None);
        }
        let listing = prism_media::ffmpeg_encoder_listing(&self.ffmpeg)?;
        format.encoders(&listing, || Err(ExportError::InvalidVideoSettings))
    }
}

fn validate_sequence_request(request: &SequenceMp4ExportRequest) -> Result<(), ExportError> {
    if request.width == 0
        || request.height == 0
        || !request.frame_rate.is_positive()
        || request.video_bitrate_kbps == 0
        || request.audio_bitrate_kbps == 0
        || u64::from(request.width)
            .checked_mul(u64::from(request.height))
            .is_none_or(|pixels| pixels > 134_217_728)
    {
        return Err(ExportError::InvalidVideoSettings);
    }
    Ok(())
}

/// Sets each dissolve's outgoing hold: the part of the window after the end
/// of the outgoing source, shown as its last frame.
fn resolve_outgoing_holds(
    exporter: &BasicMp4Exporter,
    project: &Project,
    plan: &mut SequenceExportPlan,
) -> Result<(), ExportError> {
    for track in &mut plan.video_tracks {
        for segment in &mut track.segments {
            let SequenceVideoSegment::Dissolve {
                outgoing_clip,
                outgoing_media,
                outgoing_source_start,
                duration,
                outgoing_speed,
                outgoing_hold,
                ..
            } = segment
            else {
                continue;
            };
            let source = project
                .media
                .get(outgoing_media)
                .ok_or(ExportError::MissingMedia)?;
            let path = PathBuf::from(&source.source_path);
            if prism_media::is_still_image(&path) {
                continue;
            }
            let available = prism_media::FfprobeInspector::new(&exporter.ffprobe)
                .inspect(&path)?
                .duration
                .ok_or(ExportError::SourceHandleUnavailable(*outgoing_clip))?;
            let speed = *outgoing_speed;
            let end =
                outgoing_source_start.checked_add(super::retime::source_span(*duration, speed)?)?;
            if end > available {
                let mut hold = super::retime::timeline_span(end.checked_sub(available)?, speed)?;
                if hold >= *duration {
                    // Nothing left after the cut (a dissolve that starts at
                    // the cut from an untrimmed clip): read the last tenth of a
                    // second and hold its final frame for the rest.
                    let tail = RationalTime::new(1, 10)?.min(available);
                    if !tail.is_positive() {
                        return Err(ExportError::SourceHandleUnavailable(*outgoing_clip));
                    }
                    *outgoing_source_start = available.checked_sub(tail)?;
                    hold = duration
                        .checked_sub(super::retime::timeline_span(tail, speed)?)?
                        .max(RationalTime::ZERO);
                }
                *outgoing_hold = hold;
            }
        }
    }
    Ok(())
}

/// A drawn title or caption: a still picture, or for an animated title a
/// clip whose first frame shows at `starts`.
pub(super) struct TitleLayer {
    path: PathBuf,
    starts: Option<RationalTime>,
}

struct TitleLayerFiles {
    layers: Vec<TitleLayer>,
}

impl TitleLayerFiles {
    fn render(
        ffmpeg: &Path,
        plan: &SequenceExportPlan,
        request: &SequenceMp4ExportRequest,
        temporary_output: &Path,
        cancellation: Option<&ExportCancellation>,
    ) -> Result<Self, ExportError> {
        let width =
            usize::try_from(request.width).map_err(|_| ExportError::InvalidVideoSettings)?;
        let height =
            usize::try_from(request.height).map_err(|_| ExportError::InvalidVideoSettings)?;
        // Built up as it goes, so files already written are removed if a
        // later one fails.
        let mut files = Self {
            layers: Vec::with_capacity(plan.titles.len() + plan.captions.len()),
        };
        for (index, title) in plan.titles.iter().enumerate() {
            if cancellation.is_some_and(ExportCancellation::is_cancelled) {
                return Err(ExportError::Cancelled);
            }
            let style = plan
                .title_styles
                .get(&title.id)
                .cloned()
                .unwrap_or_default();
            if style.animation.is_animated() {
                let path = temporary_output.with_extension(format!("title-{index}.mkv"));
                files.layers.push(TitleLayer {
                    path: path.clone(),
                    starts: None,
                });
                let starts = super::title_frames::render_animated_title(
                    ffmpeg,
                    (title, &style),
                    (width, height),
                    request.frame_rate,
                    &path,
                    cancellation,
                )?;
                if let Some(layer) = files.layers.last_mut() {
                    layer.starts = Some(starts);
                }
                continue;
            }
            let path = temporary_output.with_extension(format!("title-{index}.pam"));
            let mut frame = CpuFrame::transparent(width, height)
                .map_err(|_| ExportError::InvalidVideoSettings)?;
            render_styled_titles(&mut frame, &[(title, style)], title.start)?;
            files.layers.push(TitleLayer {
                path: path.clone(),
                starts: None,
            });
            write_pam(&path, &frame)?;
        }
        for (index, (caption, style)) in plan.captions.iter().enumerate() {
            if cancellation.is_some_and(ExportCancellation::is_cancelled) {
                return Err(ExportError::Cancelled);
            }
            let path = temporary_output.with_extension(format!("caption-{index}.pam"));
            let mut frame = CpuFrame::transparent(width, height)
                .map_err(|_| ExportError::InvalidVideoSettings)?;
            render_styled_titles(&mut frame, &[(caption, style.clone())], caption.start)?;
            files.layers.push(TitleLayer {
                path: path.clone(),
                starts: None,
            });
            write_pam(&path, &frame)?;
        }
        Ok(files)
    }

    fn layers(&self) -> &[TitleLayer] {
        &self.layers
    }
}

impl Drop for TitleLayerFiles {
    fn drop(&mut self) {
        for layer in &self.layers {
            let _ = std::fs::remove_file(&layer.path);
        }
    }
}

#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
fn write_pam(path: &Path, frame: &CpuFrame) -> Result<(), ExportError> {
    let file = File::create(path)?;
    let mut writer = BufWriter::new(file);
    write!(
        writer,
        "P7\nWIDTH {}\nHEIGHT {}\nDEPTH 4\nMAXVAL 255\nTUPLTYPE RGB_ALPHA\nENDHDR\n",
        frame.width, frame.height
    )?;
    for pixel in &frame.pixels {
        for channel in [pixel.red, pixel.green, pixel.blue, pixel.alpha] {
            let value = (channel.clamp(0.0, 1.0) * 255.0).round() as u8;
            writer.write_all(&[value])?;
        }
    }
    writer.flush()?;
    Ok(())
}

#[allow(clippy::too_many_lines)]
fn build_arguments(
    project: &Project,
    plan: &SequenceExportPlan,
    request: &SequenceMp4ExportRequest,
    output: &std::path::Path,
    title_layers: &[TitleLayer],
    mix_audio: Option<&Path>,
    (format, encoder): (ExportFormat, VideoEncoder),
) -> Result<Vec<OsString>, ExportError> {
    let mut arguments = vec![OsString::from("-v"), OsString::from("error")];
    if super::adjustment_export::has_per_frame_branches(plan) {
        arguments.extend([
            OsString::from("-filter_complex_threads"),
            OsString::from("1"),
        ]);
    }
    let mut next_input = 0_usize;
    let mut video_inputs = Vec::new();
    for track in &plan.video_tracks {
        let mut track_inputs = Vec::new();
        for segment in &track.segments {
            match segment {
                SequenceVideoSegment::Gap { .. } => track_inputs.push(Vec::new()),
                SequenceVideoSegment::Clip {
                    clip_id,
                    media_id,
                    source_start,
                    duration,
                    speed,
                    held,
                    ..
                } => {
                    // A held frame needs only the media at the held time.
                    let read = if *held {
                        RationalTime::from_integer(1)
                    } else {
                        super::retime::source_span(*duration, *speed)?
                            .checked_add(RationalTime::from_integer(1))?
                    };
                    let preroll = clip_retimed(
                        project,
                        request,
                        *clip_id,
                        (*speed, *held),
                        *source_start,
                        *duration,
                    )?
                    .preroll;
                    append_media_input(
                        &mut arguments,
                        project,
                        *media_id,
                        source_start.checked_sub(preroll)?,
                        read.checked_add(preroll)?,
                    )?;
                    track_inputs.push(vec![next_input]);
                    next_input = next_input.saturating_add(1);
                }
                SequenceVideoSegment::Dissolve {
                    outgoing_clip,
                    incoming_clip,
                    outgoing_media,
                    incoming_media,
                    outgoing_source_start,
                    incoming_source_start,
                    duration,
                    outgoing_speed,
                    incoming_speed,
                    incoming_hold,
                    outgoing_hold,
                    ..
                } => {
                    // Read only the media that exists; holds pad the rest.
                    for (clip, media, start, speed, hold) in [
                        (
                            *outgoing_clip,
                            *outgoing_media,
                            *outgoing_source_start,
                            *outgoing_speed,
                            *outgoing_hold,
                        ),
                        (
                            *incoming_clip,
                            *incoming_media,
                            *incoming_source_start,
                            *incoming_speed,
                            *incoming_hold,
                        ),
                    ] {
                        let played = duration.checked_sub(hold)?;
                        let retimed =
                            clip_retimed(project, request, clip, (speed, false), start, played)?;
                        append_media_input(
                            &mut arguments,
                            project,
                            media,
                            start.checked_sub(retimed.preroll)?,
                            super::retime::source_span(played, speed)?
                                .checked_add(retimed.preroll)?
                                .checked_add(retimed.tail)?,
                        )?;
                    }
                    let outgoing_input = next_input;
                    next_input = next_input.saturating_add(1);
                    track_inputs.push(vec![outgoing_input, next_input]);
                    next_input = next_input.saturating_add(1);
                }
            }
        }
        video_inputs.push(track_inputs);
    }
    let mut title_inputs = Vec::with_capacity(title_layers.len());
    for layer in title_layers {
        if layer.starts.is_none() {
            arguments.extend([
                OsString::from("-loop"),
                OsString::from("1"),
                OsString::from("-framerate"),
                OsString::from(rate(request.frame_rate)),
                OsString::from("-t"),
                OsString::from(format_timestamp(plan.duration)?),
            ]);
        }
        arguments.extend([OsString::from("-i"), layer.path.as_os_str().to_owned()]);
        title_inputs.push((next_input, layer.starts));
        next_input = next_input.saturating_add(1);
    }
    let mix_input = mix_audio.map(|path| {
        arguments.extend([
            OsString::from("-f"),
            OsString::from("f32le"),
            OsString::from("-ar"),
            OsString::from(MIX_SAMPLE_RATE.to_string()),
            OsString::from("-ch_layout"),
            OsString::from("stereo"),
            OsString::from("-i"),
            path.as_os_str().to_owned(),
        ]);
        next_input
    });
    let filter = build_filter(project, plan, request, &video_inputs, &title_inputs)?;
    arguments.extend([
        OsString::from("-filter_complex"),
        OsString::from(filter),
        OsString::from("-map"),
        OsString::from("[outv]"),
    ]);
    if let Some(input) = mix_input {
        arguments.extend([
            OsString::from("-map"),
            OsString::from(format!("{input}:a:0")),
        ]);
    }
    arguments.extend([
        OsString::from("-r"),
        OsString::from(rate(request.frame_rate)),
    ]);
    arguments.extend(
        encoder
            .arguments(request.video_bitrate_kbps)
            .into_iter()
            .map(OsString::from),
    );
    if mix_input.is_some() {
        arguments.extend(
            format
                .audio_arguments(request.audio_bitrate_kbps)
                .into_iter()
                .map(OsString::from),
        );
    }
    arguments.extend(format.container_arguments().into_iter().map(OsString::from));
    arguments.extend([OsString::from("-y"), output.as_os_str().to_owned()]);
    Ok(arguments)
}

fn append_media_input(
    arguments: &mut Vec<OsString>,
    project: &Project,
    media_id: MediaAssetId,
    source_start: RationalTime,
    duration: RationalTime,
) -> Result<(), ExportError> {
    let source = project
        .media
        .get(&media_id)
        .ok_or(ExportError::MissingMedia)?;
    let path = PathBuf::from(&source.source_path);
    if !path.is_file() {
        return Err(ExportError::InvalidSource(path));
    }
    arguments.extend(super::inputs::media_input(path, source_start, duration)?);
    Ok(())
}

fn validate_lut_sources(plan: &SequenceExportPlan) -> Result<(), ExportError> {
    let segments = plan.video_tracks.iter().flat_map(|track| &track.segments);
    let effects = segments
        .flat_map(|segment| match segment {
            SequenceVideoSegment::Gap { .. } => [&[] as &[VideoEffect], &[]],
            SequenceVideoSegment::Clip { effects, .. } => [effects.as_slice(), &[]],
            SequenceVideoSegment::Dissolve {
                outgoing_effects,
                incoming_effects,
                ..
            } => [outgoing_effects.as_slice(), incoming_effects.as_slice()],
        })
        .flatten();
    for effect in effects.filter(|effect| effect.enabled) {
        if let prism_project::VideoEffectKind::Lut { lut, .. } = effect.kind
            && let Some(path) = plan.luts.get(&lut)
            && !Path::new(path).is_file()
        {
            return Err(ExportError::InvalidSource(PathBuf::from(path)));
        }
    }
    Ok(())
}

/// The filter that mixes `outgoing` into `incoming` as `kind`, writing
/// `label`. A dissolve fades in the clips' own format. A dip mixes in planar
/// RGB with alpha, so black and white are the RGB colours: in limited-range
/// YUV `xfade` would dip below black and above white, unlike Program
/// preview (`docs/QUESTIONS.md`, "Dip transitions"). A wipe, push or slide
/// also works in planar RGB, whose planes are all full size, so its
/// expression moves every plane alike, as Program preview does
/// (`docs/QUESTIONS.md`, "Wipe, push and slide transitions").
fn xfade_filter(
    (kind, settings): (TransitionKind, prism_project::TransitionSettings),
    outgoing: &str,
    incoming: &str,
    label: &str,
    duration: &str,
) -> String {
    let xfade = prism_render::ffmpeg_xfade_transition(kind, settings);
    if kind == TransitionKind::Dissolve {
        return format!(
            "[{outgoing}][{incoming}]xfade={xfade}:duration={duration}:offset=0,format=rgba[{label}];"
        );
    }
    format!(
        "[{outgoing}]format=gbrap[{label}_dipa];[{incoming}]format=gbrap[{label}_dipb];\
         [{label}_dipa][{label}_dipb]xfade={xfade}:duration={duration}:offset=0,format=rgba[{label}];"
    )
}

/// The scope animated dissolve sides compile with, replaced per run.
const RUN_SCOPE: &str = "fxscope";

/// `effects` (compiled with [`RUN_SCOPE`]) with its link names moved to
/// `scope`, so two runs with equal effects do not share links.
fn scoped(effects: &str, scope: &str) -> String {
    effects.replace(&format!("[{RUN_SCOPE}_"), &format!("[{scope}_"))
}

/// Renders contiguous runs of identical effects on a dissolve side, then
/// puts the processed frames back on the export grid before crossfading.
fn animated_dissolve_side(
    output: &mut String,
    project: &Project,
    clip: &prism_project::Clip,
    request: &SequenceMp4ExportRequest,
    (start, duration): (RationalTime, RationalTime),
    (label, transform): (&str, ClipTransform),
) -> Result<(), ExportError> {
    let frame = RationalTime::new(
        i64::from(request.frame_rate.timescale()),
        u32::try_from(request.frame_rate.value()).map_err(|_| ExportError::InvalidVideoSettings)?,
    )?;
    let frame_rate = rate(request.frame_rate);
    let mut runs: Vec<(i64, i64, String)> = Vec::new();
    let mut elapsed = RationalTime::ZERO;
    let mut index = 0;
    while elapsed < duration {
        let local = start
            .checked_add(elapsed)?
            .checked_sub(clip.timeline_start)?;
        let effects = project.evaluate_clip_effects(clip, local);
        // A placeholder scope, so equal effects compare equal; each run gets
        // its own link names when it is written (see `scoped`).
        let filters = ffmpeg_effect_filters(&effects, 1.0, project.luts(), RUN_SCOPE);
        if let Some((_, end, previous)) = runs.last_mut()
            && *previous == filters
        {
            *end += 1;
        } else {
            runs.push((index, index + 1, filters));
        }
        index += 1;
        elapsed = frame.checked_mul_i64(index)?;
    }
    if runs.len() > 1 {
        let _ = write!(output, "[{label}_raw]split={}", runs.len());
        for run in 0..runs.len() {
            let _ = write!(output, "[{label}_{run}_raw]");
        }
        output.push(';');
    }
    for (run, (from, to, effects)) in runs.iter().enumerate() {
        let input = if runs.len() == 1 {
            format!("{label}_raw")
        } else {
            format!("{label}_{run}_raw")
        };
        let trimmed = format!("{label}_{run}_trim");
        let transformed = format!("{label}_{run}_fx");
        let _ = write!(
            output,
            "[{input}]trim=start_frame={from}:end_frame={to},setpts=PTS-STARTPTS[{trimmed}];"
        );
        let effects = scoped(effects, &format!("{label}_{run}"));
        output.push_str(
            &ffmpeg_clip_transform_filter(
                &trimmed,
                &transformed,
                request.width,
                request.height,
                transform,
                &effects,
            )
            .map_err(|_| ExportError::InvalidVideoSettings)?,
        );
        let _ = write!(
            output,
            ";[{transformed}]setsar=1,format=rgba[{label}_{run}];"
        );
    }
    for run in 0..runs.len() {
        let _ = write!(output, "[{label}_{run}]");
    }
    if runs.len() > 1 {
        let _ = write!(output, "concat=n={}:v=1:a=0,", runs.len());
    }
    let _ = write!(
        output,
        "settb=expr={}/{},setpts=N,fps={frame_rate}[{label}];",
        frame.value(),
        frame.timescale()
    );
    Ok(())
}

#[allow(clippy::too_many_lines)]
fn build_filter(
    project: &Project,
    plan: &SequenceExportPlan,
    request: &SequenceMp4ExportRequest,
    video_inputs: &[Vec<Vec<usize>>],
    title_inputs: &[(usize, Option<RationalTime>)],
) -> Result<String, ExportError> {
    let mut filter = String::new();
    let dimensions = format!("{}:{}", request.width, request.height);
    let color_dimensions = format!("{}x{}", request.width, request.height);
    let frame_rate = rate(request.frame_rate);
    for (track_index, track) in plan.video_tracks.iter().enumerate() {
        for (segment_index, segment) in track.segments.iter().enumerate() {
            let label = format!("v{track_index}_{segment_index}");
            match segment {
                SequenceVideoSegment::Gap { duration, .. } => {
                    let _ = write!(
                        filter,
                        "color=c=black@0.0:s={color_dimensions}:r={frame_rate}:d={},format=rgba[{label}];",
                        format_timestamp(*duration)?
                    );
                }
                SequenceVideoSegment::Clip {
                    clip_id,
                    source_start,
                    duration,
                    speed,
                    transform,
                    held,
                    effects,
                    ..
                } => {
                    let effects = ffmpeg_effect_filters(effects, 1.0, &plan.luts, &label);
                    let input = video_inputs[track_index][segment_index][0];
                    let trim_duration = format_timestamp(*duration)?;
                    let trim = super::trim_to(*duration, request.frame_rate)?;
                    // A held frame: keep the first frame and repeat it for
                    // the whole duration.
                    let pts = if *held {
                        format!(
                            "trim=end_frame=1,setpts=PTS-STARTPTS,tpad=stop_mode=clone:stop_duration={trim_duration}"
                        )
                    } else {
                        String::new()
                    };
                    let head = if *held {
                        format!("{pts},fps={frame_rate}:round=near")
                    } else {
                        clip_retimed(
                            project,
                            request,
                            *clip_id,
                            (*speed, false),
                            *source_start,
                            *duration,
                        )?
                        .filter
                    };
                    if *transform == ClipTransform::default() {
                        let _ = write!(
                            filter,
                            "[{input}:v:0]{head},{trim},setpts=PTS-STARTPTS,scale={dimensions}:force_original_aspect_ratio=decrease{effects},pad={dimensions}:(ow-iw)/2:(oh-ih)/2:color=black,setsar=1,format=rgba[{label}];"
                        );
                        continue;
                    }
                    let _ = write!(
                        filter,
                        "[{input}:v:0]{head},{trim},setpts=PTS-STARTPTS[{label}_raw];"
                    );
                    filter.push_str(
                        &ffmpeg_timed_clip_transform_filter(
                            &format!("{label}_raw"),
                            &format!("{label}_transformed"),
                            request.width,
                            request.height,
                            *transform,
                            &effects,
                            (*duration, request.frame_rate),
                        )
                        .map_err(|_| ExportError::InvalidVideoSettings)?,
                    );
                    let _ = write!(
                        filter,
                        ";[{label}_transformed]setsar=1,format=rgba,setpts=PTS-STARTPTS[{label}];"
                    );
                }
                SequenceVideoSegment::Dissolve {
                    kind,
                    settings,
                    duration,
                    timeline_start,
                    outgoing_clip,
                    incoming_clip,
                    outgoing_source_start,
                    incoming_source_start,
                    outgoing_speed,
                    incoming_speed,
                    outgoing_transform,
                    incoming_transform,
                    incoming_hold,
                    outgoing_hold,
                    outgoing_effects,
                    incoming_effects,
                    ..
                } => {
                    let out_fx = ffmpeg_effect_filters(
                        outgoing_effects,
                        1.0,
                        &plan.luts,
                        &format!("{label}o"),
                    );
                    let in_fx = ffmpeg_effect_filters(
                        incoming_effects,
                        1.0,
                        &plan.luts,
                        &format!("{label}i"),
                    );
                    let outgoing = video_inputs[track_index][segment_index][0];
                    let incoming = video_inputs[track_index][segment_index][1];
                    let side = |clip, speed, start, hold: RationalTime| {
                        clip_retimed(
                            project,
                            request,
                            clip,
                            (speed, false),
                            start,
                            duration.checked_sub(hold)?,
                        )
                        .map(|retimed| retimed.filter)
                    };
                    let out_head = side(
                        *outgoing_clip,
                        *outgoing_speed,
                        *outgoing_source_start,
                        *outgoing_hold,
                    )?;
                    let in_head = side(
                        *incoming_clip,
                        *incoming_speed,
                        *incoming_source_start,
                        *incoming_hold,
                    )?;
                    // Held frames: the outgoing clip's last frame repeats
                    // after its media ends, the incoming clip's first frame
                    // before its media starts.
                    let out_hold = if outgoing_hold.is_positive() {
                        format!(
                            ",tpad=stop_mode=clone:stop_duration={}",
                            format_timestamp(*outgoing_hold)?
                        )
                    } else {
                        String::new()
                    };
                    let in_hold = if incoming_hold.is_positive() {
                        format!(
                            ",tpad=start_mode=clone:start_duration={}",
                            format_timestamp(*incoming_hold)?
                        )
                    } else {
                        String::new()
                    };
                    if project.has_effect_keyframes(*outgoing_clip)
                        || project.has_effect_keyframes(*incoming_clip)
                    {
                        let seq = project
                            .sequences
                            .get(&plan.sequence_id)
                            .ok_or(ExportError::SequenceNotFound)?;
                        let find = |id| {
                            seq.tracks
                                .iter()
                                .flat_map(|track| &track.clips)
                                .find(|clip| clip.id == id)
                                .ok_or(ExportError::InvalidTrackLayout)
                        };
                        let out = format!("{label}_out");
                        let incoming_label = format!("{label}_in");
                        for (input, pts, hold, clip_id, transform, name) in [
                            (
                                outgoing,
                                &out_head,
                                out_hold,
                                *outgoing_clip,
                                *outgoing_transform,
                                &out,
                            ),
                            (
                                incoming,
                                &in_head,
                                in_hold,
                                *incoming_clip,
                                *incoming_transform,
                                &incoming_label,
                            ),
                        ] {
                            let _ = write!(filter, "[{input}:v:0]{pts}{hold}[{name}_raw];");
                            animated_dissolve_side(
                                &mut filter,
                                project,
                                find(clip_id)?,
                                request,
                                (*timeline_start, *duration),
                                (name, transform),
                            )?;
                        }
                        filter.push_str(&xfade_filter(
                            (*kind, *settings),
                            &out,
                            &incoming_label,
                            &label,
                            &format_timestamp(*duration)?,
                        ));
                        continue;
                    }
                    if *outgoing_transform == ClipTransform::default()
                        && *incoming_transform == ClipTransform::default()
                    {
                        let _ = write!(
                            filter,
                            "[{outgoing}:v:0]{out_head}{out_hold},scale={dimensions}:force_original_aspect_ratio=decrease{out_fx},pad={dimensions}:(ow-iw)/2:(oh-ih)/2:color=black,setsar=1[vo{track_index}_{segment_index}];[{incoming}:v:0]{in_head}{in_hold},scale={dimensions}:force_original_aspect_ratio=decrease{in_fx},pad={dimensions}:(ow-iw)/2:(oh-ih)/2:color=black,setsar=1[vi{track_index}_{segment_index}];"
                        );
                        filter.push_str(&xfade_filter(
                            (*kind, *settings),
                            &format!("vo{track_index}_{segment_index}"),
                            &format!("vi{track_index}_{segment_index}"),
                            &label,
                            &format_timestamp(*duration)?,
                        ));
                        continue;
                    }
                    let _ = write!(
                        filter,
                        "[{outgoing}:v:0]{out_head}{out_hold}[vo{track_index}_{segment_index}_raw];[{incoming}:v:0]{in_head}{in_hold}[vi{track_index}_{segment_index}_raw];"
                    );
                    let outgoing_label = format!("vo{track_index}_{segment_index}");
                    let incoming_label = format!("vi{track_index}_{segment_index}");
                    filter.push_str(
                        &ffmpeg_clip_transform_filter(
                            &format!("{outgoing_label}_raw"),
                            &format!("{outgoing_label}_transformed"),
                            request.width,
                            request.height,
                            *outgoing_transform,
                            &out_fx,
                        )
                        .map_err(|_| ExportError::InvalidVideoSettings)?,
                    );
                    let _ = write!(
                        filter,
                        ";[{outgoing_label}_transformed]setsar=1,format=rgba,setpts=PTS-STARTPTS[{outgoing_label}];"
                    );
                    filter.push_str(
                        &ffmpeg_clip_transform_filter(
                            &format!("{incoming_label}_raw"),
                            &format!("{incoming_label}_transformed"),
                            request.width,
                            request.height,
                            *incoming_transform,
                            &in_fx,
                        )
                        .map_err(|_| ExportError::InvalidVideoSettings)?,
                    );
                    let _ = write!(
                        filter,
                        ";[{incoming_label}_transformed]setsar=1,format=rgba,setpts=PTS-STARTPTS[{incoming_label}];"
                    );
                    filter.push_str(&xfade_filter(
                        (*kind, *settings),
                        &outgoing_label,
                        &incoming_label,
                        &label,
                        &format_timestamp(*duration)?,
                    ));
                }
            }
        }
        let frame = RationalTime::new(
            i64::from(request.frame_rate.timescale()),
            u32::try_from(request.frame_rate.value())
                .map_err(|_| ExportError::InvalidVideoSettings)?,
        )?;
        for segment_index in 0..track.segments.len() {
            let duration = match track.segments[segment_index] {
                // A clip shorter than a frame keeps one frame (`trim_to`).
                // Its silence lasts that frame too: `concat` cannot tell
                // how long a lone frame lasts, so it would end the piece
                // with the silence, part way into the frame, and the next
                // piece would start a frame early (#550).
                SequenceVideoSegment::Clip { duration, .. } => duration.max(frame),
                SequenceVideoSegment::Gap { duration, .. }
                | SequenceVideoSegment::Dissolve { duration, .. } => duration,
            };
            let _ = write!(
                filter,
                "anullsrc=r=48000:cl=stereo:d={}[vd{track_index}_{segment_index}];",
                format_timestamp(duration)?
            );
        }
        for segment_index in 0..track.segments.len() {
            let _ = write!(
                filter,
                "[v{track_index}_{segment_index}][vd{track_index}_{segment_index}]"
            );
        }
        // Each segment's length is written in decimal seconds, so the
        // joined frames drift a little early, one piece at a time (a
        // keyframed clip is one piece per frame). Snap them back onto the
        // frame grid, or the last frame falls before the base picture's and
        // is lost (issue #522).
        let _ = write!(
            filter,
            "concat=n={}:v=1:a=1[vt{track_index}_raw][vda{track_index}];[vda{track_index}]anullsink;[vt{track_index}_raw]setpts=PTS-STARTPTS,fps={frame_rate}:round=near,trim=duration={}[vt{track_index}];",
            track.segments.len(),
            format_timestamp(plan.duration)?
        );
    }
    let _ = write!(
        filter,
        "color=c=black:s={color_dimensions}:r={frame_rate}:d={}[base];",
        format_timestamp(plan.duration)?
    );
    let mut composed = "base".to_owned();
    for (track_index, track) in plan.video_tracks.iter().enumerate() {
        let next = format!("comp{track_index}");
        write_track_composite(
            &mut filter,
            &composed,
            track_index,
            &track.blend_windows,
            &next,
        )?;
        composed = super::adjustment_export::write_adjustments(
            &mut filter,
            next,
            track_index,
            &track.adjustments,
            &plan.luts,
        )?;
    }
    // Titles, then captions, each shown only in its own time window.
    let windows = plan
        .titles
        .iter()
        .map(|title| (title.start, title.duration))
        .chain(
            plan.captions
                .iter()
                .map(|(caption, _)| (caption.start, caption.duration)),
        );
    for (title_index, ((window_start, window_duration), &(input, starts))) in
        windows.zip(title_inputs).enumerate()
    {
        let next = format!("title_comp{title_index}");
        let start = format_timestamp(window_start)?;
        let end = format_timestamp(window_start.checked_add(window_duration)?)?;
        // A still picture loops for the whole export; an animated title's
        // clip is moved to its first frame and gone after its last.
        let (timing, ending) = match starts {
            Some(first) => (
                format!(",setpts=PTS-STARTPTS+{}/TB", format_timestamp(first)?),
                "eof_action=pass",
            ),
            None => (String::new(), "shortest=1"),
        };
        let _ = write!(
            filter,
            "[{input}:v:0]format=rgba{timing}[title{title_index}];[{composed}][title{title_index}]overlay={ending}:format=auto:enable='gte(t\\,{start})*lt(t\\,{end})'[{next}];"
        );
        composed = next;
    }
    let _ = write!(filter, "[{composed}]format=yuv420p[outv]");

    Ok(filter)
}

/// How a clip's picture is read and retimed in this export: nearest
/// frames, or blended or drawn along the motion as the clip asks (#565).
/// A held frame is a still, so it is always the nearest.
fn clip_retimed(
    project: &Project,
    request: &SequenceMp4ExportRequest,
    clip_id: ClipId,
    (speed, held): (RationalTime, bool),
    source_start: RationalTime,
    length: RationalTime,
) -> Result<super::retime::Retimed, ExportError> {
    let sampling = if held {
        prism_project::FrameSampling::Nearest
    } else {
        project.clip_frame_sampling(clip_id)
    };
    super::retime::retimed(
        (sampling, speed),
        (request.frame_rate, &rate(request.frame_rate)),
        source_start,
        length,
    )
}

fn rate(frame_rate: RationalTime) -> String {
    format!("{}/{}", frame_rate.value(), frame_rate.timescale())
}

#[cfg(test)]
#[path = "sequence_export_tests.rs"]
mod tests;
