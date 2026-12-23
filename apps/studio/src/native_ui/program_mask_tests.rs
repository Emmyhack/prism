//! Masks on the Program monitor: dragging a handle of the selected clip's
//! mask saves one undoable change to its size, and a path mask's points can
//! be moved, added and removed there.

use super::effects_ui::{first_sequence, is_video, set};
use super::selection;
use prism_core::ClipId;
use prism_project::{MaskPoint, VideoEffect, VideoEffectKind};
use std::time::Duration;

type TestResult<T = ()> = Result<T, Box<dyn std::error::Error>>;

/// `clip`'s last effect, if it is one.
fn last_effect(runtime: &super::NativeExportRuntime, clip: ClipId) -> Option<VideoEffectKind> {
    let project = runtime.project.borrow();
    Some(project.as_ref()?.clip_effects(clip).last()?.kind)
}

/// The width of `clip`'s last effect, if that is a mask.
fn mask_width(runtime: &super::NativeExportRuntime, clip: ClipId) -> Option<f32> {
    match last_effect(runtime, clip)? {
        VideoEffectKind::Mask { width, .. } => Some(width),
        _ => None,
    }
}

/// The points of `clip`'s last effect, if that is a path mask.
fn path_points(runtime: &super::NativeExportRuntime, clip: ClipId) -> Option<Vec<MaskPoint>> {
    match last_effect(runtime, clip)? {
        VideoEffectKind::PathMask { points, count, .. } => {
            Some(points[..usize::from(count)].to_vec())
        }
        _ => None,
    }
}

/// The first video clip: its place in the selection order, the clip and
/// where it starts on the timeline.
fn first_video_clip(
    runtime: &super::NativeExportRuntime,
) -> TestResult<(i32, prism_commands::ClipRef, prism_timeline::RationalTime)> {
    let project = runtime.project.borrow();
    let project = project.as_ref().ok_or("no project")?;
    let sequence_id = first_sequence(project)?;
    let (index, clip) = (0..)
        .map_while(|index| Some((index, selection::clip_at(project, index)?)))
        .find(|(_, clip)| is_video(project, sequence_id, *clip))
        .ok_or("no video clip")?;
    let start = project.sequences[&sequence_id]
        .tracks
        .iter()
        .flat_map(|track| &track.clips)
        .find(|found| found.id == clip.clip_id)
        .ok_or("clip not found")?
        .timeline_start;
    Ok((index, clip, start))
}

/// Selects the first video clip, puts the browser's `kind` of mask at the
/// end of its stack and parks the playhead on it; the clip, with the
/// selection and playhead to restore.
fn add_mask(
    ui: &super::PrismStudio,
    runtime: &super::NativeExportRuntime,
    kind: impl Fn(&VideoEffectKind) -> bool,
) -> TestResult<(ClipId, i32, prism_timeline::RationalTime)> {
    let found = prism_project::VIDEO_EFFECTS
        .iter()
        .copied()
        .find(|found| kind(found))
        .ok_or("no such mask")?;
    add_effect(ui, runtime, &found)
}

/// As [`add_mask`], with the effect `kind` itself.
fn add_effect(
    ui: &super::PrismStudio,
    runtime: &super::NativeExportRuntime,
    kind: &VideoEffectKind,
) -> TestResult<(ClipId, i32, prism_timeline::RationalTime)> {
    let (selected, playhead) = (ui.get_selected_clip_index(), runtime.playhead.get());
    let (index, clip, start) = first_video_clip(runtime)?;
    let (clip_id, command) = {
        let project = runtime.project.borrow();
        let project = project.as_ref().ok_or("no project")?;
        let sequence_id = first_sequence(project)?;
        let mut effects = project.clip_effects(clip.clip_id).to_vec();
        effects.push(VideoEffect::new(*kind));
        (clip.clip_id, set(sequence_id, clip, effects))
    };
    ui.set_selected_clip_index(index);
    ui.set_selected_effect(-1);
    runtime.commit(ui, command, "Apply effect")?;
    runtime.seek_time(ui, start);
    Ok((clip_id, selected, playhead))
}

