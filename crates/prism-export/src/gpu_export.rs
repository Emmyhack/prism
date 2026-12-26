//! Opt-in GPU export (`docs/QUESTIONS.md`, "GPU rendering (#509)", part 3).
//!
//! `FFmpeg` decodes, the GPU composites, `FFmpeg` encodes. Each clip of the
//! plan, or each run of a keyframed clip's frame-long segments, is decoded
//! by its own `FFmpeg` process with the inputs and filters the export graph
//! uses up to the clip's layer: fitted on black for a clip with no
//! transform, otherwise cropped, fitted, with its effects, and padded around
//! its anchor. `prism-gpu` then scales, turns, fades and places each layer,
//! mixes transitions, blends the tracks and lays titles and captions on top,
//! frame by frame. The frames go through a pipe to an `FFmpeg` encoder with
//! the same audio, encoder and container arguments as the CPU export.
//!
//! What the GPU path does not draw as export does makes the export use the
//! `FFmpeg` graph instead, and the report says why ([`unsupported`]).

use super::retime::source_span;
use super::{ExportError, SequenceExportPlan, SequenceMp4ExportRequest, SequenceVideoSegment};
use prism_core::ClipId;
use prism_project::{
    ClipBlendMode, ClipTransform, Project, TransitionKind, TransitionSettings, VideoEffect,
};
use prism_timeline::RationalTime;
use std::ffi::OsString;
use std::fmt::Write as _;

/// Why Render on GPU used the standard export on a machine with no GPU
/// adapter: compositing every frame on the CPU would be slower than
/// `FFmpeg`'s graph (#554).
pub const NO_GPU: &str = "no GPU is available";

/// How a sequence export's picture was composited.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum PictureRenderer {
    /// `FFmpeg`'s filter graph, the default.
    Ffmpeg,
    /// `FFmpeg`'s filter graph although the GPU was asked for, because the
    /// GPU path does not draw this sequence as export does; why.
    FfmpegInstead(String),
    /// The GPU.
    Gpu,
    /// The GPU path drawn on the CPU (no GPU adapter, or the device was
    /// lost during the export); why.
    GpuOnCpu(String),
}

/// Why the GPU path cannot draw `plan` as the `FFmpeg` graph does, if it
/// cannot.
pub(super) fn unsupported(plan: &SequenceExportPlan) -> Option<&'static str> {
    if !super::gpu_grades::all_colour(plan) {
        // Their effects run over the finished stack beneath, which the
        // GPU would have to send back through `FFmpeg` frame by frame; a
        // colour grade reaches it as a colour table (#556).
        return Some("adjustment layers beyond colour grades");
    }
    None
}

/// One `FFmpeg` decoder: its input arguments and the filter graph writing
/// `[out]`, one RGBA picture per export frame.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Decoder {
    pub(super) input: Vec<OsString>,
    pub(super) filter: String,
    /// A corner pin Prism draws on each decoded picture, then pads it, in
    /// place of the graph doing both (#546).
    pub(super) pin: Option<prism_render::LayerCornerPin>,
}

/// A decoded picture and the second half of its transform over time: each
/// entry applies from its time until the next.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Source {
    pub(super) decoder: Decoder,
    pub(super) transforms: Vec<(RationalTime, ClipTransform)>,
}

impl Source {
    /// The transform applied at `time`.
    pub(super) fn transform_at(&self, time: RationalTime) -> ClipTransform {
        self.transforms
            .iter()
            .rev()
            .find(|(start, _)| *start <= time)
            .or_else(|| self.transforms.first())
            .map_or_else(ClipTransform::default, |(_, transform)| *transform)
    }
}

/// A transition's incoming side.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Incoming {
    pub(super) source: Source,
    pub(super) kind: TransitionKind,
    pub(super) settings: TransitionSettings,
}

/// What one track shows from `start` to `end`.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Piece {
    pub(super) start: RationalTime,
    pub(super) end: RationalTime,
    pub(super) mode: ClipBlendMode,
    pub(super) source: Source,
    pub(super) incoming: Option<Incoming>,
}

