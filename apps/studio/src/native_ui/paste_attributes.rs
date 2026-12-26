//! Edit › Paste Attributes: copies the copied clip's motion, keyframes,
//! speed (with a video clip's frame sampling, #565, or an audio clip's
//! Maintain Audio Pitch, #572), video effects and audio
//! fades onto the selected clips in one undoable step.
//!
//! Each selected clip takes its attributes from the first copied clip of the
//! same kind (video or audio); speed may come from either kind. Keyframes
//! replace the clip's own and keep their clip-local times, so a keyframe at
//! or past the end of a shorter clip is left out.

use super::{NativeExportRuntime, PrismStudio, selection};
use crate::native_ui::active_sequence::ActiveSequence as _;
use prism_commands::{AudioCommand, ClipRef, ClipboardClip, ClipboardPayload, Command};
use prism_core::SequenceId;
use prism_project::{AnimatedProperty, Clip, ClipFades, Project, PropertyKeyframe, TrackKind};
/// Which attributes to paste: one flag per independent dialog checkbox.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[allow(clippy::struct_excessive_bools)]
pub(super) struct Attributes {
    /// Position, scale, rotation and opacity (video clips).
    pub motion: bool,
    /// Animated properties, replacing the clip's own.
    pub keyframes: bool,
    /// Playback speed; the clip keeps its start and source range.
    pub speed: bool,
    /// Fade-in and fade-out lengths (audio clips).
    pub fades: bool,
    /// The video effect stack, replacing the target stack.
    pub effects: bool,
}

fn applies_to(property: AnimatedProperty, kind: TrackKind) -> bool {
    (property == AnimatedProperty::AudioGain) == (kind == TrackKind::Audio)
}

/// The commands that paste `chosen` attributes of `payload` onto `targets`.
pub(super) fn paste_attributes_commands(
    project: &Project,
    payload: &ClipboardPayload,
    targets: &[ClipRef],
    chosen: Attributes,
) -> Result<Vec<Command>, String> {
    let sequence = project.active_sequence().ok_or("Open a sequence first")?;
    let mut commands = Vec::new();
    for target in targets {
        let track = sequence
            .tracks
            .iter()
            .find(|track| track.id == target.track_id)
            .ok_or("Selected clip is no longer available")?;
        let clip = track
            .clips
            .iter()
            .find(|clip| clip.id == target.clip_id)
            .ok_or("Selected clip is no longer available")?;
        let same_kind = payload
            .clips
            .iter()
            .find(|copied| copied.track_kind == track.kind);
        let speed_source = same_kind.or_else(|| payload.clips.first());
        let target = Target {
            sequence_id: sequence.id,
            clip_ref: *target,
            clip,
            kind: track.kind,
        };
        let mut clip = clip_commands(project, &target, same_kind, speed_source, chosen)?;
        // After the speed change, before the clip's own keyframes and effects.
        let after_speed = usize::from(matches!(clip.first(), Some(Command::SetClipSpeed { .. })));
        if let Some(setting) = retime_command(project, &target, same_kind.filter(|_| chosen.speed))
        {
            clip.insert(after_speed, setting);
        }
        commands.extend(clip);
    }
    if commands.is_empty() {
        return Err("Nothing to paste: the selected clips already match".to_owned());
    }
    let luts = super::effects_ui::restore_effect_luts(
        project,
        &payload.luts,
        commands.iter().flat_map(|command| match command {
            Command::SetClipEffects { effects, .. } => effects.as_slice(),
            _ => &[],
        }),
    )?;
    Ok(luts.into_iter().chain(commands).collect())
}

struct Target<'a> {
    sequence_id: SequenceId,
    clip_ref: ClipRef,
    clip: &'a Clip,
    kind: TrackKind,
}

/// With speed, a video clip takes how its frames are made from the copied
/// video clip (#565).
/// With speed, how the clip is re-timed: a video clip's frame sampling
/// (#565) or an audio clip's Maintain Audio Pitch (#572), from `source` of
/// the same kind, when it differs.
fn retime_command(
    project: &Project,
    target: &Target<'_>,
    source: Option<&ClipboardClip>,
) -> Option<Command> {
    let source = source?;
    let (sequence_id, track_id) = (target.sequence_id, target.clip_ref.track_id);
    let clip_id = target.clip_ref.clip_id;
    if target.kind == TrackKind::Video {
        (source.frame_sampling != project.clip_frame_sampling(clip_id)).then_some(
            Command::SetClipFrameSampling {
                sequence_id,
                track_id,
                clip_id,
                sampling: source.frame_sampling,
            },
        )
    } else {
        (source.maintain_pitch != project.clip_maintains_pitch(clip_id)).then_some(
            Command::SetClipMaintainPitch {
                sequence_id,
                track_id,
                clip_id,
                maintain: source.maintain_pitch,
            },
        )
    }
}

