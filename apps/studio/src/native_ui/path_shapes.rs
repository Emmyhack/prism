//! Editing which points form which shapes of a path mask on the Program
//! monitor (`docs/QUESTIONS.md`, "Masks", step 11): adding and removing
//! points within a shape, adding a drawn shape, removing a shape and
//! changing a shape's mode. Each is one undoable edit that stores the
//! mask's points and shapes together.
//!
//! Shapes are worked on as a list of (number of points, mode), in order,
//! as [`MaskShapes::new`] takes them.

use super::effects_ui::{first_sequence, set};
use super::program_path_mask::{clamped, insert_point, remove_point};
use super::{NativeExportRuntime, PrismStudio};
use prism_commands::ClipRef;
use prism_project::{
    AnimatedProperty, MAX_MASK_POINTS, MAX_MASK_SHAPES, MIN_MASK_POINTS, MaskPoint, MaskShapes,
    PATH_MASK_SETTINGS, ShapeMode, VideoEffectKind,
};
use std::ops::Range;

/// A path's shapes: each one's number of points and mode, in order.
pub(super) type Shapes = Vec<(usize, ShapeMode)>;

/// `shapes` as a list.
#[must_use]
pub(super) fn shape_list(shapes: MaskShapes) -> Shapes {
    shapes
        .shapes()
        .into_iter()
        .map(|(range, mode)| (range.len(), mode))
        .collect()
}

/// Each shape's points, as ranges of the path's points.
#[must_use]
pub(super) fn ranges(shapes: &[(usize, ShapeMode)]) -> Vec<Range<usize>> {
    let mut start = 0;
    shapes
        .iter()
        .map(|(size, _)| {
            let range = start..start + size;
            start = range.end;
            range
        })
        .collect()
}

/// Which shape point `index` is in.
#[must_use]
pub(super) fn shape_index(shapes: &[(usize, ShapeMode)], index: usize) -> Option<usize> {
    ranges(shapes)
        .iter()
        .position(|range| range.contains(&index))
}

/// `points` with a point added `along` the curve after point `index`,
/// within that point's shape; `None` at the most points a path may have.
#[must_use]
pub(super) fn insert_in_shape(
    points: &[MaskPoint],
    shapes: &[(usize, ShapeMode)],
    index: usize,
    along: f64,
) -> Option<(Vec<MaskPoint>, Shapes)> {
    if points.len() >= MAX_MASK_POINTS {
        return None;
    }
    let which = shape_index(shapes, index)?;
    let range = ranges(shapes).get(which)?.clone();
    let own = insert_point(points.get(range.clone())?, index - range.start, along)?;
    let mut points = points.to_vec();
    points.splice(range, own);
    let mut shapes = shapes.to_vec();
    shapes[which].0 += 1;
    Some((points, shapes))
}

/// `points` without point `index`; `None` when its shape would have fewer
/// than [`MIN_MASK_POINTS`].
#[must_use]
pub(super) fn remove_from_shape(
    points: &[MaskPoint],
    shapes: &[(usize, ShapeMode)],
    index: usize,
) -> Option<(Vec<MaskPoint>, Shapes)> {
    let which = shape_index(shapes, index)?;
    let range = ranges(shapes).get(which)?.clone();
    let own = remove_point(points.get(range.clone())?, index - range.start)?;
    let mut points = points.to_vec();
    points.splice(range, own);
    let mut shapes = shapes.to_vec();
    shapes[which].0 -= 1;
    Some((points, shapes))
}

/// `points` with `drawn` added as a last shape combining by `mode`; `None`
/// past [`MAX_MASK_SHAPES`] shapes or [`MAX_MASK_POINTS`] points, or for a
/// shape of too few points.
#[must_use]
pub(super) fn add_shape(
    points: &[MaskPoint],
    shapes: &[(usize, ShapeMode)],
    drawn: &[MaskPoint],
    mode: ShapeMode,
) -> Option<(Vec<MaskPoint>, Shapes)> {
    if shapes.len() >= MAX_MASK_SHAPES
        || drawn.len() < MIN_MASK_POINTS
        || points.len() + drawn.len() > MAX_MASK_POINTS
    {
        return None;
    }
    let mut shapes = shapes.to_vec();
    shapes.push((drawn.len(), mode));
    Some(([points, drawn].concat(), shapes))
}

/// `points` without shape `which`; `None` for the only shape. When the
/// first goes, the next becomes first, and so adds.
#[must_use]
pub(super) fn remove_shape(
    points: &[MaskPoint],
    shapes: &[(usize, ShapeMode)],
    which: usize,
) -> Option<(Vec<MaskPoint>, Shapes)> {
    if shapes.len() < 2 {
        return None;
    }
    let range = ranges(shapes).get(which)?.clone();
    let mut points = points.to_vec();
    points.drain(range);
    let mut shapes = shapes.to_vec();
    shapes.remove(which);
    shapes[0].1 = ShapeMode::Add;
    Some((points, shapes))
}

/// `shapes` with shape `which` combining by `mode`; `None` for the first,
/// which always adds.
#[must_use]
pub(super) fn set_mode(
    shapes: &[(usize, ShapeMode)],
    which: usize,
    mode: ShapeMode,
) -> Option<Shapes> {
    if which == 0 || which >= shapes.len() {
        return None;
    }
    let mut shapes = shapes.to_vec();
    shapes[which].1 = mode;
    Some(shapes)
}