/// The output grid and the export's parameters the decoders share.
#[derive(Clone, Copy)]
struct Grid<'a> {
    width: u32,
    height: u32,
    frame_rate: RationalTime,
    plan: &'a SequenceExportPlan,
}

impl Grid<'_> {
    fn rate(&self) -> String {
        format!(
            "{}/{}",
            self.frame_rate.value(),
            self.frame_rate.timescale()
        )
    }

    fn effects(&self, effects: &[VideoEffect], scope: &str) -> String {
        prism_render::ffmpeg_effect_filters(effects, 1.0, &self.plan.luts, &format!("{scope}fx"))
    }

    /// A transition side whose effects change in `runs`: each run of frames
    /// is cut from the stream, given its effects and fitted, and the runs
    /// are joined again, as the export graph draws it. One run is drawn as
    /// [`Self::finish`] draws it.
    fn side_in_runs(
        &self,
        head: &str,
        layer: (bool, ClipTransform),
        runs: &[(i64, i64, Vec<VideoEffect>)],
        planar: bool,
    ) -> Result<(String, Option<prism_render::LayerCornerPin>), ExportError> {
        if let [(_, _, effects)] = runs {
            return self.finish(head, layer, effects, (planar, true), "");
        }
        let mut filter = format!("{head},split={}", runs.len());
        for run in 0..runs.len() {
            let _ = write!(filter, "[s{run}]");
        }
        filter.push(';');
        for (run, (from, to, effects)) in runs.iter().enumerate() {
            let (tail, _) = self.finish(
                &format!("[s{run}]trim=start_frame={from}:end_frame={to},setpts=PTS-STARTPTS"),
                layer,
                effects,
                (planar, false),
                &format!("r{run}"),
            )?;
            let _ = write!(filter, "{tail};");
        }
        for run in 0..runs.len() {
            let _ = write!(filter, "[r{run}out]");
        }
        let _ = write!(
            filter,
            "concat=n={}:v=1:a=0,settb=expr={}/{},setpts=N,fps={}[out]",
            runs.len(),
            self.frame_rate.timescale(),
            self.frame_rate.value(),
            self.rate()
        );
        Ok((filter, None))
    }

    /// The tail of a decoder's graph after `head`, which ends at the timed
    /// source: fitted on black, or the layer. A picture fitted for a
    /// transition other than a dissolve goes to RGB through `gbrap`, as the
    /// export graph converts it for `xfade`. A corner pin that is the last
    /// effect is left to Prism, which draws it on each picture and pads it
    /// as the graph would have (#546), unless `native` is false. Its links
    /// are named after `scope`, and it ends at `[{scope}out]`.
    fn finish(
        &self,
        head: &str,
        (padded, transform): (bool, ClipTransform),
        effects: &[VideoEffect],
        (planar, native): (bool, bool),
        scope: &str,
    ) -> Result<(String, Option<prism_render::LayerCornerPin>), ExportError> {
        let (width, height) = (self.width, self.height);
        let (raw, out) = (format!("{scope}raw"), format!("{scope}out"));
        if let Some((corners, before)) = prism_render::native_corner_pin(effects).filter(|_| native)
        {
            let effects = self.effects(&before, scope);
            // `gbrap` and RGBA hold the same values, so the planar step
            // after the pad is left out.
            if padded {
                let pad = prism_render::LayerPad::Canvas { width, height };
                return Ok((
                    format!(
                        "{head},scale={width}:{height}:force_original_aspect_ratio=decrease{effects},format=rgba[{out}]"
                    ),
                    Some(prism_render::LayerCornerPin::new(corners, pad)),
                ));
            }
            let fitted = prism_render::ffmpeg_clip_fitted_filter(
                &raw, &out, width, height, transform, &effects,
            )
            .map_err(|_| ExportError::InvalidVideoSettings)?;
            let pad = prism_render::LayerPad::Anchor {
                anchor_x: transform.anchor_x,
                anchor_y: transform.anchor_y,
            };
            return Ok((
                format!("{head}[{raw}];{fitted}"),
                Some(prism_render::LayerCornerPin::new(corners, pad)),
            ));
        }
        let effects = self.effects(effects, scope);
        if padded {
            let rgb = if planar {
                "format=gbrap,format=rgba"
            } else {
                "format=rgba"
            };
            return Ok((
                format!(
                    "{head},scale={width}:{height}:force_original_aspect_ratio=decrease{effects},pad={width}:{height}:(ow-iw)/2:(oh-ih)/2:color=black,setsar=1,{rgb}[{out}]"
                ),
                None,
            ));
        }
        let layer =
            prism_render::ffmpeg_clip_layer_filter(&raw, &out, width, height, transform, &effects)
                .map_err(|_| ExportError::InvalidVideoSettings)?;
        Ok((format!("{head}[{raw}];{layer}"), None))
    }
}

