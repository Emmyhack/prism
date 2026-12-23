//! Animating masks on the Program monitor (`docs/QUESTIONS.md`, "Masks",
//! step 5). An edit on the monitor changes each of the mask's settings the
//! way it is stored: a setting with keyframes gets a keyframe at the
//! playhead (replacing one already there), and a setting without keyframes
//! has its value changed. Both kinds of change are saved as one undoable
//! edit, so a track can be corrected by hand frame by frame.

use super::effects_ui::{first_sequence, set};
use super::{NativeExportRuntime, PrismStudio};
use prism_commands::{ClipRef, Command};
use prism_core::SequenceId;
use prism_project::{
    AnimatedProperty, KeyframeInterpolation, PATH_MASK_SETTINGS, Project, VideoEffectKind,
};
use prism_timeline::RationalTime;
use std::collections::BTreeSet;

/// Smallest change that counts as an edit.
const UNCHANGED: f32 = 1e-6;

/// The commands that give mask `effect` on `clip` the `values` (as
/// [`VideoEffectKind::values`] lists them) at clip-local `time`.
///
/// # Errors
///
/// Refuses when the mask is gone, when the values are out of range, and
/// when a path mask's points are keyframed and the edit adds or removes a
/// point, since keyframes name points by their place in the path.
pub(super) fn mask_edit_commands(
    project: &Project,
    sequence_id: SequenceId,
    clip: ClipRef,
    effect: usize,
    time: RationalTime,
    values: &[f32],
) -> Result<Vec<Command>, String> {
    let gone = || "The mask is no longer on the clip".to_owned();
    let found = project
        .sequences
        .get(&sequence_id)
        .and_then(|sequence| {
            sequence
                .tracks
                .iter()
                .flat_map(|track| &track.clips)
                .find(|found| found.id == clip.clip_id)
        })
        .ok_or_else(gone)?;
    let mut effects = project.clip_effects(clip.clip_id).to_vec();
    let stored = effects.get(effect).ok_or_else(gone)?.kind;
    let shown = project
        .evaluate_clip_effects(found, time)
        .get(effect)
        .ok_or_else(gone)?
        .kind;
    let position = u8::try_from(effect).map_err(|_| gone())?;
    let keyframes = project.clip_keyframes(clip.clip_id);
    let keyed: BTreeSet<usize> = keyframes
        .iter()
        .filter_map(|keyframe| match keyframe.property {
            AnimatedProperty::Effect { effect, setting } if effect == position => {
                Some(usize::from(setting))
            }
            _ => None,
        })
        .collect();
    let mut stored_values = stored.values();
    if values.len() != stored_values.len() {
        // Only a path mask's point count changes. A path of several
        // shapes keeps its points: which belong to which shape would shift.
        if matches!(stored, VideoEffectKind::PathMask { shapes, .. } if shapes.len() > 1) {
            return Err("A mask of several shapes keeps its number of points".to_owned());
        }
        if keyed.iter().any(|setting| *setting >= PATH_MASK_SETTINGS) {
            return Err(
                "The path's points are keyframed, so points cannot be added or removed".to_owned(),
            );
        }
        let mut changed = stored_values
            .get(..PATH_MASK_SETTINGS)
            .ok_or_else(gone)?
            .to_vec();
        changed.extend(values.get(PATH_MASK_SETTINGS..).ok_or_else(gone)?);
        let kind = VideoEffectKind::path_mask_from_values(&changed)
            .filter(VideoEffectKind::is_valid)
            .ok_or("A path mask has 3 to 16 points, within the picture's reach")?;
        effects[effect].kind = kind;
        return Ok(vec![set(sequence_id, clip, effects)]);
    }
    let shown_values = shown.values();
    let mut commands = Vec::new();
    let mut static_changed = false;
    for (setting, (&value, &before)) in values.iter().zip(&shown_values).enumerate() {
        if (value - before).abs() <= UNCHANGED {
            continue;
        }
        if keyed.contains(&setting) {
            let setting = u8::try_from(setting).map_err(|_| gone())?;
            let property = AnimatedProperty::Effect {
                effect: position,
                setting,
            };
            // A keyframe already here keeps its easing.
            let interpolation = keyframes
                .iter()
                .find(|keyframe| keyframe.property == property && keyframe.time == time)
                .map_or(KeyframeInterpolation::Linear, |keyframe| {
                    keyframe.interpolation
                });
            commands.push(Command::SetClipKeyframe {
                sequence_id,
                track_id: clip.track_id,
                clip_id: clip.clip_id,
                property,
                time,
                value,
                interpolation,
            });
        } else {
            stored_values[setting] = value;
            static_changed = true;
        }
    }
    if static_changed {
        let kind = stored
            .with_values(&stored_values)
            .filter(VideoEffectKind::is_valid)
            .ok_or("Those mask values are out of range")?;
        effects[effect].kind = kind;
        commands.insert(0, set(sequence_id, clip, effects));
    }
    Ok(commands)
}