impl NativeExportRuntime {
    /// Stores `shapes` for the path mask at `effect` on `clip`, keeping its
    /// feather, expansion and invert, as one undoable edit named `label`:
    /// with new `points` split by them, or with its stored points when
    /// `points` is `None` (a mode change, which leaves keyframes alone).
    /// New points are refused while the path's points are keyframed, since
    /// keyframes name points by place.
    pub(super) fn apply_path_shapes(
        &self,
        ui: &PrismStudio,
        (clip, effect): (ClipRef, usize),
        points: Option<&[MaskPoint]>,
        shapes: &[(usize, ShapeMode)],
        label: &str,
    ) -> Result<(), String> {
        let gone = || "The mask is no longer on the clip".to_owned();
        let split = MaskShapes::new(shapes)
            .ok_or("A path mask holds up to 4 shapes of at least 3 points, 16 points in all")?;
        let command = {
            let project = self.project.borrow();
            let project = project.as_ref().ok_or("Open a project first")?;
            let sequence_id = first_sequence(project)?;
            let mut effects = project.clip_effects(clip.clip_id).to_vec();
            let stored = effects.get(effect).ok_or_else(gone)?.kind;
            let VideoEffectKind::PathMask {
                points: stored_points,
                count,
                feather,
                expansion,
                invert,
                ..
            } = stored
            else {
                return Err(gone());
            };
            let keyed = u8::try_from(effect).is_ok_and(|position| {
                project.clip_keyframes(clip.clip_id).iter().any(|keyframe| {
                    matches!(keyframe.property, AnimatedProperty::Effect { effect, setting }
                        if effect == position && usize::from(setting) >= PATH_MASK_SETTINGS)
                })
            });
            let kept = match points {
                Some(_) if keyed => {
                    return Err(
                        "The path's points are keyframed, so its points and shapes cannot \
                         change here"
                            .to_owned(),
                    );
                }
                Some(points) => clamped(points),
                None => stored_points[..usize::from(count)].to_vec(),
            };
            let kind =
                VideoEffectKind::path_mask_with_shapes(&kept, split, (feather, expansion, invert))
                    .filter(VideoEffectKind::is_valid)
                    .ok_or("The shapes do not fit the path's points")?;
            effects.get_mut(effect).ok_or_else(gone)?.kind = kind;
            set(sequence_id, clip, effects)
        };
        let result = self.commit(ui, command, label);
        self.update_inspector(ui);
        result
    }
}

#[cfg(test)]
mod tests {
    use super::{
        add_shape, insert_in_shape, ranges, remove_from_shape, remove_shape, set_mode, shape_index,
    };
    use prism_project::{MaskPoint, ShapeMode};

    fn square(left: f32) -> [MaskPoint; 4] {
        [
            MaskPoint::corner(left, 0.1),
            MaskPoint::corner(left + 0.3, 0.1),
            MaskPoint::corner(left + 0.3, 0.4),
            MaskPoint::corner(left, 0.4),
        ]
    }

    fn two() -> (Vec<MaskPoint>, Vec<(usize, ShapeMode)>) {
        (
            [square(0.1), square(0.5)].concat(),
            vec![(4, ShapeMode::Add), (4, ShapeMode::Subtract)],
        )
    }

    #[test]
    fn points_are_added_and_removed_within_their_shape() -> Result<(), &'static str> {
        let (points, shapes) = two();
        assert_eq!(ranges(&shapes), vec![0..4, 4..8]);
        assert_eq!(shape_index(&shapes, 5), Some(1));
        // Halfway along the second shape's last edge, which closes it.
        let (added, grown) = insert_in_shape(&points, &shapes, 7, 0.5).ok_or("not added")?;
        assert_eq!(grown, vec![(4, ShapeMode::Add), (5, ShapeMode::Subtract)]);
        assert_eq!((added[8].x, added[8].y), (0.5, 0.25));
        assert_eq!(added[..4], points[..4]);
        let (fewer, shrunk) = remove_from_shape(&added, &grown, 8).ok_or("not removed")?;
        assert_eq!((fewer, shrunk), (points.clone(), shapes.clone()));
        // A shape keeps three points.
        let (three, three_shapes) = remove_from_shape(&points, &shapes, 0).ok_or("not removed")?;
        assert!(remove_from_shape(&three, &three_shapes, 0).is_none());
        Ok(())
    }

    #[test]
    fn shapes_are_added_removed_and_changed() -> Result<(), &'static str> {
        let (points, shapes) = two();
        let drawn = &square(0.2)[..3];
        let (more, three) =
            add_shape(&points, &shapes, drawn, ShapeMode::Intersect).ok_or("not added")?;
        assert_eq!(more.len(), 11);
        assert_eq!(three[2], (3, ShapeMode::Intersect));
        // Sixteen points at most.
        assert!(
            add_shape(
                &more,
                &three,
                &[square(0.6), square(0.7)].concat(),
                ShapeMode::Add
            )
            .is_none()
        );
        // Removing the first makes the next add.
        let (rest, one) = remove_shape(&points, &shapes, 0).ok_or("not removed")?;
        assert_eq!(
            (rest.as_slice(), one.as_slice()),
            (&points[4..], &[(4, ShapeMode::Add)][..])
        );
        assert!(
            remove_shape(&rest, &one, 0).is_none(),
            "the only shape stays"
        );
        assert_eq!(
            set_mode(&shapes, 1, ShapeMode::Intersect),
            Some(vec![(4, ShapeMode::Add), (4, ShapeMode::Intersect)])
        );
        assert!(
            set_mode(&shapes, 0, ShapeMode::Subtract).is_none(),
            "the first adds"
        );
        Ok(())
    }
}