/// A transition side's effects over its frames, as runs `[from, to)` of
/// frames with equal effects: the export graph's `animated_dissolve_side`.
fn effect_runs(
    project: &Project,
    grid: Grid<'_>,
    clip_id: ClipId,
    (start, duration): (RationalTime, RationalTime),
) -> Result<Vec<(i64, i64, Vec<VideoEffect>)>, ExportError> {
    let clip = project
        .sequences
        .get(&grid.plan.sequence_id)
        .ok_or(ExportError::SequenceNotFound)?
        .tracks
        .iter()
        .flat_map(|track| &track.clips)
        .find(|clip| clip.id == clip_id)
        .ok_or(ExportError::InvalidTrackLayout)?;
    let frame = RationalTime::new(
        i64::from(grid.frame_rate.timescale()),
        u32::try_from(grid.frame_rate.value()).map_err(|_| ExportError::InvalidVideoSettings)?,
    )?;
    let mut runs: Vec<(i64, i64, Vec<VideoEffect>)> = Vec::new();
    let mut elapsed = RationalTime::ZERO;
    let mut index = 0;
    while elapsed < duration {
        let local = start
            .checked_add(elapsed)?
            .checked_sub(clip.timeline_start)?;
        let effects = project.evaluate_clip_effects(clip, local);
        match runs.last_mut() {
            Some((_, end, previous)) if *previous == effects => *end += 1,
            _ => runs.push((index, index + 1, effects)),
        }
        index += 1;
        elapsed = frame.checked_mul_i64(index)?;
    }
    Ok(runs)
}

/// A run of one clip's contiguous segments, decoded as one stream.
struct Run {
    clip_id: ClipId,
    media_id: prism_core::MediaAssetId,
    start: RationalTime,
    end: RationalTime,
    source_start: RationalTime,
    source_end: RationalTime,
    speed: RationalTime,
    padded: bool,
    /// A frame hold: `source_start` is the frame shown throughout.
    held: bool,
    effects: Vec<VideoEffect>,
    transforms: Vec<(RationalTime, ClipTransform)>,
}

impl Run {
    /// Whether the next segment continues this run in one stream: the same
    /// clip, source, speed, effects and layer. Held segments continue one
    /// another when they hold the same frame, as a time-remap freeze's
    /// one-frame segments do.
    fn continues(&self, next: &Self) -> bool {
        let layer = |run: &Self| {
            run.transforms.first().map(|(_, transform)| {
                (
                    transform.crop_left.to_bits(),
                    transform.crop_right.to_bits(),
                    transform.crop_top.to_bits(),
                    transform.crop_bottom.to_bits(),
                    transform.anchor_x.to_bits(),
                    transform.anchor_y.to_bits(),
                )
            })
        };
        self.clip_id == next.clip_id
            && self.media_id == next.media_id
            && self.end == next.start
            && self.source_end == next.source_start
            && self.speed == next.speed
            && self.held == next.held
            && self.padded == next.padded
            && !self.padded
            && self.effects == next.effects
            && layer(self) == layer(next)
    }
}

