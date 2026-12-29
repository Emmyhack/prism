//! Timeline rubber bands (#698): opacity and volume set from the line,
//! keyframes added, moved and re-valued, each one undoable step, and the
//! line dragged and Ctrl/⌘-clicked in a real window.

use crate::native_ui::active_sequence::{ActiveSequence as _, set_active};
use crate::native_ui::egui_ui::test_window::TestWindow;
use crate::native_ui::project_edit::insert_media_into_project;
use crate::native_ui::rubber_band::{height, value_at};
use crate::native_ui::{
    NativeExportRuntime, PrismStudio, apply_project_summary, bind_editor_callbacks,
};
use prism_project::{AnimatedProperty, Project, PropertyKeyframe};
use prism_timeline::RationalTime;
use std::rc::Rc;

type TestResult<T = ()> = Result<T, Box<dyn std::error::Error>>;

/// A 10 s linked clip at 0 s: picture is clip 0, sound clip 1.
fn fixture(name: &str) -> TestResult<(PrismStudio, Rc<NativeExportRuntime>)> {
    set_active(None);
    let folder =
        std::env::temp_dir().join(format!("prism-rubber-band-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&folder)?;
    let mut project = Project::new("Rubber band");
    insert_media_into_project(
        &mut project,
        &folder.join("interview.mp4"),
        RationalTime::from_integer(10),
        true,
    )?;
    let path = folder.join("band.prism");
    prism_persistence::save_atomic(&project, &path)?;
    let ui = PrismStudio::new()?;
    apply_project_summary(&ui, &project, &path);
    let runtime = Rc::new(NativeExportRuntime::new(Some(project), Some(path)));
    bind_editor_callbacks(&ui, &runtime);
    Ok((ui, runtime))
}

fn opacity(runtime: &NativeExportRuntime) -> TestResult<f32> {
    let project = runtime.project.borrow();
    let sequence = project
        .as_ref()
        .and_then(|project| project.active_sequence())
        .ok_or("sequence")?;
    Ok(sequence
        .tracks
        .first()
        .and_then(|track| track.clips.first())
        .ok_or("clip")?
        .transform
        .opacity)
}

fn keys(
    runtime: &NativeExportRuntime,
    index: i32,
    property: AnimatedProperty,
) -> Vec<PropertyKeyframe> {
    runtime
        .rubber_band(index, property, 2)
        .map(|band| band.keys.into_iter().map(|(_, key)| key).collect())
        .unwrap_or_default()
}

fn close(a: f32, b: f32) -> bool {
    (a - b).abs() < 1e-4
}

#[test]
fn band_edits_are_undoable_keyframe_and_level_changes() -> TestResult {
    let (ui, runtime) = fixture("edits")?;
    let (video, audio) = (0, 1);
    let depth = runtime.undo.borrow().len();

    // No keyframes: the line sets the clip's opacity, and the volume as one
    // keyframe at the start, which holds.
    runtime.set_band_level(&ui, video, AnimatedProperty::Opacity, 0.5)?;
    assert!(close(opacity(&runtime)?, 0.5));
    runtime.set_band_level(&ui, audio, AnimatedProperty::AudioGain, 0.5)?;
    let gain = keys(&runtime, audio, AnimatedProperty::AudioGain);
    assert_eq!(gain.len(), 1);
    assert_eq!(gain[0].time, RationalTime::ZERO);
    assert_eq!(runtime.undo.borrow().len(), depth + 2, "one step each");
    let band = runtime
        .rubber_band(audio, AnimatedProperty::AudioGain, 3)
        .ok_or("band")?;
    assert!(band.samples.iter().all(|value| close(*value, 0.5)), "held");

    // Ctrl/⌘-click adds a keyframe at the line's value, to the frame.
    runtime.add_band_key(&ui, video, AnimatedProperty::Opacity, 0.5)?;
    let added = keys(&runtime, video, AnimatedProperty::Opacity);
    assert_eq!(added.len(), 1);
    assert_eq!(added[0].time, RationalTime::from_integer(5));
    assert!(close(added[0].value, 0.5));
    assert!(
        runtime
            .add_band_key(&ui, video, AnimatedProperty::Opacity, 0.5)
            .is_err(),
        "one keyframe per time"
    );

    // A second keyframe, then the segment between them is raised together.
    runtime.add_band_key(&ui, video, AnimatedProperty::Opacity, 0.9)?;
    let pair = keys(&runtime, video, AnimatedProperty::Opacity);
    runtime.set_band_keys(&ui, video, &[(pair[0], 0.8), (pair[1], 0.8)])?;
    let raised = keys(&runtime, video, AnimatedProperty::Opacity);
    assert!(raised.iter().all(|key| close(key.value, 0.8)), "{raised:?}");

    // A keyframe moves in time and value in one step; the curve follows.
    let before = runtime.undo.borrow().len();
    runtime.move_band_key(&ui, video, raised[0], 0.2, 0.2)?;
    let moved = keys(&runtime, video, AnimatedProperty::Opacity);
    assert_eq!(moved[0].time, RationalTime::from_integer(2));
    assert!(close(moved[0].value, 0.2));
    assert_eq!(runtime.undo.borrow().len(), before + 1);
    let curve = runtime
        .rubber_band(video, AnimatedProperty::Opacity, 11)
        .ok_or("band")?;
    assert!(curve.samples[2] < curve.samples[6], "{:?}", curve.samples);
    Ok(())
}

#[test]
fn the_line_drags_and_ctrl_clicks_in_a_window() -> TestResult {
    let (ui, runtime) = fixture("window")?;
    let window = TestWindow::new(&ui, &runtime)?;
    window.set_size(1440, 900);
    ui.set_active_workspace("EDIT".into());
    ui.set_snap_enabled(false);
    window.draw("RUBBER_BAND")?;
    let clip = window
        .probe()
        .clips
        .first()
        .copied()
        .flatten()
        .ok_or("clip")?;
    window.click(clip.center())?;
    assert_eq!(ui.get_selected_clip_index(), 0);
    assert_eq!(ui.get_keyframe_property().as_str(), "opacity");
    window.draw("RUBBER_BAND_SELECTED")?;

    // The band sits inside the clip, 4 points from the top and bottom;
    // full opacity is its top. Dragging it halfway down halves it.
    let clip = window
        .probe()
        .clips
        .first()
        .copied()
        .flatten()
        .ok_or("clip")?;
    let area = clip.shrink2(egui::vec2(0.0, 4.0));
    let x = clip.left() + clip.width() * 0.3;
    window.drag(
        egui::pos2(x, area.top()),
        egui::pos2(x, area.top() + area.height() * 0.5),
    )?;
    let level = opacity(&runtime)?;
    assert!(
        close(level, value_at(AnimatedProperty::Opacity, 0.5)),
        "{level} · {}",
        ui.get_feedback()
    );
    assert_eq!(ui.get_selected_clip_index(), 0, "the clip did not move");

    // Ctrl/⌘-click on the line adds a keyframe at that level.
    window.draw("RUBBER_BAND_HALF")?;
    let y = area.bottom() - height(AnimatedProperty::Opacity, level) * area.height();
    window.click_with(
        egui::pos2(clip.left() + clip.width() * 0.6, y),
        egui::PointerButton::Primary,
        egui::Modifiers::COMMAND,
    )?;
    let added = keys(&runtime, 0, AnimatedProperty::Opacity);
    assert_eq!(added.len(), 1, "{}", ui.get_feedback());
    assert!(close(added[0].value, level));
    Ok(())
}