/// Draws until `ready` finds the overlay: the frame decodes, and the clip's
/// frame size is looked up, in the background.
fn draw_until<T>(
    ui: &super::PrismStudio,
    runtime: &super::NativeExportRuntime,
    window: &super::egui_ui::test_window::TestWindow,
    ready: impl Fn(&super::egui_ui::probe::LayoutProbe) -> Option<T>,
) -> TestResult<T> {
    for _ in 0..400 {
        runtime.poll(ui);
        window.draw("PROGRAM_MASK")?;
        if let Some(found) = ready(&window.probe()) {
            return Ok(found);
        }
        std::thread::sleep(Duration::from_millis(25));
    }
    Err("the mask overlay never appeared".into())
}

pub(super) fn exercise(
    ui: &super::PrismStudio,
    runtime: &super::NativeExportRuntime,
    window: &super::egui_ui::test_window::TestWindow,
) -> TestResult {
    let (clip_id, selected, playhead) = add_mask(ui, runtime, |kind| {
        matches!(kind, VideoEffectKind::Mask { .. })
    })?;
    let handles = draw_until(ui, runtime, window, |probe| {
        (!probe.program_mask_handles.is_empty()).then(|| probe.program_mask_handles.clone())
    })?;
    assert_eq!(handles.len(), 9, "the mask has a centre, sides and corners");
    assert_eq!(mask_width(runtime, clip_id), Some(0.5));
    let depth = runtime.undo.borrow().len();
    let right = handles[1].center();
    window.drag(right, right + egui::vec2(30.0, 0.0))?;
    let wider = mask_width(runtime, clip_id).ok_or("the mask is gone")?;
    assert!(
        wider > 0.5,
        "dragging the right side widens the mask: {wider}"
    );
    assert_eq!(runtime.undo.borrow().len(), depth + 1, "one drag, one undo");
    runtime.apply_history(ui, false)?;
    assert_eq!(mask_width(runtime, clip_id), Some(0.5));
    runtime.apply_history(ui, false)?;
    assert_eq!(mask_width(runtime, clip_id), None);
    ui.set_selected_clip_index(selected);
    runtime.seek_time(ui, playhead);
    Ok(())
}

