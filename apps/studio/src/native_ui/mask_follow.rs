//! Following a tracked mask (`docs/QUESTIONS.md`, "Masks, step 12"): the
//! selected clip's position is keyframed to move with the tracked mask on
//! the nearest clip beneath it, so a label, sticker or blur layer stays on
//! the object. Where the clip sits relative to the object at the playhead
//! is kept. One undoable step.

use super::PictureMap;
use crate::native_ui::active_sequence::ActiveSequence as _;
use crate::native_ui::effects_ui::{first_sequence, is_video};
use crate::native_ui::mask_tracking::mask_centre;
use crate::native_ui::{NativeExportRuntime, PrismStudio, selection};
use prism_commands::{ClipRef, Command};
use prism_project::{AnimatedProperty, Clip, KeyframeInterpolation, Project, VideoEffectKind};
use prism_timeline::RationalTime;
use std::collections::BTreeSet;

/// The tracked mask a clip follows: the clip that has it and its place in
/// that clip's effects.
struct Leader<'a> {
    clip: &'a Clip,
    effect: usize,
}

/// The nearest clip on a lower video track that overlaps `follower` and
/// has a mask with keyframes.
fn leader<'a>(project: &'a Project, follower: ClipRef, clip: &Clip) -> Option<Leader<'a>> {
    let sequence = project
        .active_sequence_key()
        .and_then(|id| project.sequences.get(id))?;
    let below = sequence
        .tracks
        .iter()
        .position(|track| track.id == follower.track_id)?;
    let (start, end) = (clip.timeline_start, clip.timeline_end().ok()?);
    sequence.tracks[..below]
        .iter()
        .rev()
        .filter(|track| track.kind == prism_project::TrackKind::Video)
        .flat_map(|track| &track.clips)
        .filter(|other| {
            other.timeline_start < end
                && other
                    .timeline_end()
                    .is_ok_and(|other_end| other_end > start)
        })
        .find_map(|other| {
            let keyed: BTreeSet<u8> = project
                .clip_keyframes(other.id)
                .iter()
                .filter_map(|key| match key.property {
                    AnimatedProperty::Effect { effect, .. } => Some(effect),
                    _ => None,
                })
                .collect();
            let effect =
                project
                    .clip_effects(other.id)
                    .iter()
                    .enumerate()
                    .position(|(index, effect)| {
                        effect.enabled
                            && matches!(
                                effect.kind,
                                VideoEffectKind::Mask { .. } | VideoEffectKind::PathMask { .. }
                            )
                            && u8::try_from(index).is_ok_and(|index| keyed.contains(&index))
                    })?;
            Some(Leader {
                clip: other,
                effect,
            })
        })
}

impl NativeExportRuntime {
    /// Where the leader's mask centre is on the sequence frame at sequence
    /// time `time`.
    fn mask_point(
        &self,
        project: &Project,
        leader: &Leader<'_>,
        time: RationalTime,
    ) -> Option<(f64, f64)> {
        let local = time.checked_sub(leader.clip.timeline_start).ok()?;
        let kind = project
            .evaluate_clip_effects(leader.clip, local)
            .get(leader.effect)?
            .kind;
        let (u, v) = mask_centre(&kind)?;
        let sequence_id = first_sequence(project).ok()?;
        let map = PictureMap::new(
            self.frame_size(project, project.media.get(&leader.clip.media_id)?)?,
            project.sequence_canvas(sequence_id)?,
            project.evaluate_clip_transform(leader.clip, local),
        )?;
        Some(map.to_canvas(u, v))
    }

