//! Program preview inside a video transition: the frame is a blend of the
//! outgoing and incoming clips by the transition's progress, through black
//! or white for a dip (`docs/QUESTIONS.md`, "Dip transitions"), or by
//! position for a wipe, push or slide ("Wipe, push and slide transitions"),
//! as export renders it.

use super::playback_resolution::PreviewScale;
use crate::stream_preview::ClipLook;
use prism_project::{
    ClipBlendMode, ClipTransform, MediaAsset, Project, Sequence, Track, TrackKind, TransitionKind,
    TransitionSettings,
};
use prism_timeline::RationalTime;
use std::path::PathBuf;

/// The incoming side of a dissolve to blend over the Program frame.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct PreviewBlend {
    pub(super) path: PathBuf,
    pub(super) time: RationalTime,
    pub(super) transform: ClipTransform,
    /// The clip's transform without keyframes, which continuous decoding uses.
    pub(super) static_transform: ClipTransform,
    /// The clip has transform keyframes, so continuous decoding finishes
    /// each frame with `transform`.
    pub(super) animated: bool,
    /// Progress through the transition, 0 at its start to 1 at its end.
    pub(super) weight: f32,
    /// How the clips are mixed: a dissolve, a dip, a wipe, push or slide.
    pub(super) kind: TransitionKind,
    /// Direction and softness of a wipe, push or slide.
    pub(super) settings: TransitionSettings,
    /// Rate at which its continuous decoder steps through the source (the
    /// sequence rate divided by the clip's speed).
    pub(super) frame_rate: RationalTime,
    /// The incoming clip's compiled effect filters.
    pub(super) effects: String,
}

/// What the Program monitor shows at `time` inside a dissolve on the first
/// visible video track with a clip there (the track Program preview uses):
/// the outgoing clip's source time and transform, and the incoming blend.
/// Times past a clip's media are held on its edge frame, as export does.
#[derive(Debug, PartialEq)]
pub(super) struct DissolveFrame {
    pub(super) outgoing_path: PathBuf,
    pub(super) outgoing_time: RationalTime,
    pub(super) outgoing_transform: ClipTransform,
    pub(super) outgoing_static_transform: ClipTransform,
    /// The outgoing clip has transform keyframes.
    pub(super) outgoing_animated: bool,
    /// Rate at which the outgoing clip's decoder steps through its source.
    pub(super) outgoing_frame_rate: RationalTime,
    /// The outgoing clip's compiled effect filters.
    pub(super) outgoing_effects: String,
    animated_effects: bool,
    pub(super) blend: PreviewBlend,
    /// The dissolve's blend mode: the clips' shared mode, else Normal, as
    /// export renders it.
    pub(super) mode: ClipBlendMode,
}

pub(super) fn dissolve_at(
    project: &Project,
    sequence: &Sequence,
    time: RationalTime,
    mut media_path: impl FnMut(&MediaAsset) -> PathBuf,
    mut length: impl FnMut(&MediaAsset) -> Option<RationalTime>,
    frame: RationalTime,
    scale: PreviewScale,
) -> Option<DissolveFrame> {
    let track = sequence
        .tracks
        .iter()
        .filter(|track| track.visible && track.kind == TrackKind::Video)
        .find(|track| {
            track.clips.iter().any(|clip| {
                clip.timeline_end()
                    .is_ok_and(|end| clip.timeline_start <= time && time < end)
            })
        })?;
    dissolve_on_track(
        project,
        sequence,
        track,
        time,
        &mut media_path,
        &mut length,
        frame,
        scale,
    )
}