/// A path mask's point drags, a handle drags, a point is added on the edge
/// and one removed, each one undo step.
pub(super) fn exercise_path(
    ui: &super::PrismStudio,
    runtime: &super::NativeExportRuntime,
    window: &super::egui_ui::test_window::TestWindow,
) -> TestResult {
    let (clip_id, selected, playhead) = add_mask(ui, runtime, |kind| {
        matches!(kind, VideoEffectKind::PathMask { .. })
    })?;
    let ready = |probe: &super::egui_ui::probe::LayoutProbe| {
        (!probe.program_path_points.is_empty()).then(|| {
            (
                probe.program_path_points.clone(),
                probe.program_path_handles.clone(),
            )
        })
    };
    let (points, handles) = draw_until(ui, runtime, window, ready)?;
    assert_eq!(
        (points.len(), handles.len()),
        (4, 8),
        "a circle of 4 points"
    );
    let start = path_points(runtime, clip_id).ok_or("no path mask")?;
    let depth = runtime.undo.borrow().len();
    // The right-hand point moves right.
    let right = points[0].center();
    window.drag(right, right + egui::vec2(30.0, 0.0))?;
    let moved = path_points(runtime, clip_id).ok_or("the mask is gone")?;
    assert!(moved[0].x > start[0].x, "the point moved right");
    assert!((moved[0].y - start[0].y).abs() < 0.01);
    assert_eq!(moved[1..], start[1..]);
    // Its out handle swings; the in handle stays opposite.
    let (_, handles) = draw_until(ui, runtime, window, ready)?;
    let out = handles[1].center();
    window.drag(out, out + egui::vec2(20.0, 0.0))?;
    let swung = path_points(runtime, clip_id).ok_or("the mask is gone")?;
    assert!(swung[0].out_x > 0.0 && swung[0].in_x < 0.0);
    // A click on the edge between the first two points adds a point. The
    // circle's curve passes through its 45 degree point halfway along.
    let (points, _) = draw_until(ui, runtime, window, ready)?;
    let centre = points[0].center().lerp(points[2].center(), 0.5);
    let reach = egui::vec2(
        points[0].center().x - centre.x,
        points[1].center().y - centre.y,
    );
    let halfway = centre + reach * std::f32::consts::FRAC_1_SQRT_2;
    window.frame(vec![egui::Event::PointerMoved(halfway)])?;
    window.frame(Vec::new())?;
    let edge = window
        .probe()
        .program_path_add
        .ok_or("no new point offered on the edge")?;
    window.click(edge.center())?;
    assert_eq!(path_points(runtime, clip_id).map(|p| p.len()), Some(5));
    // A right-click removes it again.
    let (points, _) = draw_until(ui, runtime, window, ready)?;
    window.right_click(points[1].center())?;
    assert_eq!(path_points(runtime, clip_id).map(|p| p.len()), Some(4));
    exercise_path_selection(ui, runtime, window, clip_id)?;
    assert_eq!(
        runtime.undo.borrow().len(),
        depth + 6,
        "six edits, six undos"
    );
    for _ in 0..6 {
        runtime.apply_history(ui, false)?;
    }
    assert_eq!(path_points(runtime, clip_id), Some(start));
    runtime.apply_history(ui, false)?;
    assert_eq!(path_points(runtime, clip_id), None);
    ui.set_selected_clip_index(selected);
    runtime.seek_time(ui, playhead);
    Ok(())
}

/// With Scale ticked, Track Forward keyframes the Mask's size as well as
/// its centre, as one undo; the toggle is left unticked. The mask is first
/// narrowed onto the fixture's diagonal band, so both tracked points sit on
/// detail rather than flat colour bars.
fn track_size(
    ui: &super::PrismStudio,
    runtime: &super::NativeExportRuntime,
    window: &super::egui_ui::test_window::TestWindow,
    (clip_id, masked): (ClipId, i32),
    depth: usize,
) -> TestResult {
    let sized = |runtime: &super::NativeExportRuntime| {
        runtime.project.borrow().as_ref().map_or(0, |project| {
            project
                .clip_keyframes(clip_id)
                .iter()
                .filter(|keyframe| {
                    matches!(
                        keyframe.property,
                        prism_project::AnimatedProperty::Effect { setting: 2 | 3, .. }
                    )
                })
                .count()
        })
    };
    let target = runtime.mask_target(ui).ok_or("no mask")?;
    runtime.save_mask_values(
        ui,
        (target.clip, target.effect),
        |shown| {
            let mut values = shown.to_vec();
            values[..4].copy_from_slice(&[0.5, 0.461, 0.16, 0.16]);
            values
        },
        "Adjust mask",
    )?;
    let toggle = draw_until(ui, runtime, window, |probe| probe.program_mask_track_whole)?;
    window.click(toggle.center())?;
    let button = draw_until(ui, runtime, window, |probe| probe.program_mask_track)?;
    window.click(button.center())?;
    let deadline = std::time::Instant::now() + Duration::from_secs(60);
    while runtime.mask_tracking_progress().is_some() && std::time::Instant::now() < deadline {
        runtime.poll(ui);
        std::thread::sleep(Duration::from_millis(20));
    }
    let feedback = ui.get_feedback();
    assert!(feedback.starts_with("Mask tracked"), "{feedback}");
    assert!(sized(runtime) >= 4, "width and height are keyframed");
    assert_eq!(runtime.undo.borrow().len(), depth + 2, "one undo");
    runtime.apply_history(ui, false)?;
    assert_eq!(sized(runtime), 0);
    runtime.apply_history(ui, false)?;
    // Undo clears the selection; the toggle shows for the selected clip.
    ui.set_selected_clip_index(masked);
    let toggle = draw_until(ui, runtime, window, |probe| probe.program_mask_track_whole)?;
    window.click(toggle.center())?;
    Ok(())
}