/// Every visible track's pieces, bottom track first.
pub(super) fn pieces(
    project: &Project,
    plan: &SequenceExportPlan,
    request: &SequenceMp4ExportRequest,
) -> Result<Vec<Vec<Piece>>, ExportError> {
    let grid = Grid {
        width: request.width,
        height: request.height,
        frame_rate: request.frame_rate,
        plan,
    };
    plan.video_tracks
        .iter()
        .map(|track| track_pieces(project, grid, &track.segments))
        .collect()
}

fn track_pieces(
    project: &Project,
    grid: Grid<'_>,
    segments: &[SequenceVideoSegment],
) -> Result<Vec<Piece>, ExportError> {
    let mut pieces = Vec::new();
    let mut run: Option<Run> = None;
    for segment in segments {
        match segment {
            SequenceVideoSegment::Gap { .. } => {
                if let Some(done) = run.take() {
                    pieces.push(clip_piece(project, grid, done)?);
                }
            }
            SequenceVideoSegment::Clip {
                clip_id,
                media_id,
                timeline_start,
                source_start,
                duration,
                speed,
                transform,
                held,
                effects,
                ..
            } => {
                let source_end = if *held {
                    *source_start
                } else {
                    source_start.checked_add(source_span(*duration, *speed)?)?
                };
                let next = Run {
                    clip_id: *clip_id,
                    media_id: *media_id,
                    start: *timeline_start,
                    end: timeline_start.checked_add(*duration)?,
                    source_start: *source_start,
                    source_end,
                    speed: *speed,
                    padded: *transform == ClipTransform::default(),
                    held: *held,
                    effects: effects.clone(),
                    transforms: vec![(*timeline_start, *transform)],
                };
                match run.as_mut() {
                    Some(current) if current.continues(&next) => {
                        current.end = next.end;
                        current.source_end = next.source_end;
                        current.transforms.extend(next.transforms);
                    }
                    _ => {
                        if let Some(done) = run.replace(next) {
                            pieces.push(clip_piece(project, grid, done)?);
                        }
                    }
                }
            }
            SequenceVideoSegment::Dissolve { .. } => {
                if let Some(done) = run.take() {
                    pieces.push(clip_piece(project, grid, done)?);
                }
                pieces.push(transition_piece(project, grid, segment)?);
            }
        }
    }
    if let Some(done) = run.take() {
        pieces.push(clip_piece(project, grid, done)?);
    }
    Ok(pieces)
}

/// The media input reading `duration` of `media_id` from `start`.
fn input(
    project: &Project,
    media_id: prism_core::MediaAssetId,
    start: RationalTime,
    duration: RationalTime,
) -> Result<Vec<OsString>, ExportError> {
    let source = project
        .media
        .get(&media_id)
        .ok_or(ExportError::MissingMedia)?;
    let path = std::path::PathBuf::from(&source.source_path);
    if !path.is_file() {
        return Err(ExportError::InvalidSource(path));
    }
    super::inputs::media_input(path, start, duration)
}

/// How a clip's picture is read and retimed, as the export graph does
/// (#565).
fn retimed(
    project: &Project,
    grid: Grid<'_>,
    clip_id: ClipId,
    speed: RationalTime,
    source_start: RationalTime,
    length: RationalTime,
) -> Result<super::retime::Retimed, ExportError> {
    super::retime::retimed(
        (project.clip_frame_sampling(clip_id), speed),
        (grid.frame_rate, &grid.rate()),
        source_start,
        length,
    )
}