    /// The commands that keyframe `follower`'s position onto the leader's
    /// tracked mask, and how many times were keyed.
    fn follow_commands(
        &self,
        project: &Project,
        ui: &PrismStudio,
    ) -> Result<(Vec<Command>, usize), String> {
        let sequence_id = first_sequence(project)?;
        let follower = selection::clip_at(project, ui.get_selected_clip_index())
            .filter(|clip| is_video(project, sequence_id, *clip))
            .ok_or("Select the clip that should follow")?;
        let clip = project
            .sequences
            .get(&sequence_id)
            .and_then(|sequence| {
                sequence
                    .tracks
                    .iter()
                    .find(|track| track.id == follower.track_id)
            })
            .and_then(|track| track.clips.iter().find(|clip| clip.id == follower.clip_id))
            .ok_or("Select the clip that should follow")?;
        let leader = leader(project, follower, clip).ok_or(
            "No tracked mask beneath this clip: track a mask on a clip on a lower track first",
        )?;
        let end = clip.timeline_end().map_err(|error| error.to_string())?;
        let position = u8::try_from(leader.effect).map_err(|_| "Too many effects")?;
        let times: BTreeSet<RationalTime> = project
            .clip_keyframes(leader.clip.id)
            .iter()
            .filter(|key| matches!(key.property, AnimatedProperty::Effect { effect, .. } if effect == position))
            .filter_map(|key| leader.clip.timeline_start.checked_add(key.time).ok())
            .filter(|time| *time >= clip.timeline_start && *time < end)
            .collect();
        let (Some(&first), Some(&last)) = (times.first(), times.last()) else {
            return Err(
                "The tracked mask has no keyframes while this clip is on screen".to_owned(),
            );
        };
        // Keep where the clip sits relative to the object at the playhead,
        // or at the first tracked frame when the playhead is elsewhere.
        let playhead = self.playhead.get();
        let anchor_time = if playhead >= first && playhead <= last {
            playhead
        } else {
            first
        };
        let at = |time: RationalTime| {
            time.checked_sub(clip.timeline_start)
                .map_err(|error| error.to_string())
        };
        let now = project.evaluate_clip_transform(clip, at(anchor_time)?);
        let object = self
            .mask_point(project, &leader, anchor_time)
            .ok_or("The mask's picture size is not known yet; try again in a moment")?;
        let offset = (
            f64::from(now.position_x) - object.0,
            f64::from(now.position_y) - object.1,
        );
        let (first_local, last_local) = (at(first)?, at(last)?);
        let mut commands: Vec<Command> = project
            .clip_keyframes(clip.id)
            .iter()
            .filter(|key| {
                matches!(
                    key.property,
                    AnimatedProperty::PositionX | AnimatedProperty::PositionY
                )
            })
            .filter(|key| key.time >= first_local && key.time <= last_local)
            .map(|key| Command::DeleteClipKeyframe {
                sequence_id,
                track_id: follower.track_id,
                clip_id: follower.clip_id,
                property: key.property,
                time: key.time,
            })
            .collect();
        for time in &times {
            let (x, y) = self
                .mask_point(project, &leader, *time)
                .ok_or("The mask could not be placed")?;
            for (property, value) in [
                (AnimatedProperty::PositionX, x + offset.0),
                (AnimatedProperty::PositionY, y + offset.1),
            ] {
                #[allow(clippy::cast_possible_truncation)]
                commands.push(Command::SetClipKeyframe {
                    sequence_id,
                    track_id: follower.track_id,
                    clip_id: follower.clip_id,
                    property,
                    time: at(*time)?,
                    value: value as f32,
                    interpolation: KeyframeInterpolation::Linear,
                });
            }
        }
        Ok((commands, times.len()))
    }