/// With Perspective on, Track Forward follows the plane under the mask
/// and keyframes its centre and size as one undoable edit; the toggle is
/// turned off again afterwards.
fn track_perspective(
    ui: &super::PrismStudio,
    runtime: &super::NativeExportRuntime,
    window: &super::egui_ui::test_window::TestWindow,
    (clip_id, masked): (ClipId, i32),
    depth: usize,
) -> TestResult {
    let keyed = |runtime: &super::NativeExportRuntime| {
        runtime.project.borrow().as_ref().map_or(0, |project| {
            project
                .clip_keyframes(clip_id)
                .iter()
                .filter(|keyframe| {
                    matches!(
                        keyframe.property,
                        prism_project::AnimatedProperty::Effect { setting: 0..=3, .. }
                    )
                })
                .count()
        })
    };
    let toggle = draw_until(ui, runtime, window, |probe| {
        probe.program_mask_track_perspective
    })?;
    window.click(toggle.center())?;
    let button = draw_until(ui, runtime, window, |probe| probe.program_mask_track)?;
    window.click(button.center())?;
    let deadline = std::time::Instant::now() + Duration::from_secs(60);
    while runtime.mask_tracking_progress().is_some() && std::time::Instant::now() < deadline {
        runtime.poll(ui);
        std::thread::sleep(Duration::from_millis(20));
    }
    let feedback = ui.get_feedback();
    assert!(feedback.starts_with("Mask tracked"), "{feedback}");
    assert!(keyed(runtime) >= 8, "centre and size are keyframed");
    assert_eq!(runtime.undo.borrow().len(), depth + 1, "one undo");
    runtime.apply_history(ui, false)?;
    assert_eq!(keyed(runtime), 0);
    // Undo clears the selection; the toggle shows for the selected clip.
    ui.set_selected_clip_index(masked);
    let toggle = draw_until(ui, runtime, window, |probe| {
        probe.program_mask_track_perspective
    })?;
    window.click(toggle.center())?;
    Ok(())
}

/// A box dragged around the first two points selects them, and dragging
/// one moves both as one edit; Shift-click adds a point to the selection
/// and a click on the picture clears it.
fn exercise_path_selection(
    ui: &super::PrismStudio,
    runtime: &super::NativeExportRuntime,
    window: &super::egui_ui::test_window::TestWindow,
    clip_id: ClipId,
) -> TestResult {
    let ready = |probe: &super::egui_ui::probe::LayoutProbe| {
        (probe.program_path_points.len() == 4).then(|| probe.program_path_points.clone())
    };
    let points = draw_until(ui, runtime, window, ready)?;
    let centre = points[0].center().lerp(points[2].center(), 0.5);
    let (first, second) = (points[0].center(), points[1].center());
    // From the box corner beyond both points to the one nearest the middle.
    let area = egui::Rect::from_two_pos(first, second).expand(6.0);
    let corners = [
        area.left_top(),
        area.right_top(),
        area.left_bottom(),
        area.right_bottom(),
    ];
    let far = corners
        .iter()
        .copied()
        .max_by(|a, b| a.distance(centre).total_cmp(&b.distance(centre)))
        .ok_or("no corner")?;
    let near = area.center() + (area.center() - far);
    window.drag(far, near)?;
    window.draw("PROGRAM_PATH_SELECT")?;
    assert_eq!(window.probe().program_path_selected, 2, "two points boxed");
    let before = path_points(runtime, clip_id).ok_or("the mask is gone")?;
    window.drag(first, first + egui::vec2(20.0, 10.0))?;
    let after = path_points(runtime, clip_id).ok_or("the mask is gone")?;
    let shift = |index: usize| {
        (
            after[index].x - before[index].x,
            after[index].y - before[index].y,
        )
    };
    assert!(shift(0).0 > 0.0 && shift(0).1 > 0.0, "the points moved");
    assert!((shift(0).0 - shift(1).0).abs() < 1e-5 && (shift(0).1 - shift(1).1).abs() < 1e-5);
    assert_eq!(after[2..], before[2..], "the others stayed");
    point_feather(ui, runtime, window, clip_id)?;
    let points = draw_until(ui, runtime, window, ready)?;
    window.click_with(
        points[2].center(),
        egui::PointerButton::Primary,
        egui::Modifiers::SHIFT,
    )?;
    window.draw("PROGRAM_PATH_SELECT")?;
    assert_eq!(window.probe().program_path_selected, 3, "shift-click adds");
    window.click(centre)?;
    window.draw("PROGRAM_PATH_SELECT")?;
    assert_eq!(window.probe().program_path_selected, 0, "a click clears");
    Ok(())
}