/// The dissolve on `track` at `time`, if there is one.
#[allow(clippy::too_many_arguments, clippy::too_many_lines)]
pub(super) fn dissolve_on_track(
    project: &Project,
    sequence: &Sequence,
    track: &Track,
    time: RationalTime,
    media_path: &mut impl FnMut(&MediaAsset) -> PathBuf,
    length: &mut impl FnMut(&MediaAsset) -> Option<RationalTime>,
    frame: RationalTime,
    scale: PreviewScale,
) -> Option<DissolveFrame> {
    sequence.transitions.iter().find_map(|transition| {
        let outgoing = track
            .clips
            .iter()
            .find(|clip| clip.id == transition.outgoing_clip)?;
        let incoming = track
            .clips
            .iter()
            .find(|clip| clip.id == transition.incoming_clip)?;
        let handles = transition.handles().ok()?;
        let cut = incoming.timeline_start;
        let start = cut.checked_sub(handles.before_cut).ok()?;
        let end = start.checked_add(transition.duration).ok()?;
        if time < start || time >= end {
            return None;
        }
        let outgoing_asset = project.media.get(&outgoing.media_id)?;
        let incoming_asset = project.media.get(&incoming.media_id)?;
        // Source times, held on the last or first frame past the media.
        let mut outgoing_time = outgoing
            .source_start
            .checked_add(
                outgoing
                    .source_span(time.checked_sub(outgoing.timeline_start).ok()?)
                    .ok()?,
            )
            .ok()?;
        if let Some(length) = length(outgoing_asset) {
            let last = length.checked_sub(frame).ok()?.max(RationalTime::ZERO);
            outgoing_time = outgoing_time.min(last);
        }
        let incoming_time = incoming
            .source_start
            .checked_add(incoming.source_span(time.checked_sub(cut).ok()?).ok()?)
            .ok()?
            .max(RationalTime::ZERO);
        // The sequence rate, then each clip's rate through its source.
        let sequence_rate = prism_project::NORMAL_SPEED
            .checked_mul_ratio(prism_project::NORMAL_SPEED, frame)
            .ok()?;
        let rate = |clip: &prism_project::Clip| {
            super::preview::source_frame_rate(sequence_rate, clip.speed)
        };
        let clip_local = |clip: &prism_project::Clip| {
            time.checked_sub(clip.timeline_start)
                .unwrap_or(RationalTime::ZERO)
                .max(RationalTime::ZERO)
                .min(clip.timeline_duration().unwrap_or(clip.source_duration))
        };
        // Each side gets its own link scope, in case both share one graph.
        let effects = |clip: &prism_project::Clip, scope: &str| {
            prism_render::ffmpeg_preview_effect_filters(
                &project.evaluate_clip_effects(clip, clip_local(clip)),
                scale.effect_scale(),
                project.luts(),
                scope,
            )
        };
        #[allow(clippy::cast_possible_truncation)]
        let weight = (time.checked_sub(start).ok()?.as_seconds_f64()
            / transition.duration.as_seconds_f64())
        .clamp(0.0, 1.0) as f32;
        Some(DissolveFrame {
            outgoing_path: media_path(outgoing_asset),
            outgoing_time,
            outgoing_transform: scale.transform(super::preview::picture_transform(
                project,
                sequence.id,
                outgoing,
                clip_local(outgoing),
                outgoing_time,
            )),
            outgoing_static_transform: scale.transform(outgoing.transform),
            outgoing_animated: super::preview::moves_every_frame(project, outgoing),
            outgoing_frame_rate: rate(outgoing),
            outgoing_effects: effects(outgoing, "fxo"),
            animated_effects: project.has_effect_keyframes(outgoing.id)
                || project.has_effect_keyframes(incoming.id),
            blend: PreviewBlend {
                path: media_path(incoming_asset),
                time: incoming_time,
                transform: scale.transform(super::preview::picture_transform(
                    project,
                    sequence.id,
                    incoming,
                    clip_local(incoming),
                    incoming_time,
                )),
                static_transform: scale.transform(incoming.transform),
                animated: super::preview::moves_every_frame(project, incoming),
                weight,
                kind: transition.kind,
                settings: project.transition_settings(transition.id),
                frame_rate: rate(incoming),
                effects: effects(incoming, "fxi"),
            },
            mode: if project.clip_blend_mode(outgoing.id) == project.clip_blend_mode(incoming.id) {
                project.clip_blend_mode(outgoing.id)
            } else {
                ClipBlendMode::Normal
            },
        })
    })
}