impl NativeExportRuntime {
    /// Gives mask `effect` on `clip` the values `edit` makes from the ones
    /// the playhead shows, as one undoable edit named `label`.
    pub(super) fn save_mask_values(
        &self,
        ui: &PrismStudio,
        (clip, effect): (ClipRef, usize),
        edit: impl FnOnce(&[f32]) -> Vec<f32>,
        label: &str,
    ) -> Result<(), String> {
        let commands = {
            let project = self.project.borrow();
            let project = project.as_ref().ok_or("Open a project first")?;
            let sequence_id = first_sequence(project)?;
            let found = project.sequences[&sequence_id]
                .tracks
                .iter()
                .flat_map(|track| &track.clips)
                .find(|found| found.id == clip.clip_id)
                .ok_or("The clip is no longer in the sequence")?;
            let time = self
                .playhead
                .get()
                .checked_sub(found.timeline_start)
                .map_err(|error| error.to_string())?;
            let shown = project
                .evaluate_clip_effects(found, time)
                .get(effect)
                .map(|shown| shown.kind.values())
                .ok_or("The mask is no longer on the clip")?;
            mask_edit_commands(project, sequence_id, clip, effect, time, &edit(&shown))?
        };
        if commands.is_empty() {
            return Ok(());
        }
        let result = self.commit_commands(ui, commands, label);
        self.update_inspector(ui);
        result
    }
}

#[cfg(test)]
mod tests {
    use super::mask_edit_commands;
    use prism_commands::{ClipRef, Command};
    use prism_core::{ClipId, MediaAssetId, SequenceId, TrackId};
    use prism_project::{
        AnimatedProperty, Clip, ClipTransform, DEFAULT_PATH_POINTS, KeyframeInterpolation,
        MediaAsset, NORMAL_SPEED, Project, PropertyKeyframe, Sequence, Track, TrackKind,
        VideoEffect, VideoEffectKind,
    };
    use prism_timeline::RationalTime;

    type TestResult = Result<(), Box<dyn std::error::Error>>;