/// With two points selected, dragging the feather bar's field sets both
/// points' feather in one undoable step, leaving the others sharp. (The
/// surrounding exercise undoes its edits at the end.)
fn point_feather(
    ui: &super::PrismStudio,
    runtime: &super::NativeExportRuntime,
    window: &super::egui_ui::test_window::TestWindow,
    clip_id: ClipId,
) -> TestResult {
    let field = draw_until(ui, runtime, window, |probe| {
        probe
            .program_point_feather
            .filter(|_| probe.program_path_selected == 2)
    })?;
    let depth = runtime.undo.borrow().len();
    window.drag(field.center(), field.center() + egui::vec2(40.0, 0.0))?;
    let points = path_points(runtime, clip_id).ok_or("the mask is gone")?;
    assert!(
        points[0].feather > 0.03 && (points[0].feather - points[1].feather).abs() < 1e-6,
        "both selected points feather: {points:?}"
    );
    assert!(
        points[2..].iter().all(|point| point.feather <= 0.0),
        "the others stay sharp"
    );
    assert_eq!(
        runtime.undo.borrow().len(),
        depth + 1,
        "one step for the drag"
    );
    Ok(())
}

/// Track Forward on a mask keyframes its centre from the playhead as one
/// undoable edit.
pub(super) fn exercise_track(
    ui: &super::PrismStudio,
    runtime: &super::NativeExportRuntime,
    window: &super::egui_ui::test_window::TestWindow,
) -> TestResult {
    let (clip_id, selected, playhead) = add_mask(ui, runtime, |kind| {
        matches!(kind, VideoEffectKind::Mask { .. })
    })?;
    let masked = ui.get_selected_clip_index();
    let button = draw_until(ui, runtime, window, |probe| probe.program_mask_track)?;
    let depth = runtime.undo.borrow().len();
    window.click(button.center())?;
    let deadline = std::time::Instant::now() + Duration::from_secs(60);
    while runtime.mask_tracking_progress().is_some() && std::time::Instant::now() < deadline {
        runtime.poll(ui);
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(
        runtime.mask_tracking_progress().is_none(),
        "tracking finished"
    );
    let feedback = ui.get_feedback();
    assert!(feedback.starts_with("Mask tracked"), "{feedback}");
    let keyed = |runtime: &super::NativeExportRuntime| {
        runtime.project.borrow().as_ref().map_or(0, |project| {
            project
                .clip_keyframes(clip_id)
                .iter()
                .filter(|keyframe| {
                    matches!(
                        keyframe.property,
                        prism_project::AnimatedProperty::Effect { setting: 0 | 1, .. }
                    )
                })
                .count()
        })
    };
    assert!(keyed(runtime) >= 4, "both centre settings are keyframed");
    assert_eq!(
        runtime.undo.borrow().len(),
        depth + 1,
        "one undo for the track"
    );
    // Ten frames on, a drag of the keyframed centre keys it there.
    let later = runtime
        .playhead
        .get()
        .checked_add(runtime.frame_duration().checked_mul_i64(10)?)?;
    runtime.seek_time(ui, later);
    let handles = draw_until(ui, runtime, window, |probe| {
        (!probe.program_mask_handles.is_empty()).then(|| probe.program_mask_handles.clone())
    })?;
    let before = keyed(runtime);
    let centre = handles[0].center();
    window.drag(centre, centre + egui::vec2(20.0, 0.0))?;
    assert!(
        keyed(runtime) > before,
        "a keyframe was added at the playhead"
    );
    assert_eq!(
        runtime.undo.borrow().len(),
        depth + 2,
        "one undo for the drag"
    );
    assert_eq!(
        mask_width(runtime, clip_id),
        Some(0.5),
        "the unkeyed width is unchanged"
    );
    runtime.apply_history(ui, false)?;
    assert_eq!(keyed(runtime), before);
    runtime.apply_history(ui, false)?;
    assert_eq!(keyed(runtime), 0);
    // Track Backward from those ten frames on, back to the clip's start.
    // Undo cleared the selection, so the clip is selected again.
    ui.set_selected_clip_index(masked);
    let back = draw_until(ui, runtime, window, |probe| probe.program_mask_track_back)?;
    window.click(back.center())?;
    let deadline = std::time::Instant::now() + Duration::from_secs(60);
    while runtime.mask_tracking_progress().is_some() && std::time::Instant::now() < deadline {
        runtime.poll(ui);
        std::thread::sleep(Duration::from_millis(20));
    }
    let feedback = ui.get_feedback();
    assert!(feedback.starts_with("Mask tracked"), "{feedback}");
    assert!(keyed(runtime) >= 4, "tracking back keyframed the centre");
    assert_eq!(
        runtime.undo.borrow().len(),
        depth + 1,
        "one undo for the backward track"
    );
    runtime.apply_history(ui, false)?;
    assert_eq!(keyed(runtime), 0);
    ui.set_selected_clip_index(masked);
    track_size(ui, runtime, window, (clip_id, masked), depth)?;
    ui.set_selected_clip_index(masked);
    track_perspective(ui, runtime, window, (clip_id, masked), depth)?;
    runtime.apply_history(ui, false)?;
    assert_eq!(mask_width(runtime, clip_id), None);
    ui.set_selected_clip_index(selected);
    runtime.seek_time(ui, playhead);
    Ok(())
}

/// Draws a path mask on a clip that has none: three points (one pulled
/// smooth), one taken back with Backspace and placed again, closed on the
/// first point; one undo removes it. Escape abandons a second drawing.
pub(super) fn exercise_pen(
    ui: &super::PrismStudio,
    runtime: &super::NativeExportRuntime,
    window: &super::egui_ui::test_window::TestWindow,
) -> TestResult {
    let (selected, playhead) = (ui.get_selected_clip_index(), runtime.playhead.get());
    let (index, clip, start) = first_video_clip(runtime)?;
    assert!(path_points(runtime, clip.clip_id).is_none(), "no path yet");
    ui.set_selected_clip_index(index);
    ui.set_selected_effect(-1);
    runtime.seek_time(ui, start);
    let button = draw_until(ui, runtime, window, |probe| probe.program_pen)?;
    let picture = window.probe().program_image.ok_or("no picture")?;
    let at = |x: f32, y: f32| picture.min + egui::vec2(picture.width() * x, picture.height() * y);
    let depth = runtime.undo.borrow().len();
    window.click(button.center())?;
    window.click(at(0.3, 0.3))?;
    window.drag(at(0.7, 0.3), at(0.8, 0.45))?;
    window.click(at(0.4, 0.7))?;
    window.key(egui::Key::Backspace, egui::Modifiers::NONE)?;
    window.draw("PROGRAM_PEN")?;
    assert_eq!(window.probe().program_pen_points.len(), 2, "one taken back");
    window.click(at(0.5, 0.8))?;
    window.draw("PROGRAM_PEN")?;
    assert_eq!(window.probe().program_pen_points.len(), 3);
    assert_eq!(runtime.undo.borrow().len(), depth, "nothing saved yet");
    window.click(at(0.3, 0.3))?;
    let points = path_points(runtime, clip.clip_id).ok_or("no path drawn")?;
    assert_eq!(points.len(), 3);
    // The drag pulled the second point's handles, mirrored.
    assert!(
        points[1].out_x > 0.0 && points[1].out_y > 0.0,
        "{:?}",
        points[1]
    );
    assert_eq!(
        (points[1].in_x, points[1].in_y),
        (-points[1].out_x, -points[1].out_y)
    );
    assert_eq!(
        (points[0].out_x, points[2].in_x),
        (0.0, 0.0),
        "clicks are corners"
    );
    assert_eq!(
        runtime.undo.borrow().len(),
        depth + 1,
        "one undo for the drawing"
    );
    // The new path is selected, so the monitor shows it where it was drawn.
    let shown = draw_until(ui, runtime, window, |probe| {
        (probe.program_path_points.len() == 3).then(|| probe.program_path_points.clone())
    })?;
    for (rect, place) in shown.iter().zip([at(0.3, 0.3), at(0.7, 0.3), at(0.5, 0.8)]) {
        assert!(rect.center().distance(place) < 1.5, "{rect:?} {place:?}");
    }
    // A second drawing, abandoned, changes nothing.
    let button = draw_until(ui, runtime, window, |probe| probe.program_pen)?;
    window.click(button.center())?;
    window.click(at(0.2, 0.2))?;
    window.key(egui::Key::Escape, egui::Modifiers::NONE)?;
    assert_eq!(ui.get_feedback(), "Mask drawing cancelled");
    assert_eq!(path_points(runtime, clip.clip_id), Some(points));
    assert_eq!(runtime.undo.borrow().len(), depth + 1);
    runtime.apply_history(ui, false)?;
    assert!(path_points(runtime, clip.clip_id).is_none());
    ui.set_selected_clip_index(selected);
    runtime.seek_time(ui, playhead);
    Ok(())
}

/// The shapes of `clip`'s last effect, if that is a path mask.
fn path_shapes(
    runtime: &super::NativeExportRuntime,
    clip: ClipId,
) -> Option<Vec<(usize, prism_project::ShapeMode)>> {
    match last_effect(runtime, clip)? {
        VideoEffectKind::PathMask { shapes, .. } => Some(super::path_shapes::shape_list(shapes)),
        _ => None,
    }
}

/// A path mask of two shapes shows both outlines' points on the monitor.
/// A point is dragged, added and removed within the hole; selecting the
/// hole's point shows the shape bar, which changes its mode and removes
/// it; Add Shape draws a new shape, whose points are then selected. Each
/// is one undo.
pub(super) fn exercise_shapes(
    ui: &super::PrismStudio,
    runtime: &super::NativeExportRuntime,
    window: &super::egui_ui::test_window::TestWindow,
) -> TestResult {
    use prism_project::ShapeMode::{Add, Intersect, Subtract};
    let square = |left: f32, top: f32, side: f32| {
        [
            MaskPoint::corner(left, top),
            MaskPoint::corner(left + side, top),
            MaskPoint::corner(left + side, top + side),
            MaskPoint::corner(left, top + side),
        ]
    };
    let points = [square(0.2, 0.2, 0.6), square(0.4, 0.4, 0.2)].concat();
    let shapes = prism_project::MaskShapes::new(&[(4, Add), (4, Subtract)]).ok_or("no shapes")?;
    let kind = VideoEffectKind::path_mask_with_shapes(&points, shapes, (0.0, 0.0, 0.0))
        .ok_or("no path mask")?;
    let (clip_id, selected, playhead) = add_effect(ui, runtime, &kind)?;
    let count = |n: usize| {
        move |probe: &super::egui_ui::probe::LayoutProbe| {
            (probe.program_path_points.len() == n).then(|| probe.program_path_points.clone())
        }
    };
    let shown = draw_until(ui, runtime, window, count(8))?;
    window.draw("PROGRAM_SHAPES")?;
    let depth = runtime.undo.borrow().len();
    // The hole's corner moves on its own; the shapes stay.
    let corner = shown[4].center();
    window.drag(corner, corner + egui::vec2(-10.0, 0.0))?;
    let moved = path_points(runtime, clip_id).ok_or("the mask is gone")?;
    assert!(moved[4].x < points[4].x, "the hole's corner moved left");
    assert_eq!(moved[..4], points[..4], "the outer square stayed");
    assert_eq!(
        path_shapes(runtime, clip_id),
        Some(vec![(4, Add), (4, Subtract)])
    );
    // A point added on the hole's top edge joins the hole.
    let shown = draw_until(ui, runtime, window, count(8))?;
    let edge = shown[4].center().lerp(shown[5].center(), 0.5);
    window.frame(vec![egui::Event::PointerMoved(edge)])?;
    let offered = draw_until(ui, runtime, window, |probe| probe.program_path_add)?;
    window.click(offered.center())?;
    assert_eq!(
        path_shapes(runtime, clip_id),
        Some(vec![(4, Add), (5, Subtract)])
    );
    // Selecting a hole's point shows its bar: Intersect, then remove a point.
    let shown = draw_until(ui, runtime, window, count(9))?;
    window.click(shown[6].center())?;
    let modes = draw_until(ui, runtime, window, |probe| {
        (probe.program_shape_modes.len() == 3).then(|| probe.program_shape_modes.clone())
    })?;
    window.draw("PROGRAM_SHAPE_BAR")?;
    window.click(modes[2].center())?;
    assert_eq!(
        path_shapes(runtime, clip_id),
        Some(vec![(4, Add), (5, Intersect)])
    );
    // The changed mask is shown again before its point is reached.
    let shown = draw_until(ui, runtime, window, count(9))?;
    window.right_click(shown[6].center())?;
    assert_eq!(
        path_shapes(runtime, clip_id),
        Some(vec![(4, Add), (4, Intersect)]),
        "{}",
        ui.get_feedback()
    );
    // Remove Shape leaves the outer square.
    let shown = draw_until(ui, runtime, window, count(8))?;
    window.click(shown[5].center())?;
    let remove = draw_until(ui, runtime, window, |probe| probe.program_shape_remove)?;
    window.click(remove.center())?;
    assert_eq!(path_points(runtime, clip_id).as_deref(), Some(&points[..4]));
    assert_eq!(path_shapes(runtime, clip_id), Some(vec![(4, Add)]));
    // Add Shape draws a triangle, which adds and is then selected.
    let add = draw_until(ui, runtime, window, |probe| probe.program_pen_add_shape)?;
    let picture = window.probe().program_image.ok_or("no picture")?;
    let at = |x: f32, y: f32| picture.min + egui::vec2(picture.width() * x, picture.height() * y);
    window.click(add.center())?;
    for place in [
        at(0.05, 0.55),
        at(0.15, 0.55),
        at(0.1, 0.75),
        at(0.05, 0.55),
    ] {
        window.click(place)?;
    }
    assert_eq!(
        path_shapes(runtime, clip_id),
        Some(vec![(4, Add), (3, Add)])
    );
    let selected_count = draw_until(ui, runtime, window, |probe| {
        (probe.program_shape_modes.len() == 3).then_some(probe.program_path_selected)
    })?;
    assert_eq!(selected_count, 3, "the new shape's points");
    window.draw("PROGRAM_SHAPE_ADDED")?;
    assert_eq!(runtime.undo.borrow().len(), depth + 6, "one undo each");
    for _ in 0..7 {
        runtime.apply_history(ui, false)?;
    }
    assert_eq!(path_points(runtime, clip_id), None);
    ui.set_selected_clip_index(selected);
    runtime.seek_time(ui, playhead);
    Ok(())
}