/// Mixes `incoming` over `outgoing` (same size, RGBA) by `weight`, in
/// integer arithmetic (a 1080p frame is 8 million bytes).
pub(super) fn blend_rgba(outgoing: &mut [u8], incoming: &[u8], weight: f32) {
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let over = (weight.clamp(0.0, 1.0) * 256.0).round() as u32;
    let base = 256 - over;
    for (out, inc) in outgoing.iter_mut().zip(incoming) {
        // Rounded: (a*base + b*over + 128) / 256, always within 0-255.
        let mixed = (u32::from(*out) * base + u32::from(*inc) * over + 128) >> 8;
        *out = u8::try_from(mixed).unwrap_or(u8::MAX);
    }
}

/// Mixes `incoming` into `outgoing` (same size, RGBA, `width` × `height`)
/// as `kind` does at `progress`: a dissolve by [`blend_rgba`], a dip with
/// its colour by [`TransitionKind::video_weights`], the curve export
/// renders, and a wipe, push or slide by
/// [`prism_render::apply_video_transition`], the expression export renders.
/// Alpha dips through opaque.
pub(super) fn transition_rgba(
    outgoing: &mut [u8],
    incoming: &[u8],
    (width, height): (u32, u32),
    progress: f32,
    (kind, settings): (TransitionKind, TransitionSettings),
) {
    if kind.moves() {
        let size = (
            usize::try_from(width).unwrap_or(0),
            usize::try_from(height).unwrap_or(0),
        );
        prism_render::apply_video_transition(outgoing, incoming, size, progress, kind, settings);
        return;
    }
    let Some(colour) = kind.dip_colour() else {
        blend_rgba(outgoing, incoming, progress);
        return;
    };
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let [from, to, _] = kind
        .video_weights(progress)
        .map(|share| (share * 256.0).round() as u32);
    let through = 256_u32.saturating_sub(from + to);
    let colour = [
        u32::from(colour[0]),
        u32::from(colour[1]),
        u32::from(colour[2]),
        255,
    ];
    for (pixel, inc) in outgoing.chunks_exact_mut(4).zip(incoming.chunks_exact(4)) {
        for channel in 0..4 {
            let mixed = (u32::from(pixel[channel]) * from
                + u32::from(inc[channel]) * to
                + colour[channel] * through
                + 128)
                >> 8;
            pixel[channel] = u8::try_from(mixed).unwrap_or(u8::MAX);
        }
    }
}

impl super::NativeExportRuntime {
    /// During playback inside a dissolve: requests the next frame from both
    /// clips' continuous decoders, blended. Returns whether the playhead is in
    /// a dissolve.
    pub(super) fn request_dissolve_while_playing(
        &self,
        project: &Project,
        sequence: &Sequence,
        target: &super::preview::ProgramPreviewTarget,
        time: RationalTime,
    ) -> bool {
        let path_of = |asset: &MediaAsset| {
            PathBuf::from(if self.use_proxy.get() && self.proxy_is_available(asset) {
                asset.proxy_path.as_deref().unwrap_or(&asset.source_path)
            } else {
                &asset.source_path
            })
        };
        let scale = project
            .sequence_canvas(sequence.id)
            .map_or(PreviewScale::FULL, |canvas| {
                PreviewScale::between(canvas, target.canvas)
            });
        let Some(dissolve) = dissolve_at(
            project,
            sequence,
            time,
            path_of,
            |asset| self.source_length_cached(&asset.source_path),
            self.frame_duration(),
            scale,
        ) else {
            return false;
        };
        if dissolve.animated_effects {
            self.program_preview.request_program_blend(
                dissolve.outgoing_path,
                dissolve.outgoing_time,
                ClipLook {
                    transform: dissolve.outgoing_transform,
                    effects: dissolve.outgoing_effects,
                    motion: None,
                },
                target.timeline_time,
                target.titles.clone(),
                target.canvas,
                Some(dissolve.blend),
            );
            return true;
        }
        // Both clips decode continuously and are blended frame by frame.
        self.program_preview.request_playback_blend(
            dissolve.outgoing_path,
            dissolve.outgoing_time,
            dissolve.outgoing_frame_rate,
            ClipLook {
                transform: dissolve.outgoing_static_transform,
                effects: dissolve.outgoing_effects,
                motion: dissolve
                    .outgoing_animated
                    .then_some(dissolve.outgoing_transform),
            },
            target.timeline_time,
            target.titles.clone(),
            target.canvas,
            Some(dissolve.blend),
        );
        true
    }

