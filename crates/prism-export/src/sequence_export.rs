//! Complete multitrack sequence planning and feature-gated `FFmpeg` execution.

use super::mix_export::MixAudioFile;
use super::{
    BasicMp4Exporter, ExportCancellation, ExportError, ExportPreset, ExportReport,
    SingleAudioTrackExportPlan, TemporaryExport, format_timestamp, plan_single_audio_track,
    run_encoder, temporary_output_path, validate_output_path, validate_temporary_output,
    validate_temporary_output_with_audio,
};
use prism_audio::MIX_SAMPLE_RATE;
use prism_core::{ClipId, MediaAssetId, SequenceId, TrackId};
use prism_project::{
    ClipTransform, Project, Sequence, SequenceCanvas, Title, Track, TrackKind, Transition,
    VideoEffect,
};
use prism_render::{
    CpuFrame, ffmpeg_clip_transform_filter, ffmpeg_effect_filters,
    ffmpeg_timed_clip_transform_filter, render_titles,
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
    /// Linear dissolve rendered from two source ranges and their handles.
    Dissolve {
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
    /// Captions burned in after the titles (empty unless burn-in is chosen).
    pub captions: Vec<prism_project::Caption>,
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
    let mut cursor = RationalTime::ZERO;
    for (index, clip) in track.clips.iter().enumerate() {
        let incoming = index
            .checked_sub(1)
            .and_then(|previous| transition_between(sequence, track.clips[previous].id, clip.id));
        let outgoing = track
            .clips
            .get(index.saturating_add(1))
            .and_then(|next| transition_between(sequence, clip.id, next.id));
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
        segments,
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
        outgoing_transform: project
            .evaluate_clip_transform(clip, normal_end.checked_sub(clip.timeline_start)?),
        incoming_transform: project.evaluate_clip_transform(
            next,
            normal_end
                .checked_sub(next.timeline_start)
                .unwrap_or(RationalTime::ZERO),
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
    if project.clip_keyframes(clip.id).is_empty() {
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
        segments.push(SequenceVideoSegment::Clip {
            clip_id: clip.id,
            media_id: clip.media_id,
            timeline_start: segment_timeline,
            source_start: match hold {
                Some(frame) => frame,
                None => source_start.checked_add(clip.source_span(elapsed)?)?,
            },
            duration: segment_duration,
            speed: clip.speed,
            transform: project.evaluate_clip_transform(clip, local_time),
            held: hold.is_some(),
            effects: project.evaluate_clip_effects(clip, local_time),
        });
        elapsed = elapsed.checked_add(segment_duration)?;
    }
    Ok(())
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

    /// Complete sequence export with cancellation and monotonic stage progress.
    ///
    /// Progress reports planning (0), validated inputs (10), encoded output
    /// (90), and finalized output (100). Encoder-level progress remains a future
    /// refinement; values never move backwards.
    ///
    /// # Errors
    ///
    /// Returns the same errors as [`Self::export_sequence`].
    pub fn export_sequence_with_control<F>(
        &self,
        project: &Project,
        sequence_id: SequenceId,
        request: &SequenceMp4ExportRequest,
        cancellation: Option<&ExportCancellation>,
        progress: F,
    ) -> Result<ExportReport, ExportError>
    where
        F: Fn(u8),
    {
        self.export_sequence_with_captions(
            project,
            sequence_id,
            request,
            super::CaptionExport::default(),
            cancellation,
            progress,
        )
    }

    /// Complete sequence export that also burns in the sequence's captions
    /// and/or writes them beside the video as an `.srt` (see
    /// [`super::sidecar_path`]).
    ///
    /// # Errors
    ///
    /// Returns the same errors as [`Self::export_sequence`], plus
    /// [`ExportError::SidecarExists`] before any work when the sidecar would
    /// replace a file.
    pub fn export_sequence_with_captions<F>(
        &self,
        project: &Project,
        sequence_id: SequenceId,
        request: &SequenceMp4ExportRequest,
        captions: super::CaptionExport,
        cancellation: Option<&ExportCancellation>,
        progress: F,
    ) -> Result<ExportReport, ExportError>
    where
        F: Fn(u8),
    {
        progress(0);
        validate_sequence_request(request)?;
        validate_output_path(&request.output)?;
        super::captions::check_sidecar(captions, &request.output)?;
        if cancellation.is_some_and(ExportCancellation::is_cancelled) {
            return Err(ExportError::Cancelled);
        }
        let mut plan = plan_sequence_export(project, sequence_id)?;
        if request.width != plan.canvas.width || request.height != plan.canvas.height {
            return Err(ExportError::SequenceCanvasMismatch {
                canvas_width: plan.canvas.width,
                canvas_height: plan.canvas.height,
                requested_width: request.width,
                requested_height: request.height,
            });
        }
        validate_lut_sources(&plan)?;
        resolve_outgoing_holds(self, project, &mut plan)?;
        if captions.burn_in {
            plan.captions = project.captions(sequence_id).to_vec();
        }
        progress(10);
        let temporary = temporary_output_path(&request.output)?;
        let guard = TemporaryExport::new(temporary);
        let title_layers =
            TitleLayerFiles::render(&plan, request, guard.path(), cancellation, captions.style)?;
        let mix_audio = MixAudioFile::render(
            (&self.ffmpeg, &self.ffprobe),
            project,
            sequence_id,
            plan.duration,
            guard.path(),
            cancellation,
        )?;
        let arguments = build_arguments(
            project,
            &plan,
            request,
            guard.path(),
            title_layers.paths(),
            mix_audio.as_ref().map(MixAudioFile::path),
            self.h264()?,
        )?;
        let mut command = Command::new(&self.ffmpeg);
        command.args(arguments);
        let output = run_encoder(command, cancellation)?;
        if !output.status.success() {
            return Err(ExportError::Encoder {
                status: output.status.code().unwrap_or(-1),
                stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
            });
        }
        progress(90);
        let report = if mix_audio.is_none() {
            validate_temporary_output(&self.ffprobe, guard.path(), &request.output)?
        } else {
            validate_temporary_output_with_audio(&self.ffprobe, guard.path(), &request.output)?
        };
        guard.finalize(&request.output)?;
        if captions.sidecar {
            super::captions::write_sidecar(project.captions(sequence_id), &request.output)?;
        }
        progress(100);
        Ok(report)
    }
}

impl BasicMp4Exporter {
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
        let title_layers = TitleLayerFiles::render(
            &plan,
            &request,
            guard.path(),
            None,
            super::CaptionStyle::default(),
        )?;
        let mut arguments = build_arguments(
            project,
            &plan,
            &request,
            guard.path(),
            title_layers.paths(),
            None,
            self.h264()?,
        )?;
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

struct TitleLayerFiles {
    paths: Vec<PathBuf>,
}

impl TitleLayerFiles {
    fn render(
        plan: &SequenceExportPlan,
        request: &SequenceMp4ExportRequest,
        temporary_output: &Path,
        cancellation: Option<&ExportCancellation>,
        caption_style: super::CaptionStyle,
    ) -> Result<Self, ExportError> {
        let width =
            usize::try_from(request.width).map_err(|_| ExportError::InvalidVideoSettings)?;
        let height =
            usize::try_from(request.height).map_err(|_| ExportError::InvalidVideoSettings)?;
        let mut paths = Vec::with_capacity(plan.titles.len() + plan.captions.len());
        for (index, title) in plan.titles.iter().enumerate() {
            if cancellation.is_some_and(ExportCancellation::is_cancelled) {
                return Err(ExportError::Cancelled);
            }
            let path = temporary_output.with_extension(format!("title-{index}.pam"));
            let mut frame = CpuFrame::transparent(width, height)
                .map_err(|_| ExportError::InvalidVideoSettings)?;
            render_titles(&mut frame, std::slice::from_ref(title), title.start)?;
            write_pam(&path, &frame)?;
            paths.push(path);
        }
        for (index, caption) in plan.captions.iter().enumerate() {
            if cancellation.is_some_and(ExportCancellation::is_cancelled) {
                return Err(ExportError::Cancelled);
            }
            let path = temporary_output.with_extension(format!("caption-{index}.pam"));
            write_pam(
                &path,
                &super::captions::caption_layer(caption, width, height, caption_style)?,
            )?;
            paths.push(path);
        }
        Ok(Self { paths })
    }

    fn paths(&self) -> &[PathBuf] {
        &self.paths
    }
}

impl Drop for TitleLayerFiles {
    fn drop(&mut self) {
        for path in &self.paths {
            let _ = std::fs::remove_file(path);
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
    title_layers: &[PathBuf],
    mix_audio: Option<&Path>,
    h264: prism_media::H264Encoder,
) -> Result<Vec<OsString>, ExportError> {
    let mut arguments = vec![OsString::from("-v"), OsString::from("error")];
    let mut next_input = 0_usize;
    let mut video_inputs = Vec::new();
    for track in &plan.video_tracks {
        let mut track_inputs = Vec::new();
        for segment in &track.segments {
            match segment {
                SequenceVideoSegment::Gap { .. } => track_inputs.push(Vec::new()),
                SequenceVideoSegment::Clip {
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
                    append_media_input(&mut arguments, project, *media_id, *source_start, read)?;
                    track_inputs.push(vec![next_input]);
                    next_input = next_input.saturating_add(1);
                }
                SequenceVideoSegment::Dissolve {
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
                    append_media_input(
                        &mut arguments,
                        project,
                        *outgoing_media,
                        *outgoing_source_start,
                        super::retime::source_span(
                            duration.checked_sub(*outgoing_hold)?,
                            *outgoing_speed,
                        )?,
                    )?;
                    let outgoing_input = next_input;
                    next_input = next_input.saturating_add(1);
                    append_media_input(
                        &mut arguments,
                        project,
                        *incoming_media,
                        *incoming_source_start,
                        super::retime::source_span(
                            duration.checked_sub(*incoming_hold)?,
                            *incoming_speed,
                        )?,
                    )?;
                    track_inputs.push(vec![outgoing_input, next_input]);
                    next_input = next_input.saturating_add(1);
                }
            }
        }
        video_inputs.push(track_inputs);
    }
    let mut title_inputs = Vec::with_capacity(title_layers.len());
    for path in title_layers {
        arguments.extend([
            OsString::from("-loop"),
            OsString::from("1"),
            OsString::from("-framerate"),
            OsString::from(rate(request.frame_rate)),
            OsString::from("-t"),
            OsString::from(format_timestamp(plan.duration)?),
            OsString::from("-i"),
            path.as_os_str().to_owned(),
        ]);
        title_inputs.push(next_input);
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
        h264.bitrate_arguments(request.video_bitrate_kbps)
            .into_iter()
            .map(OsString::from),
    );
    if mix_input.is_some() {
        arguments.extend([
            OsString::from("-c:a"),
            OsString::from("aac"),
            OsString::from("-b:a"),
            OsString::from(format!("{}k", request.audio_bitrate_kbps)),
        ]);
    }
    arguments.extend([
        OsString::from("-movflags"),
        OsString::from("+faststart"),
        OsString::from("-f"),
        OsString::from("mp4"),
        OsString::from("-y"),
        output.as_os_str().to_owned(),
    ]);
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
        if let prism_project::VideoEffectKind::Lut { lut } = effect.kind
            && let Some(path) = plan.luts.get(&lut)
            && !Path::new(path).is_file()
        {
            return Err(ExportError::InvalidSource(PathBuf::from(path)));
        }
    }
    Ok(())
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
        let filters = ffmpeg_effect_filters(&effects, 1.0, project.luts());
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
        output.push_str(
            &ffmpeg_clip_transform_filter(
                &trimmed,
                &transformed,
                request.width,
                request.height,
                transform,
                effects,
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
    title_inputs: &[usize],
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
                    duration,
                    speed,
                    transform,
                    held,
                    effects,
                    ..
                } => {
                    let effects = ffmpeg_effect_filters(effects, 1.0, &plan.luts);
                    let input = video_inputs[track_index][segment_index][0];
                    let trim_duration = format_timestamp(*duration)?;
                    // A held frame: keep the first frame and repeat it for
                    // the whole duration.
                    let pts = if *held {
                        format!(
                            "trim=end_frame=1,setpts=PTS-STARTPTS,tpad=stop_mode=clone:stop_duration={trim_duration}"
                        )
                    } else {
                        super::retime::reset_pts(*speed)
                    };
                    if *transform == ClipTransform::default() {
                        let _ = write!(
                            filter,
                            "[{input}:v:0]{pts},fps={frame_rate}:round=near,trim=duration={trim_duration},setpts=PTS-STARTPTS,scale={dimensions}:force_original_aspect_ratio=decrease{effects},pad={dimensions}:(ow-iw)/2:(oh-ih)/2:color=black,setsar=1,format=rgba[{label}];"
                        );
                        continue;
                    }
                    let _ = write!(
                        filter,
                        "[{input}:v:0]{pts},fps={frame_rate}:round=near,trim=duration={trim_duration},setpts=PTS-STARTPTS[{label}_raw];"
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
                    duration,
                    timeline_start,
                    outgoing_clip,
                    incoming_clip,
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
                    let out_fx = ffmpeg_effect_filters(outgoing_effects, 1.0, &plan.luts);
                    let in_fx = ffmpeg_effect_filters(incoming_effects, 1.0, &plan.luts);
                    let outgoing = video_inputs[track_index][segment_index][0];
                    let incoming = video_inputs[track_index][segment_index][1];
                    let out_pts = super::retime::reset_pts(*outgoing_speed);
                    let in_pts = super::retime::reset_pts(*incoming_speed);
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
                                out_pts,
                                out_hold,
                                *outgoing_clip,
                                *outgoing_transform,
                                &out,
                            ),
                            (
                                incoming,
                                in_pts,
                                in_hold,
                                *incoming_clip,
                                *incoming_transform,
                                &incoming_label,
                            ),
                        ] {
                            let _ = write!(
                                filter,
                                "[{input}:v:0]{pts},fps={frame_rate}:round=near{hold}[{name}_raw];"
                            );
                            animated_dissolve_side(
                                &mut filter,
                                project,
                                find(clip_id)?,
                                request,
                                (*timeline_start, *duration),
                                (name, transform),
                            )?;
                        }
                        let _ = write!(
                            filter,
                            "[{out}][{incoming_label}]xfade=transition=fade:duration={}:offset=0,format=rgba[{label}];",
                            format_timestamp(*duration)?
                        );
                        continue;
                    }
                    if *outgoing_transform == ClipTransform::default()
                        && *incoming_transform == ClipTransform::default()
                    {
                        let _ = write!(
                            filter,
                            "[{outgoing}:v:0]{out_pts},fps={frame_rate}:round=near{out_hold},scale={dimensions}:force_original_aspect_ratio=decrease{out_fx},pad={dimensions}:(ow-iw)/2:(oh-ih)/2:color=black,setsar=1[vo{track_index}_{segment_index}];[{incoming}:v:0]{in_pts},fps={frame_rate}:round=near{in_hold},scale={dimensions}:force_original_aspect_ratio=decrease{in_fx},pad={dimensions}:(ow-iw)/2:(oh-ih)/2:color=black,setsar=1[vi{track_index}_{segment_index}];[vo{track_index}_{segment_index}][vi{track_index}_{segment_index}]xfade=transition=fade:duration={}:offset=0,format=rgba[{label}];",
                            format_timestamp(*duration)?
                        );
                        continue;
                    }
                    let _ = write!(
                        filter,
                        "[{outgoing}:v:0]{out_pts},fps={frame_rate}:round=near{out_hold}[vo{track_index}_{segment_index}_raw];[{incoming}:v:0]{in_pts},fps={frame_rate}:round=near{in_hold}[vi{track_index}_{segment_index}_raw];"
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
                        ";[{incoming_label}_transformed]setsar=1,format=rgba,setpts=PTS-STARTPTS[{incoming_label}];[{outgoing_label}][{incoming_label}]xfade=transition=fade:duration={}:offset=0,format=rgba[{label}];",
                        format_timestamp(*duration)?
                    );
                }
            }
        }
        for segment_index in 0..track.segments.len() {
            let duration = match track.segments[segment_index] {
                SequenceVideoSegment::Gap { duration, .. }
                | SequenceVideoSegment::Clip { duration, .. }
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
        let _ = write!(
            filter,
            "concat=n={}:v=1:a=1[vt{track_index}_raw][vda{track_index}];[vda{track_index}]anullsink;[vt{track_index}_raw]setpts=PTS-STARTPTS,trim=duration={}[vt{track_index}];",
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
    for track_index in 0..plan.video_tracks.len() {
        let next = format!("comp{track_index}");
        let _ = write!(
            filter,
            "[{composed}][vt{track_index}]overlay=shortest=1:format=auto[{next}];"
        );
        composed = next;
    }
    // Titles, then captions, each shown only in its own time window.
    let windows = plan
        .titles
        .iter()
        .map(|title| (title.start, title.duration))
        .chain(
            plan.captions
                .iter()
                .map(|caption| (caption.start, caption.duration)),
        );
    for (title_index, ((window_start, window_duration), input)) in
        windows.zip(title_inputs).enumerate()
    {
        let next = format!("title_comp{title_index}");
        let start = format_timestamp(window_start)?;
        let end = format_timestamp(window_start.checked_add(window_duration)?)?;
        let _ = write!(
            filter,
            "[{input}:v:0]format=rgba[title{title_index}];[{composed}][title{title_index}]overlay=shortest=1:format=auto:enable='gte(t\\,{start})*lt(t\\,{end})'[{next}];"
        );
        composed = next;
    }
    let _ = write!(filter, "[{composed}]format=yuv420p[outv]");

    Ok(filter)
}

fn rate(frame_rate: RationalTime) -> String {
    format!("{}/{}", frame_rate.value(), frame_rate.timescale())
}

#[cfg(test)]
mod tests {
    use super::*;
    use prism_core::{MediaAssetId, SequenceId, TrackId, TransitionId};
    use prism_project::{
        AnimatedProperty, Clip, KeyframeInterpolation, MediaAsset, PropertyKeyframe, Sequence,
        Track, Transition, TransitionAlignment, TransitionKind,
    };

    /// Two clips on the lower track joined by a centered 2 s dissolve, both
    /// at `speed` with source ranges scaled to match, under a normal clip.
    fn centered_dissolve(speed: i64) -> Result<SequenceExportPlan, Box<dyn std::error::Error>> {
        let media_id = MediaAssetId::new();
        let sequence_id = SequenceId::new();
        let lower_id = TrackId::new();
        let upper_id = TrackId::new();
        let outgoing = ClipId::new();
        let incoming = ClipId::new();
        let mut project = Project::new("Sequence");
        project.media.insert(
            media_id,
            MediaAsset {
                id: media_id,
                source_path: "/fixture.mp4".to_owned(),
                proxy_path: None,
                proxy_source_fingerprint: None,
            },
        );
        let clip = |id, start, source_start, duration| Clip {
            speed: prism_project::NORMAL_SPEED,
            id,
            media_id,
            timeline_start: RationalTime::from_integer(start),
            source_start: RationalTime::from_integer(source_start),
            source_duration: RationalTime::from_integer(duration),
            transform: prism_project::ClipTransform::default(),
        };
        project.sequences.insert(
            sequence_id,
            Sequence {
                id: sequence_id,
                name: "Main".to_owned(),
                markers: Vec::new(),
                transitions: vec![Transition {
                    id: TransitionId::new(),
                    outgoing_clip: outgoing,
                    incoming_clip: incoming,
                    duration: RationalTime::new(2, 1)?,
                    alignment: TransitionAlignment::Centered,
                    kind: TransitionKind::Dissolve,
                }],
                titles: Vec::new(),
                tracks: vec![
                    Track {
                        id: lower_id,
                        kind: TrackKind::Video,
                        clips: vec![
                            Clip {
                                speed: RationalTime::from_integer(speed),
                                ..clip(outgoing, 0, 0, 4 * speed)
                            },
                            Clip {
                                speed: RationalTime::from_integer(speed),
                                ..clip(incoming, 4, 5 * speed, 4 * speed)
                            },
                        ],
                        locked: false,
                        visible: true,
                        muted: false,
                    },
                    Track {
                        id: upper_id,
                        kind: TrackKind::Video,
                        clips: vec![clip(ClipId::new(), 7, 0, 2)],
                        locked: false,
                        visible: true,
                        muted: false,
                    },
                ],
            },
        );
        project.validate()?;
        Ok(plan_sequence_export(&project, sequence_id)?)
    }

    #[test]
    fn plans_centered_dissolve_handles_and_multitrack_tail()
    -> Result<(), Box<dyn std::error::Error>> {
        let plan = centered_dissolve(1)?;
        assert_eq!(plan.duration, RationalTime::new(9, 1)?);
        assert_eq!(plan.video_tracks.len(), 2);
        assert!(matches!(
            plan.video_tracks[0].segments[1],
            SequenceVideoSegment::Dissolve {
                outgoing_source_start,
                incoming_source_start,
                duration,
                ..
            } if outgoing_source_start == RationalTime::new(3, 1)?
                && incoming_source_start == RationalTime::new(4, 1)?
                && duration == RationalTime::new(2, 1)?
        ));
        Ok(())
    }

    #[test]
    fn re_timed_dissolve_handles_read_speed_times_the_timeline_length()
    -> Result<(), Box<dyn std::error::Error>> {
        // At 2x the 1 s handles on each side of the cut are 2 s of media.
        let plan = centered_dissolve(2)?;
        let double = RationalTime::from_integer(2);
        let segments = &plan.video_tracks[0].segments;
        assert!(matches!(
            segments[0],
            SequenceVideoSegment::Clip { source_start, duration, speed, .. }
                if source_start == RationalTime::ZERO && duration == RationalTime::new(3, 1)? && speed == double
        ));
        assert!(matches!(
            segments[1],
            SequenceVideoSegment::Dissolve {
                outgoing_source_start,
                incoming_source_start,
                outgoing_speed,
                incoming_speed,
                ..
            } if outgoing_source_start == RationalTime::new(6, 1)?
                && incoming_source_start == RationalTime::new(8, 1)?
                && outgoing_speed == double
                && incoming_speed == double
        ));
        assert!(matches!(
            segments[2],
            SequenceVideoSegment::Clip { timeline_start, source_start, .. }
                if timeline_start == RationalTime::new(5, 1)? && source_start == RationalTime::new(12, 1)?
        ));
        Ok(())
    }

    #[test]
    fn plans_keyframed_visual_properties_at_frame_boundaries()
    -> Result<(), Box<dyn std::error::Error>> {
        let media_id = MediaAssetId::new();
        let sequence_id = SequenceId::new();
        let track_id = TrackId::new();
        let clip_id = ClipId::new();
        let mut project = Project::new("Keyframed video");
        project.media.insert(
            media_id,
            MediaAsset {
                id: media_id,
                source_path: "/fixture.mp4".to_owned(),
                proxy_path: None,
                proxy_source_fingerprint: None,
            },
        );
        project.sequences.insert(
            sequence_id,
            Sequence {
                id: sequence_id,
                name: "Main".to_owned(),
                markers: Vec::new(),
                transitions: Vec::new(),
                titles: Vec::new(),
                tracks: vec![Track {
                    id: track_id,
                    kind: TrackKind::Video,
                    clips: vec![Clip {
                        speed: prism_project::NORMAL_SPEED,
                        id: clip_id,
                        media_id,
                        timeline_start: RationalTime::ZERO,
                        source_start: RationalTime::ZERO,
                        source_duration: RationalTime::new(1, 15)?,
                        transform: ClipTransform::default(),
                    }],
                    locked: false,
                    visible: true,
                    muted: false,
                }],
            },
        );
        project.set_clip_keyframes(
            clip_id,
            vec![
                PropertyKeyframe {
                    property: AnimatedProperty::Opacity,
                    time: RationalTime::ZERO,
                    value: 0.0,
                    interpolation: KeyframeInterpolation::Linear,
                },
                PropertyKeyframe {
                    property: AnimatedProperty::Opacity,
                    time: RationalTime::new(1, 30)?,
                    value: 1.0,
                    interpolation: KeyframeInterpolation::Linear,
                },
            ],
        );
        project.validate()?;

        let plan = plan_sequence_export(&project, sequence_id)?;
        assert_eq!(plan.video_tracks[0].segments.len(), 2);
        assert!(matches!(
            plan.video_tracks[0].segments[0],
            SequenceVideoSegment::Clip { transform, .. } if transform.opacity.abs() <= f32::EPSILON
        ));
        assert!(matches!(
            plan.video_tracks[0].segments[1],
            SequenceVideoSegment::Clip { transform, .. }
                if (transform.opacity - 1.0).abs() <= f32::EPSILON
        ));
        Ok(())
    }
}