    /// A one-clip project whose clip carries `kind`, keyed on `keyed`
    /// settings (0.2 at the start, 0.8 at two seconds).
    fn fixture(
        kind: &VideoEffectKind,
        keyed: &[u8],
    ) -> Result<(Project, SequenceId, ClipRef), Box<dyn std::error::Error>> {
        let (media, sequence_id, track_id, clip_id) = (
            MediaAssetId::new(),
            SequenceId::new(),
            TrackId::new(),
            ClipId::new(),
        );
        let mut project = Project::new("Masks");
        project.media.insert(
            media,
            MediaAsset {
                id: media,
                source_path: "clip.mp4".to_owned(),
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
                        id: clip_id,
                        media_id: media,
                        timeline_start: RationalTime::ZERO,
                        source_start: RationalTime::ZERO,
                        source_duration: RationalTime::from_integer(4),
                        speed: NORMAL_SPEED,
                        transform: ClipTransform::default(),
                    }],
                    locked: false,
                    visible: true,
                    muted: false,
                }],
            },
        );
        project.set_clip_effects(clip_id, vec![VideoEffect::new(*kind)]);
        let keyframes = keyed
            .iter()
            .flat_map(|&setting| {
                [(0, 0.2), (2, 0.8)].map(|(seconds, value)| PropertyKeyframe {
                    property: AnimatedProperty::Effect { effect: 0, setting },
                    time: RationalTime::from_integer(seconds),
                    value,
                    interpolation: KeyframeInterpolation::Linear,
                })
            })
            .collect();
        project.set_clip_keyframes(clip_id, keyframes);
        project.validate()?;
        Ok((project, sequence_id, ClipRef { track_id, clip_id }))
    }

    fn ellipse() -> VideoEffectKind {
        VideoEffectKind::Mask {
            center_x: 0.5,
            center_y: 0.5,
            width: 0.5,
            height: 0.5,
            roundness: 1.0,
            feather: 0.1,
            invert: 0.0,
        }
    }

    #[test]
    fn keyed_settings_get_a_keyframe_and_the_rest_a_new_value() -> TestResult {
        // The centre is keyed; width and height are not.
        let (project, sequence_id, clip) = fixture(&ellipse(), &[0, 1])?;
        let time = RationalTime::from_integer(1);
        // At one second the centre shows (0.5, 0.5), halfway between keys.
        let values = [0.6, 0.5, 0.7, 0.5, 1.0, 0.1, 0.0];
        let commands = mask_edit_commands(&project, sequence_id, clip, 0, time, &values)?;
        assert_eq!(commands.len(), 2, "the stored width, and one keyframe");
        let Command::SetClipEffects { effects, .. } = &commands[0] else {
            return Err("the stored values change first".into());
        };
        assert!(
            matches!(effects[0].kind, VideoEffectKind::Mask { width, center_x, .. }
            if (width - 0.7).abs() < 1e-6 && (center_x - 0.5).abs() < 1e-6)
        );
        assert!(matches!(
            commands[1],
            Command::SetClipKeyframe {
                property: AnimatedProperty::Effect { effect: 0, setting: 0 },
                value,
                time: at,
                ..
            } if (value - 0.6).abs() < 1e-6 && at == time
        ));
        // Nothing changed, nothing to do.
        let shown = [0.5, 0.5, 0.5, 0.5, 1.0, 0.1, 0.0];
        assert!(mask_edit_commands(&project, sequence_id, clip, 0, time, &shown)?.is_empty());
        Ok(())
    }

    #[test]
    fn keyed_points_cannot_be_added_or_removed() -> TestResult {
        let path =
            VideoEffectKind::path_mask(&DEFAULT_PATH_POINTS, 0.02, 0.0, 0.0).ok_or("no path")?;
        let fewer = prism_project::path_mask_values(&[0.02, 0.0, 0.0], &DEFAULT_PATH_POINTS[..3]);
        let time = RationalTime::from_integer(1);
        // Points keyed: refused.
        let (project, sequence_id, clip) = fixture(&path, &[3])?;
        assert!(mask_edit_commands(&project, sequence_id, clip, 0, time, &fewer).is_err());
        // Only invert keyed: the point goes, and the stored settings stay.
        let (project, sequence_id, clip) = fixture(&path, &[2])?;
        let commands = mask_edit_commands(&project, sequence_id, clip, 0, time, &fewer)?;
        let [Command::SetClipEffects { effects, .. }] = commands.as_slice() else {
            return Err("one stored change".into());
        };
        assert!(
            matches!(effects[0].kind, VideoEffectKind::PathMask { count: 3, feather, .. }
            if (feather - 0.02).abs() < 1e-6)
        );
        Ok(())
    }

    #[test]
    fn a_mask_of_several_shapes_keeps_its_points() -> TestResult {
        let points: Vec<prism_project::MaskPoint> = DEFAULT_PATH_POINTS
            .iter()
            .chain(&DEFAULT_PATH_POINTS[..3])
            .copied()
            .collect();
        let shapes = prism_project::MaskShapes::new(&[
            (4, prism_project::ShapeMode::Add),
            (3, prism_project::ShapeMode::Subtract),
        ])
        .ok_or("no shapes")?;
        let path = VideoEffectKind::path_mask_with_shapes(&points, shapes, (0.02, 0.0, 0.0))
            .ok_or("no path")?;
        let time = RationalTime::from_integer(1);
        let (project, sequence_id, clip) = fixture(&path, &[])?;
        let fewer = prism_project::path_mask_values(&[0.02, 0.0, 0.0], &points[..6]);
        assert!(mask_edit_commands(&project, sequence_id, clip, 0, time, &fewer).is_err());
        // Moving a point keeps the shapes.
        let mut moved = path.values();
        moved[3] = 0.9;
        let commands = mask_edit_commands(&project, sequence_id, clip, 0, time, &moved)?;
        let [Command::SetClipEffects { effects, .. }] = commands.as_slice() else {
            return Err("one stored change".into());
        };
        assert!(matches!(
            effects[0].kind,
            VideoEffectKind::PathMask { shapes: kept, .. } if kept == shapes
        ));
        Ok(())
    }
}