    /// Requests the paused Program frame for `target`: with `matte`, the top
    /// clip's matte; otherwise every visible layer stacked when there is
    /// more than one or a clip blends, or else the one clip, blending the
    /// outgoing and incoming clips inside a dissolve.
    /// During playback a held clip shows one still frame, decoded once per
    /// request like a paused frame; the last frame stays up meanwhile.
    pub(super) fn request_held_frame(&self, target: super::preview::ProgramPreviewTarget) {
        self.program_preview.request_program(
            target.path.clone(),
            target.source_time,
            target.evaluated_look(),
            target.timeline_time,
            target.titles,
            target.canvas,
        );
    }

    pub(super) fn request_paused_program(
        &self,
        project: &Project,
        sequence: &Sequence,
        target: super::preview::ProgramPreviewTarget,
        time: RationalTime,
        matte: bool,
    ) {
        let path_of = |asset: &MediaAsset| {
            PathBuf::from(if self.use_proxy.get() && self.proxy_is_available(asset) {
                asset.proxy_path.as_deref().unwrap_or(&asset.source_path)
            } else {
                &asset.source_path
            })
        };
        let layers = super::preview_layers::layers_at(
            project,
            sequence,
            time,
            path_of,
            |asset| self.source_length_cached(&asset.source_path),
            self.frame_duration(),
            PreviewScale::FULL,
        );
        if matte {
            // The top clip at the playhead, which is where a key usually is.
            if let Some(top) = layers.last() {
                self.program_preview.request_program_matte(
                    top.clone(),
                    target.timeline_time,
                    target.canvas,
                );
                return;
            }
        }
        if super::preview_layers::needs_stacking(&layers) {
            self.program_preview.request_program_layers(
                layers,
                target.timeline_time,
                target.titles,
                target.canvas,
            );
            return;
        }
        let dissolve = dissolve_at(
            project,
            sequence,
            time,
            path_of,
            |asset| self.source_length_cached(&asset.source_path),
            self.frame_duration(),
            PreviewScale::FULL,
        );
        if let Some(dissolve) = dissolve {
            self.program_preview.request_program_blend(
                dissolve.outgoing_path,
                dissolve.outgoing_time,
                ClipLook {
                    transform: dissolve.outgoing_transform,
                    effects: dissolve.outgoing_effects,
                    motion: None,
                },
                target.timeline_time,
                target.titles,
                target.canvas,
                Some(dissolve.blend),
            );
        } else {
            self.program_preview.request_program(
                target.path.clone(),
                target.source_time,
                target.evaluated_look(),
                target.timeline_time,
                target.titles,
                target.canvas,
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{blend_rgba, dissolve_at};
    use prism_commands::{Command, CommandEngine};
    use prism_core::{ClipId, MediaAssetId, SequenceId, TrackId, TransitionId};
    use prism_project::{Project, TrackKind, TransitionAlignment, TransitionKind};
    use prism_timeline::RationalTime;
    use std::path::PathBuf;

    type TestResult = Result<(), Box<dyn std::error::Error>>;

    fn s(seconds: i64) -> RationalTime {
        RationalTime::from_integer(seconds)
    }

    /// Two 2 s clips using whole 2 s files, cut at 2 s, with a 1 s dissolve.
    fn project(
        alignment: TransitionAlignment,
    ) -> Result<(Project, SequenceId), Box<dyn std::error::Error>> {
        let mut project = Project::new("Dissolve");
        let (red, blue, sequence, track) = (
            MediaAssetId::new(),
            MediaAssetId::new(),
            SequenceId::new(),
            TrackId::new(),
        );
        let (first, second) = (ClipId::new(), ClipId::new());
        let mut commands = vec![
            Command::ImportMedia {
                id: red,
                source_path: "/media/red.mp4".to_owned(),
            },
            Command::ImportMedia {
                id: blue,
                source_path: "/media/blue.mp4".to_owned(),
            },
            Command::CreateSequence {
                id: sequence,
                name: "Main".to_owned(),
            },
            Command::CreateTrack {
                sequence_id: sequence,
                id: track,
                kind: TrackKind::Video,
            },
        ];
        for (id, media, start, source) in [(first, red, 0, 0), (second, blue, 2, 1)] {
            commands.push(Command::InsertClip {
                sequence_id: sequence,
                track_id: track,
                id,
                media_id: media,
                timeline_start: s(start),
                source_start: s(source),
                source_duration: s(2),
            });
        }
        commands.push(Command::AddTransition {
            sequence_id: sequence,
            id: TransitionId::new(),
            outgoing_clip: first,
            incoming_clip: second,
            duration: s(1),
            alignment,
            kind: TransitionKind::Dissolve,
        });
        CommandEngine::execute_transaction(&mut project, "Build", commands)?;
        Ok((project, sequence))
    }

    #[test]
    fn a_frame_inside_a_dissolve_blends_both_clips_by_progress() -> TestResult {
        let (project, sequence_id) = project(TransitionAlignment::Centered)?;
        let sequence = project
            .sequences
            .get(&sequence_id)
            .ok_or("missing sequence")?;
        let frame = RationalTime::new(1, 30)?;
        let path = |asset: &prism_project::MediaAsset| PathBuf::from(&asset.source_path);
        // The red file is 2 s long; the blue one 3 s.
        let length = |asset: &prism_project::MediaAsset| {
            Some(if asset.source_path.contains("red") {
                s(2)
            } else {
                s(3)
            })
        };
        // Centred 1 s dissolve: 1.5 s to 2.5 s.
        assert!(
            dissolve_at(
                &project,
                sequence,
                RationalTime::new(7, 5)?,
                path,
                length,
                frame,
                super::PreviewScale::FULL,
            )
            .is_none()
        );
        let middle = dissolve_at(
            &project,
            sequence,
            s(2),
            path,
            length,
            frame,
            super::PreviewScale::FULL,
        )
        .ok_or("no dissolve at the cut")?;
        assert_eq!(middle.outgoing_path, PathBuf::from("/media/red.mp4"));
        assert_eq!(middle.blend.path, PathBuf::from("/media/blue.mp4"));
        assert!((middle.blend.weight - 0.5).abs() < 1e-6);
        // Red has no media after 2 s: held on its last frame.
        assert_eq!(middle.outgoing_time, s(2).checked_sub(frame)?);
        // Blue starts 1 s into its file, so half a second before the cut is 0.5 s.
        let early = dissolve_at(
            &project,
            sequence,
            RationalTime::new(3, 2)?,
            path,
            length,
            frame,
            super::PreviewScale::FULL,
        )
        .ok_or("no dissolve")?;
        assert_eq!(early.blend.time, RationalTime::new(1, 2)?);
        assert!(early.blend.weight.abs() < 1e-6);
        assert!(
            dissolve_at(
                &project,
                sequence,
                RationalTime::new(5, 2)?,
                path,
                length,
                frame,
                super::PreviewScale::FULL,
            )
            .is_none()
        );
        Ok(())
    }

    #[test]
    fn a_re_timed_incoming_clip_reads_its_source_at_its_speed() -> TestResult {
        let (mut project, sequence_id) = project(TransitionAlignment::Centered)?;
        let (track_id, incoming) = {
            let track = &project.sequences[&sequence_id].tracks[0];
            (track.id, track.clips[1].id)
        };
        // Blue at 2x: source 1-3 s fills 2-3 s on the timeline.
        CommandEngine::execute_transaction(
            &mut project,
            "Speed",
            vec![Command::SetClipSpeed {
                sequence_id,
                track_id,
                clip_id: incoming,
                speed: s(2),
            }],
        )?;
        let sequence = &project.sequences[&sequence_id];
        let frame = RationalTime::new(1, 30)?;
        let path = |asset: &prism_project::MediaAsset| PathBuf::from(&asset.source_path);
        let length = |_: &prism_project::MediaAsset| Some(s(3));
        // Half a second before the cut is a whole second of blue's source.
        let early = dissolve_at(
            &project,
            sequence,
            RationalTime::new(3, 2)?,
            path,
            length,
            frame,
            super::PreviewScale::FULL,
        )
        .ok_or("no dissolve")?;
        assert_eq!(early.blend.time, RationalTime::ZERO);
        let late = dissolve_at(
            &project,
            sequence,
            RationalTime::new(9, 4)?,
            path,
            length,
            frame,
            super::PreviewScale::FULL,
        )
        .ok_or("no dissolve")?;
        assert_eq!(late.blend.time, RationalTime::new(3, 2)?);
        // Blue's decoder steps through its source at 15 fps; red's at 30.
        assert_eq!(late.blend.frame_rate, s(15));
        assert_eq!(late.outgoing_frame_rate, s(30));
        Ok(())
    }

    #[test]
    fn blending_mixes_pixels_by_weight() {
        let mut red = vec![255, 0, 0, 255];
        blend_rgba(&mut red, &[0, 0, 255, 255], 0.5);
        assert_eq!(red, vec![128, 0, 128, 255]);
        let mut unchanged = vec![10, 20, 30, 255];
        blend_rgba(&mut unchanged, &[200, 200, 200, 255], 0.0);
        assert_eq!(unchanged, vec![10, 20, 30, 255]);
    }

    #[test]
    fn dips_pass_through_their_colour() {
        use super::transition_rgba;
        use prism_project::TransitionKind;
        let mix = |kind, progress| {
            let mut frame = vec![200, 100, 50, 255];
            transition_rgba(
                &mut frame,
                &[20, 40, 240, 255],
                (1, 1),
                progress,
                (kind, prism_project::TransitionSettings::default()),
            );
            frame
        };
        // A dissolve is the plain blend.
        assert_eq!(mix(TransitionKind::Dissolve, 0.5), vec![110, 70, 145, 255]);
        // Ends are the clips; the middle is mostly the colour (0.66 of it,
        // as xfade's fadeblack and fadewhite give).
        assert_eq!(
            mix(TransitionKind::DipToBlack, 0.0),
            vec![200, 100, 50, 255]
        );
        assert_eq!(mix(TransitionKind::DipToBlack, 1.0), vec![20, 40, 240, 255]);
        let black = mix(TransitionKind::DipToBlack, 0.5);
        assert!(black[..3].iter().all(|&value| value < 85), "{black:?}");
        assert_eq!(black[3], 255, "alpha stays opaque");
        let white = mix(TransitionKind::DipToWhite, 0.5);
        assert!(white[..3].iter().all(|&value| value > 170), "{white:?}");
        // Halfway through, nothing of the outgoing clip is left: blue is
        // 0.34 (88/256 in the integer mix) of the incoming 240 over black.
        assert_eq!(black[2], 83);
    }
}