fn clip_piece(project: &Project, grid: Grid<'_>, run: Run) -> Result<Piece, ExportError> {
    let duration = run.end.checked_sub(run.start)?;
    let timed = super::format_timestamp(duration)?;
    // As the export graph reads a clip: its span and one second more, or
    // for a held frame one second, whose first frame is kept and repeated.
    let (start, read, frames) = if run.held {
        (
            run.source_start,
            RationalTime::from_integer(1),
            format!(
                "trim=end_frame=1,setpts=PTS-STARTPTS,tpad=stop_mode=clone:stop_duration={timed},fps={}:round=near",
                grid.rate()
            ),
        )
    } else {
        let retimed = retimed(
            project,
            grid,
            run.clip_id,
            run.speed,
            run.source_start,
            duration,
        )?;
        (
            run.source_start.checked_sub(retimed.preroll)?,
            source_span(duration, run.speed)?
                .checked_add(RationalTime::from_integer(1))?
                .checked_add(retimed.preroll)?,
            retimed.filter,
        )
    };
    let head = format!(
        "[0:v:0]{frames},{},setpts=PTS-STARTPTS",
        super::trim_to(duration, grid.frame_rate)?,
    );
    let first = run
        .transforms
        .first()
        .map_or_else(ClipTransform::default, |(_, transform)| *transform);
    let (filter, pin) = grid.finish(&head, (run.padded, first), &run.effects, (false, true), "")?;
    let transforms = if run.padded {
        vec![(run.start, ClipTransform::default())]
    } else {
        run.transforms
    };
    Ok(Piece {
        start: run.start,
        end: run.end,
        mode: project.clip_blend_mode(run.clip_id),
        source: Source {
            decoder: Decoder {
                input: input(project, run.media_id, start, read)?,
                filter,
                pin,
            },
            transforms,
        },
        incoming: None,
    })
}

#[allow(clippy::too_many_lines)]
fn transition_piece(
    project: &Project,
    grid: Grid<'_>,
    segment: &SequenceVideoSegment,
) -> Result<Piece, ExportError> {
    let SequenceVideoSegment::Dissolve {
        kind,
        settings,
        outgoing_clip,
        incoming_clip,
        outgoing_media,
        incoming_media,
        timeline_start,
        outgoing_source_start,
        incoming_source_start,
        duration,
        outgoing_speed,
        incoming_speed,
        incoming_hold,
        outgoing_hold,
        outgoing_transform,
        incoming_transform,
        outgoing_effects,
        incoming_effects,
        ..
    } = segment
    else {
        return Err(ExportError::InvalidTrackLayout);
    };
    // With effect keyframes on either clip, the export graph changes each
    // side's effects in runs of frames, and fits each side on black only
    // when its own transform is the default (`animated_dissolve_side`).
    let keyframed = project.has_effect_keyframes(*outgoing_clip)
        || project.has_effect_keyframes(*incoming_clip);
    // Otherwise fitted on black only when both clips are; else both are
    // layers, as the export graph transforms both sides.
    let both = *outgoing_transform == ClipTransform::default()
        && *incoming_transform == ClipTransform::default();
    let planar = *kind != TransitionKind::Dissolve;
    // Each side reads only the media that exists; its hold pads the rest.
    let side = |(clip, media),
                start,
                speed,
                (hold, held): (String, RationalTime),
                transform,
                effects: &[VideoEffect]| {
        let padded = if keyframed {
            transform == ClipTransform::default()
        } else {
            both
        };
        let played = duration.checked_sub(held)?;
        let retimed = retimed(project, grid, clip, speed, start, played)?;
        let read = source_span(played, speed)?
            .checked_add(retimed.preroll)?
            .checked_add(retimed.tail)?;
        let start = start.checked_sub(retimed.preroll)?;
        let head = format!("[0:v:0]{}{hold}", retimed.filter);
        let (filter, pin) = if keyframed {
            let runs = effect_runs(project, grid, clip, (*timeline_start, *duration))?;
            grid.side_in_runs(&head, (padded, transform), &runs, planar)?
        } else {
            grid.finish(&head, (padded, transform), effects, (planar, true), "")?
        };
        Ok::<_, ExportError>(Source {
            decoder: Decoder {
                input: input(project, media, start, read)?,
                filter,
                pin,
            },
            transforms: vec![(
                *timeline_start,
                if padded {
                    ClipTransform::default()
                } else {
                    transform
                },
            )],
        })
    };
    let out_hold = if outgoing_hold.is_positive() {
        format!(
            ",tpad=stop_mode=clone:stop_duration={}",
            super::format_timestamp(*outgoing_hold)?
        )
    } else {
        String::new()
    };
    let in_hold = if incoming_hold.is_positive() {
        format!(
            ",tpad=start_mode=clone:start_duration={}",
            super::format_timestamp(*incoming_hold)?
        )
    } else {
        String::new()
    };
    let outgoing = side(
        (*outgoing_clip, *outgoing_media),
        *outgoing_source_start,
        *outgoing_speed,
        (out_hold, *outgoing_hold),
        *outgoing_transform,
        outgoing_effects,
    )?;
    let incoming = side(
        (*incoming_clip, *incoming_media),
        *incoming_source_start,
        *incoming_speed,
        (in_hold, *incoming_hold),
        *incoming_transform,
        incoming_effects,
    )?;
    // As the export's blend windows: a transition blends only when both of
    // its clips share the mode.
    let mode = project.clip_blend_mode(*outgoing_clip);
    let mode = if mode == project.clip_blend_mode(*incoming_clip) {
        mode
    } else {
        ClipBlendMode::Normal
    };
    Ok(Piece {
        start: *timeline_start,
        end: timeline_start.checked_add(*duration)?,
        mode,
        source: outgoing,
        incoming: Some(Incoming {
            source: incoming,
            kind: *kind,
            settings: *settings,
        }),
    })
}

