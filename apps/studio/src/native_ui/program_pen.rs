//! Drawing a path mask on the Program monitor (`docs/QUESTIONS.md`,
//! "Masks", step 7). With a video clip selected and the playhead paused on
//! it, Draw Mask lets a path be drawn point by point over the picture: a
//! click places a corner, a drag pulls a curve. Finishing adds a Path Mask
//! with that shape, or replaces the shape of the clip's Path Mask, as one
//! undoable edit.
//!
//! Points are in fractions of the fitted picture, as the effect stores
//! them; [`super::program_mask::PictureMap`] places them on screen.

use super::effects_ui::{first_sequence, set};
use super::program_mask::PictureMap;
use super::program_path_mask::clamped;
use super::{NativeExportRuntime, PrismStudio};
use prism_commands::ClipRef;
use prism_project::{
    MAX_MASK_POINTS, MIN_MASK_POINTS, MaskPoint, PATH_MASK_SETTINGS, VIDEO_EFFECTS, VideoEffect,
    VideoEffectKind,
};

/// Where a drawn path goes.
#[derive(Clone, Debug)]
pub(super) struct PenTarget {
    pub(super) clip: ClipRef,
    pub(super) map: PictureMap,
    /// The clip's Path Mask whose shape a drawing replaces; `None` adds one.
    pub(super) path: Option<usize>,
    /// That Path Mask's points are keyframed, so its number of points
    /// cannot change and it cannot be redrawn.
    pub(super) keyframed: bool,
    /// That Path Mask holds several shapes, which a drawing of one would
    /// replace; it is not redrawn.
    pub(super) several: bool,
}

impl PenTarget {
    /// Why the target cannot be drawn on, if it cannot.
    #[must_use]
    pub(super) fn refusal(&self) -> Option<&'static str> {
        if self.keyframed {
            Some("The path's points are keyframed, so it cannot be redrawn")
        } else if self.several {
            Some("The mask has several shapes, so it is not redrawn as one")
        } else {
            None
        }
    }
}

/// A corner point at `at`.
#[must_use]
pub(super) fn corner_at(at: (f64, f64)) -> MaskPoint {
    #[allow(clippy::cast_possible_truncation)]
    MaskPoint::corner(at.0 as f32, at.1 as f32)
}

/// A smooth point at `at` whose out handle reaches `pulled` and whose in
/// handle mirrors it, as a drag from `at` to `pulled` draws it.
#[must_use]
pub(super) fn pulled_point(at: (f64, f64), pulled: (f64, f64)) -> MaskPoint {
    let mut point = corner_at(at);
    #[allow(clippy::cast_possible_truncation)]
    let (x, y) = ((pulled.0 - at.0) as f32, (pulled.1 - at.1) as f32);
    (point.out_x, point.out_y) = (x, y);
    (point.in_x, point.in_y) = (-x, -y);
    point
}

/// A new Path Mask through `points`, with the edge settings a Path Mask
/// added from Effects starts with.
fn new_path_mask(points: &[MaskPoint]) -> Option<VideoEffectKind> {
    let defaults = VIDEO_EFFECTS
        .iter()
        .find(|kind| matches!(kind, VideoEffectKind::PathMask { .. }))?
        .values();
    let values: Vec<f32> = defaults
        .iter()
        .take(PATH_MASK_SETTINGS)
        .copied()
        .chain(clamped(points).iter().flat_map(|point| point.values()))
        .collect();
    VideoEffectKind::path_mask_from_values(&values).filter(VideoEffectKind::is_valid)
}

impl NativeExportRuntime {
    /// Where a path drawn now would go: the selected video clip under the
    /// paused playhead, once its frame size is known.
    pub(super) fn pen_target(&self, ui: &PrismStudio) -> Option<PenTarget> {
        if let Some(target) = self.mask_target(ui)
            && let VideoEffectKind::PathMask { shapes, .. } = target.kind
        {
            return Some(PenTarget {
                several: shapes.len() > 1,
                clip: target.clip,
                map: target.map,
                path: Some(target.effect),
                keyframed: target
                    .keyed
                    .iter()
                    .any(|setting| *setting >= PATH_MASK_SETTINGS),
            });
        }
        let (clip, map) = self.selected_clip_picture(ui)?;
        Some(PenTarget {
            clip,
            map,
            path: None,
            keyframed: false,
            several: false,
        })
    }

    /// Saves a drawn path as one undoable "Draw mask" edit: the shape of
    /// the target's Path Mask, or a new Path Mask at the end of the clip's
    /// effects, which is then selected.
    pub(super) fn apply_drawn_path(
        &self,
        ui: &PrismStudio,
        target: &PenTarget,
        points: &[MaskPoint],
    ) -> Result<(), String> {
        if !(MIN_MASK_POINTS..=MAX_MASK_POINTS).contains(&points.len()) {
            return Err(format!(
                "A path mask needs {MIN_MASK_POINTS} to {MAX_MASK_POINTS} points"
            ));
        }
        if let Some(effect) = target.path {
            if let Some(refusal) = target.refusal() {
                return Err(refusal.into());
            }
            let points = clamped(points);
            return self.save_mask_values(
                ui,
                (target.clip, effect),
                |shown| {
                    shown
                        .iter()
                        .take(PATH_MASK_SETTINGS)
                        .copied()
                        .chain(points.iter().flat_map(|point| point.values()))
                        .collect()
                },
                "Draw mask",
            );
        }
        let kind = new_path_mask(points).ok_or("The drawn path is not a valid mask")?;
        let (command, index) = {
            let project = self.project.borrow();
            let project = project.as_ref().ok_or("Open a project first")?;
            let sequence_id = first_sequence(project)?;
            let mut effects = project.clip_effects(target.clip.clip_id).to_vec();
            effects.push(VideoEffect::new(kind));
            let index = i32::try_from(effects.len() - 1).map_err(|error| error.to_string())?;
            (set(sequence_id, target.clip, effects), index)
        };
        self.commit(ui, command, "Draw mask")?;
        ui.set_selected_effect(index);
        self.update_inspector(ui);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::{corner_at, new_path_mask, pulled_point};
    use prism_project::{MaskPoint, VideoEffectKind};

    #[test]
    fn a_drag_pulls_mirrored_handles() {
        let point = pulled_point((0.5, 0.25), (0.75, 0.5));
        assert_eq!((point.x, point.y), (0.5, 0.25));
        assert_eq!((point.out_x, point.out_y), (0.25, 0.25));
        assert_eq!((point.in_x, point.in_y), (-0.25, -0.25));
        assert_eq!(corner_at((0.1, 0.2)), MaskPoint::corner(0.1, 0.2));
    }

    #[test]
    fn a_drawn_path_becomes_a_new_path_mask() {
        let points = [
            corner_at((0.2, 0.2)),
            pulled_point((0.8, 0.3), (0.9, 0.5)),
            corner_at((0.4, 0.9)),
        ];
        let Some(VideoEffectKind::PathMask {
            points: stored,
            count,
            feather,
            ..
        }) = new_path_mask(&points)
        else {
            panic!("a path mask");
        };
        assert_eq!(count, 3);
        assert_eq!(stored[..3], points);
        assert!(feather > 0.0, "the usual soft edge");
        assert!(new_path_mask(&points[..2]).is_none(), "too few points");
    }
}