    /// Keyframes the selected clip's position to follow the tracked mask
    /// beneath it, as one undoable step.
    pub(in crate::native_ui) fn follow_mask(&self, ui: &PrismStudio) -> Result<(), String> {
        let (commands, count) = {
            let project = self.project.borrow();
            self.follow_commands(project.as_ref().ok_or("Open a project first")?, ui)?
        };
        self.commit_commands(ui, commands, "Follow mask")?;
        self.update_inspector(ui);
        ui.set_feedback(format!("The clip follows the tracked mask ({count} keyframes)").into());
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use prism_commands::CommandEngine;
    use prism_core::{ClipId, MediaAssetId, SequenceId, TrackId};
    use prism_project::{SequenceCanvas, TrackKind, VideoEffect};

    type TestResult = Result<(), Box<dyn std::error::Error>>;

    /// A masked clip on V1 whose mask moves from a quarter to three
    /// quarters across in its first second, and a clip on V2 over it.
    fn project() -> Result<(Project, ClipId, ClipId), Box<dyn std::error::Error>> {
        let mut project = Project::new("Follow");
        let (media_id, sequence_id) = (MediaAssetId::new(), SequenceId::new());
        let (lower, upper) = (TrackId::new(), TrackId::new());
        let (masked, follower) = (ClipId::new(), ClipId::new());
        let mut commands = vec![
            Command::ImportMedia {
                id: media_id,
                source_path: "follow.mp4".to_owned(),
            },
            Command::CreateSequence {
                id: sequence_id,
                name: "Main".to_owned(),
            },
        ];
        for (track, clip) in [(lower, masked), (upper, follower)] {
            commands.push(Command::CreateTrack {
                sequence_id,
                id: track,
                kind: TrackKind::Video,
            });
            commands.push(Command::InsertClip {
                sequence_id,
                track_id: track,
                id: clip,
                media_id,
                timeline_start: RationalTime::ZERO,
                source_start: RationalTime::ZERO,
                source_duration: RationalTime::from_integer(2),
            });
        }
        let mask = VideoEffectKind::Mask {
            center_x: 0.25,
            center_y: 0.5,
            width: 0.2,
            height: 0.2,
            roundness: 1.0,
            feather: 0.1,
            invert: 0.0,
        };
        commands.push(Command::SetClipEffects {
            sequence_id,
            track_id: lower,
            clip_id: masked,
            effects: vec![VideoEffect::new(mask)],
        });
        for (seconds, x) in [(0, 0.25), (1, 0.75)] {
            commands.push(Command::SetClipKeyframe {
                sequence_id,
                track_id: lower,
                clip_id: masked,
                property: AnimatedProperty::Effect {
                    effect: 0,
                    setting: 0,
                },
                time: RationalTime::from_integer(seconds),
                value: x,
                interpolation: KeyframeInterpolation::Linear,
            });
        }
        CommandEngine::execute_transaction(&mut project, "Follow", commands)?;
        project.set_sequence_canvas(sequence_id, SequenceCanvas::new(1920, 1080)?)?;
        Ok((project, masked, follower))
    }

    fn position_keys(runtime: &NativeExportRuntime, clip: ClipId) -> Vec<(f64, f32)> {
        let project = runtime.project.borrow();
        project.as_ref().map_or_else(Vec::new, |project| {
            project
                .clip_keyframes(clip)
                .iter()
                .filter(|key| key.property == AnimatedProperty::PositionX)
                .map(|key| (key.time.as_seconds_f64(), key.value))
                .collect()
        })
    }

    #[test]
    fn a_clip_follows_the_tracked_mask_beneath_it() -> TestResult {
        let (project, masked, follower) = project()?;
        let ui = PrismStudio::new()?;
        let index = (0..4)
            .find(|index| {
                selection::clip_at(&project, *index).is_some_and(|clip| clip.clip_id == follower)
            })
            .ok_or("no follower")?;
        let masked_index = (0..4)
            .find(|index| {
                selection::clip_at(&project, *index).is_some_and(|clip| clip.clip_id == masked)
            })
            .ok_or("no masked clip")?;
        let path = std::env::temp_dir().join(format!(
            "prism-follow-{}-{}.prism",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)?
                .as_nanos()
        ));
        prism_persistence::save_atomic(&project, &path)?;
        let runtime = NativeExportRuntime::new(Some(project), Some(path.clone()));
        runtime
            .frame_sizes
            .borrow_mut()
            .sizes
            .insert("follow.mp4".to_owned(), Some((1920, 1080)));

        // The masked clip itself has nothing beneath it to follow.
        ui.set_selected_clip_index(masked_index);
        assert!(runtime.follow_mask(&ui).is_err());

        ui.set_selected_clip_index(index);
        let depth = runtime.undo.borrow().len();
        runtime.follow_mask(&ui)?;
        assert_eq!(runtime.undo.borrow().len(), depth + 1);
        // Half the frame's width to the right in one second, starting where
        // the clip was.
        assert_eq!(
            position_keys(&runtime, follower),
            [(0.0, 0.0), (1.0, 960.0)]
        );
        assert!(
            ui.get_feedback().contains("2 keyframes"),
            "{}",
            ui.get_feedback()
        );
        // Following again replaces the keyframes rather than adding to them.
        runtime.follow_mask(&ui)?;
        assert_eq!(
            position_keys(&runtime, follower),
            [(0.0, 0.0), (1.0, 960.0)]
        );
        Ok(())
    }
}