#[cfg(test)]
mod tests {
    use super::{pieces, unsupported};
    use crate::{SequenceMp4ExportRequest, plan_sequence_export};
    use prism_core::{ClipId, MediaAssetId, SequenceId, TrackId};
    use prism_project::{
        AnimatedProperty, Clip, ClipTransform, KeyframeInterpolation, MediaAsset, NORMAL_SPEED,
        Project, PropertyKeyframe, Sequence, SequenceCanvas, Track, TrackKind,
    };
    use prism_timeline::RationalTime;

    type TestResult<T = ()> = Result<T, Box<dyn std::error::Error>>;

    /// One two-second clip of `media` moving by keyframes, on a 320 × 180
    /// canvas.
    fn moving(media: &std::path::Path) -> TestResult<(Project, SequenceId, ClipId)> {
        let (media_id, sequence_id) = (MediaAssetId::new(), SequenceId::new());
        let mut project = Project::new("GPU export plan");
        project.media.insert(
            media_id,
            MediaAsset {
                id: media_id,
                source_path: media.to_string_lossy().into_owned(),
                proxy_path: None,
                proxy_source_fingerprint: None,
            },
        );
        let clip = Clip {
            id: ClipId::new(),
            media_id,
            timeline_start: RationalTime::ZERO,
            source_start: RationalTime::ZERO,
            source_duration: RationalTime::from_integer(2),
            speed: NORMAL_SPEED,
            transform: ClipTransform {
                scale_x: 0.5,
                scale_y: 0.5,
                ..ClipTransform::default()
            },
        };
        let clip_id = clip.id;
        project.set_clip_keyframes(
            clip_id,
            [(0, -50.0), (1, 50.0)]
                .into_iter()
                .map(|(seconds, value)| PropertyKeyframe {
                    property: AnimatedProperty::PositionX,
                    time: RationalTime::from_integer(seconds),
                    value,
                    interpolation: KeyframeInterpolation::Linear,
                })
                .collect(),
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
                    id: TrackId::new(),
                    kind: TrackKind::Video,
                    clips: vec![clip],
                    locked: false,
                    visible: true,
                    muted: false,
                }],
            },
        );
        project.validate()?;
        project.set_sequence_canvas(sequence_id, SequenceCanvas::new(320, 180)?)?;
        Ok((project, sequence_id, clip_id))
    }

    #[test]
    fn a_keyframed_clip_decodes_as_one_stream_moved_frame_by_frame() -> TestResult {
        let media =
            std::env::temp_dir().join(format!("prism-gpu-plan-{}.mp4", ClipId::new().as_uuid()));
        std::fs::write(&media, b"")?;
        let (project, sequence_id, _) = moving(&media)?;
        let plan = plan_sequence_export(&project, sequence_id)?;
        assert_eq!(unsupported(&plan), None);
        // The plan has a segment per frame; the GPU path decodes them once.
        assert_eq!(plan.video_tracks[0].segments.len(), 60);
        let request = SequenceMp4ExportRequest {
            width: 320,
            height: 180,
            frame_rate: RationalTime::from_integer(30),
            video_bitrate_kbps: 1_000,
            audio_bitrate_kbps: 128,
            output: std::env::temp_dir().join("unused.mp4"),
        };
        let found = pieces(&project, &plan, &request)?;
        std::fs::remove_file(&media)?;
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].len(), 1, "one decoder for the whole clip");
        let piece = &found[0][0];
        assert_eq!(piece.end, RationalTime::from_integer(2));
        assert_eq!(piece.source.transforms.len(), 60);
        assert!(
            piece.source.decoder.filter.contains("crop="),
            "decoded as a layer"
        );
        assert!(
            piece
                .source
                .decoder
                .filter
                .contains("trim=duration=2.000000000")
        );
        let at = |seconds| {
            piece
                .source
                .transform_at(RationalTime::from_integer(seconds))
        };
        assert!((at(0).position_x + 50.0).abs() < 1e-3);
        assert!((at(1).position_x - 50.0).abs() < 1e-3);
        Ok(())
    }

    #[test]
    fn a_last_corner_pin_is_drawn_by_prism_not_the_decoder() -> TestResult {
        let media =
            std::env::temp_dir().join(format!("prism-gpu-pin-{}.mp4", ClipId::new().as_uuid()));
        std::fs::write(&media, b"")?;
        let (mut project, sequence_id, clip_id) = moving(&media)?;
        project.set_clip_keyframes(clip_id, Vec::new());
        project.set_clip_effects(
            clip_id,
            vec![prism_project::VideoEffect::new(
                prism_project::VideoEffectKind::CornerPin {
                    corners: [0.1, 0.0, 1.0, 0.1, 0.0, 1.0, 0.9, 0.9],
                },
            )],
        );
        let plan = plan_sequence_export(&project, sequence_id)?;
        let request = SequenceMp4ExportRequest {
            width: 320,
            height: 180,
            frame_rate: RationalTime::from_integer(30),
            video_bitrate_kbps: 1_000,
            audio_bitrate_kbps: 128,
            output: std::env::temp_dir().join("unused.mp4"),
        };
        let found = pieces(&project, &plan, &request)?;
        std::fs::remove_file(&media)?;
        let decoder = &found[0][0].source.decoder;
        assert!(decoder.pin.is_some(), "Prism draws the pin");
        assert!(!decoder.filter.contains("geq"), "{}", decoder.filter);
        assert!(!decoder.filter.contains("pad="), "Prism pads after the pin");
        Ok(())
    }

    #[test]
    fn a_held_frame_is_decoded_once_and_repeated() -> TestResult {
        let media =
            std::env::temp_dir().join(format!("prism-gpu-hold-{}.mp4", ClipId::new().as_uuid()));
        std::fs::write(&media, b"")?;
        let (mut project, sequence_id, clip_id) = moving(&media)?;
        project.set_clip_keyframes(clip_id, Vec::new());
        project.set_clip_hold(clip_id, Some(RationalTime::new(1, 2)?));
        let plan = plan_sequence_export(&project, sequence_id)?;
        assert_eq!(unsupported(&plan), None);
        let request = SequenceMp4ExportRequest {
            width: 320,
            height: 180,
            frame_rate: RationalTime::from_integer(30),
            video_bitrate_kbps: 1_000,
            audio_bitrate_kbps: 128,
            output: std::env::temp_dir().join("unused.mp4"),
        };
        let found = pieces(&project, &plan, &request)?;
        std::fs::remove_file(&media)?;
        assert_eq!(found[0].len(), 1);
        let filter = &found[0][0].source.decoder.filter;
        assert!(
            filter.contains("trim=end_frame=1,setpts=PTS-STARTPTS,tpad=stop_mode=clone:stop_duration=2.000000000"),
            "{filter}"
        );
        Ok(())
    }
}