fn clip_commands(
    project: &Project,
    target: &Target<'_>,
    same_kind: Option<&ClipboardClip>,
    speed_source: Option<&ClipboardClip>,
    chosen: Attributes,
) -> Result<Vec<Command>, String> {
    let &Target {
        sequence_id,
        clip_ref: ClipRef { track_id, clip_id },
        clip,
        kind,
    } = target;
    let mut commands = Vec::new();
    // Speed first: it changes the clip's length and rescales its keyframes.
    let mut speed = clip.speed;
    if chosen.speed
        && let Some(source) = speed_source
        && source.speed != clip.speed
    {
        speed = source.speed;
        commands.push(Command::SetClipSpeed {
            sequence_id,
            track_id,
            clip_id,
            speed,
        });
    }
    let length = Clip {
        speed,
        ..clip.clone()
    }
    .timeline_duration()
    .map_err(|e| e.to_string())?;
    let Some(source) = same_kind else {
        return Ok(commands);
    };
    if chosen.motion && kind == TrackKind::Video && source.transform != clip.transform {
        commands.push(Command::SetClipTransform {
            sequence_id,
            track_id,
            clip_id,
            transform: source.transform,
        });
    }
    if chosen.effects && kind == TrackKind::Video && source.effects != project.clip_effects(clip_id)
    {
        commands.push(super::effects_ui::set(
            sequence_id,
            target.clip_ref,
            source.effects.clone(),
        ));
    }
    // A speed change above has already rescaled the clip's own keyframes.
    let own = project
        .clip_keyframes(clip_id)
        .iter()
        .filter(|keyframe| applies_to(keyframe.property, kind))
        .map(|keyframe| {
            keyframe
                .time
                .checked_mul_ratio(clip.speed, speed)
                .map(|time| PropertyKeyframe { time, ..*keyframe })
                .map_err(|e| e.to_string())
        })
        .collect::<Result<Vec<_>, _>>()?;
    let copied: Vec<PropertyKeyframe> = source
        .keyframes
        .iter()
        .filter(|keyframe| applies_to(keyframe.property, kind) && keyframe.time < length)
        .copied()
        .collect();
    if chosen.keyframes && own != copied {
        for keyframe in &own {
            commands.push(Command::DeleteClipKeyframe {
                sequence_id,
                track_id,
                clip_id,
                property: keyframe.property,
                time: keyframe.time,
            });
        }
        for keyframe in &copied {
            commands.push(Command::SetClipKeyframe {
                sequence_id,
                track_id,
                clip_id,
                property: keyframe.property,
                time: keyframe.time,
                value: keyframe.value,
                interpolation: keyframe.interpolation,
            });
        }
    }
    if chosen.fades && kind == TrackKind::Audio && source.fades != project.clip_fades(clip_id) {
        let ClipFades { fade_in, fade_out } = source.fades;
        if fade_in.checked_add(fade_out).map_err(|e| e.to_string())? > length {
            return Err("The copied fades are longer than a selected clip".to_owned());
        }
        commands.push(Command::Audio(AudioCommand::SetClipFades {
            sequence_id,
            track_id,
            clip_id,
            fade_in,
            fade_out,
        }));
    }
    Ok(commands)
}

impl NativeExportRuntime {
    /// Edit › Paste Attributes: opens the dialog when something is copied.
    pub(super) fn open_paste_attributes(&self, ui: &PrismStudio) -> Result<(), String> {
        let copied = self
            .clipboard
            .borrow()
            .as_ref()
            .map_or(0, |payload| payload.clips.len());
        if copied == 0 {
            return Err("Copy a clip first, then select clips to paste its attributes onto".into());
        }
        if ui.get_selected_clip_index() < 0 {
            return Err("Select the clips to paste attributes onto".into());
        }
        ui.set_paste_attributes_open(true);
        Ok(())
    }

    /// Applies the Paste Attributes dialog to the selected clips.
    pub(super) fn apply_paste_attributes(&self, ui: &PrismStudio) -> Result<(), String> {
        let chosen = Attributes {
            motion: ui.get_paste_attributes_motion(),
            keyframes: ui.get_paste_attributes_keyframes(),
            speed: ui.get_paste_attributes_speed(),
            fades: ui.get_paste_attributes_fades(),
            effects: ui.get_paste_attributes_effects(),
        };
        let (commands, count) = {
            let project = self.project.borrow();
            let project = project.as_ref().ok_or("Open a project first")?;
            let clipboard = self.clipboard.borrow();
            let payload = clipboard.as_ref().ok_or("Copy a clip first")?;
            let targets = selection::group_or_clip(
                project,
                &ui.get_selected_clips(),
                ui.get_selected_clip_index(),
            )?;
            let count = targets.len();
            (
                paste_attributes_commands(project, payload, &targets, chosen)?,
                count,
            )
        };
        self.commit_commands(ui, commands, "Paste attributes")?;
        ui.set_paste_attributes_open(false);
        self.update_inspector(ui);
        ui.set_feedback(
            if count == 1 {
                "Pasted attributes onto 1 clip".to_owned()
            } else {
                format!("Pasted attributes onto {count} clips")
            }
            .into(),
        );
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use prism_commands::CommandEngine;
    use prism_project::{ClipTransform, KeyframeInterpolation};
    use prism_timeline::RationalTime;

    fn s(seconds: i64) -> RationalTime {
        RationalTime::from_integer(seconds)
    }

    const ALL: Attributes = Attributes {
        motion: true,
        keyframes: true,
        speed: true,
        fades: true,
        effects: true,
    };

    /// Two linked A/V pairs: 0-3 s (indexes 0 and 2) and 3-6 s (1 and 3).
    fn project() -> Result<Project, Box<dyn std::error::Error>> {
        let mut project = Project::new("Attributes");
        super::super::insert_stream_media_into_project(
            &mut project,
            std::path::Path::new("interview.mp4"),
            s(3),
            true,
            true,
            None,
        )?;
        let media_id = *project.media.keys().next().ok_or("missing media")?;
        let append =
            super::super::append_source_commands(&project, media_id, RationalTime::ZERO, s(3))?;
        CommandEngine::execute_transaction(&mut project, "Append", append)?;
        Ok(project)
    }

    fn refs(project: &Project) -> Vec<ClipRef> {
        project
            .sequences
            .values()
            .flat_map(|sequence| &sequence.tracks)
            .flat_map(|track| {
                track.clips.iter().map(move |clip| ClipRef {
                    track_id: track.id,
                    clip_id: clip.id,
                })
            })
            .collect()
    }

    fn run(
        project: &mut Project,
        commands: Vec<Command>,
    ) -> Result<(), Box<dyn std::error::Error>> {
        CommandEngine::execute_transaction(project, "Paste attributes", commands)?;
        Ok(())
    }

    #[test]
    fn pastes_motion_keyframes_and_fades_onto_matching_kinds()
    -> Result<(), Box<dyn std::error::Error>> {
        let mut project = project()?;
        let clips = refs(&project);
        let sequence_id = *project.active_sequence_key().ok_or("sequence")?;
        let scaled = ClipTransform {
            scale_x: 0.5,
            scale_y: 0.5,
            ..ClipTransform::default()
        };
        run(
            &mut project,
            vec![
                Command::SetClipTransform {
                    sequence_id,
                    track_id: clips[0].track_id,
                    clip_id: clips[0].clip_id,
                    transform: scaled,
                },
                Command::SetClipKeyframe {
                    sequence_id,
                    track_id: clips[0].track_id,
                    clip_id: clips[0].clip_id,
                    property: AnimatedProperty::Opacity,
                    time: s(1),
                    value: 0.25,
                    interpolation: KeyframeInterpolation::Linear,
                },
                Command::Audio(AudioCommand::SetClipFades {
                    sequence_id,
                    track_id: clips[2].track_id,
                    clip_id: clips[2].clip_id,
                    fade_in: s(1),
                    fade_out: RationalTime::ZERO,
                }),
            ],
        )?;
        // Copy the first pair, paste onto the second.
        let payload = super::super::clipboard::copy_refs(&project, &[clips[0], clips[2]])?;
        let targets = [clips[1], clips[3]];
        let commands = paste_attributes_commands(&project, &payload, &targets, ALL)?;
        run(&mut project, commands)?;
        let video = project.sequences[&sequence_id].tracks[0].clips[1].clone();
        assert_eq!(video.transform, scaled);
        let keyframes = project.clip_keyframes(video.id);
        assert_eq!(keyframes.len(), 1);
        assert_eq!(
            (keyframes[0].property, keyframes[0].time),
            (AnimatedProperty::Opacity, s(1))
        );
        assert_eq!(project.clip_fades(clips[3].clip_id).fade_in, s(1));
        assert_eq!(
            project.sequences[&sequence_id].tracks[1].clips[1].transform,
            ClipTransform::default(),
            "audio clips take no motion"
        );

        // Everything already matches now.
        let again = paste_attributes_commands(&project, &payload, &targets, ALL);
        assert!(again.is_err_and(|error| error.contains("already match")));
        Ok(())
    }

    #[test]
    fn effect_paste_replaces_the_stack_and_restores_unused_lut_references()
    -> Result<(), Box<dyn std::error::Error>> {
        use prism_project::{VideoEffect, VideoEffectKind};
        let mut project = project()?;
        let clips = refs(&project);
        let sequence = *project.active_sequence_key().ok_or("sequence")?;
        let lut = prism_core::LutId::new();
        let effects = vec![VideoEffect {
            enabled: false,
            kind: VideoEffectKind::Lut {
                lut,
                intensity: 1.0,
            },
            limits_next: false,
        }];
        let assign = |clip, effects| super::super::effects_ui::set(sequence, clip, effects);
        run(
            &mut project,
            vec![
                Command::AddLut {
                    id: lut,
                    source_path: "/looks/film.cube".into(),
                },
                assign(clips[0], effects.clone()),
                assign(
                    clips[1],
                    vec![VideoEffect::new(VideoEffectKind::BlackAndWhite)],
                ),
            ],
        )?;
        let payload = super::super::clipboard::copy_refs(&project, &[clips[0]])?;
        run(&mut project, vec![assign(clips[0], Vec::new())])?;
        assert!(project.lut_path(lut).is_none());
        let chosen = Attributes {
            effects: true,
            motion: false,
            keyframes: false,
            speed: false,
            fades: false,
        };
        let commands =
            paste_attributes_commands(&project, &payload, &[clips[1], clips[3]], chosen)?;
        run(&mut project, commands)?;
        assert_eq!(project.clip_effects(clips[1].clip_id), effects);
        assert!(project.clip_effects(clips[3].clip_id).is_empty());
        assert_eq!(project.lut_path(lut), Some("/looks/film.cube"));
        Ok(())
    }

    #[test]
    fn speed_and_only_the_chosen_attributes_are_pasted() -> Result<(), Box<dyn std::error::Error>> {
        let mut project = project()?;
        let clips = refs(&project);
        let sequence_id = *project.active_sequence_key().ok_or("sequence")?;
        // Copy the second pair at 200%; paste only speed onto the first,
        // whose own keyframe at 2 s rescales to 1 s with it.
        run(
            &mut project,
            vec![
                Command::SetClipKeyframe {
                    sequence_id,
                    track_id: clips[0].track_id,
                    clip_id: clips[0].clip_id,
                    property: AnimatedProperty::Opacity,
                    time: s(2),
                    value: 0.5,
                    interpolation: KeyframeInterpolation::Linear,
                },
                Command::SetClipSpeed {
                    sequence_id,
                    track_id: clips[1].track_id,
                    clip_id: clips[1].clip_id,
                    speed: s(2),
                },
                Command::SetClipFrameSampling {
                    sequence_id,
                    track_id: clips[1].track_id,
                    clip_id: clips[1].clip_id,
                    sampling: prism_project::FrameSampling::Blend,
                },
                Command::SetClipMaintainPitch {
                    sequence_id,
                    track_id: clips[3].track_id,
                    clip_id: clips[3].clip_id,
                    maintain: false,
                },
            ],
        )?;
        let payload = super::super::clipboard::copy_refs(&project, &[clips[1], clips[3]])?;
        let only_speed = Attributes {
            motion: false,
            keyframes: false,
            speed: true,
            fades: false,
            effects: false,
        };
        let commands =
            paste_attributes_commands(&project, &payload, &[clips[0], clips[2]], only_speed)?;
        run(&mut project, commands)?;
        let first = &project.sequences[&sequence_id].tracks[0].clips[0];
        assert_eq!(first.speed, s(2));
        assert_eq!(
            project.clip_frame_sampling(first.id),
            prism_project::FrameSampling::Blend,
            "frame sampling comes with speed"
        );
        assert!(
            !project.clip_maintains_pitch(clips[2].clip_id),
            "so does Maintain Audio Pitch"
        );
        assert_eq!(project.clip_keyframes(first.id)[0].time, s(1));

        // With keyframes too, the old (rescaled) keyframe is replaced by the
        // copied clip's, which has none.
        let commands = paste_attributes_commands(&project, &payload, &[clips[0]], ALL)?;
        run(&mut project, commands)?;
        assert!(project.clip_keyframes(clips[0].clip_id).is_empty());
        Ok(())
    }
}
