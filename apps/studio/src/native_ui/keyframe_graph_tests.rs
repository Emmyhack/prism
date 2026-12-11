//! Effect Controls' Graph section with a real project: two opacity
//! keyframes draw a graph, and dragging the ease's outgoing handle gives the
//! first keyframe a custom bezier ease in one undoable step. Runs inside the
//! offscreen workspace test on its V1 clip.

use super::egui_ui::test_window::TestWindow;
use super::{NativeExportRuntime, PrismStudio};
use prism_project::{AnimatedProperty, KeyframeInterpolation, PropertyKeyframe};

type TestResult<T = ()> = Result<T, Box<dyn std::error::Error>>;

/// The first V1 clip's opacity keyframes.
fn opacity_keys(runtime: &NativeExportRuntime) -> Vec<PropertyKeyframe> {
    let project = runtime.project.borrow();
    project
        .as_ref()
        .and_then(|project| {
            let clip = project.sequences.values().next()?.tracks[0].clips.first()?;
            Some(
                project
                    .clip_keyframes(clip.id)
                    .iter()
                    .copied()
                    .filter(|key| key.property == AnimatedProperty::Opacity)
                    .collect(),
            )
        })
        .unwrap_or_default()
}

pub(super) fn exercise(
    ui: &PrismStudio,
    runtime: &NativeExportRuntime,
    window: &TestWindow,
) -> TestResult {
    let depth = runtime.undo.borrow().len();
    let before = opacity_keys(runtime);
    let at_zero = |runtime: &NativeExportRuntime| {
        opacity_keys(runtime)
            .into_iter()
            .find(|key| key.time.is_zero())
    };
    ui.set_selected_clip_index(0);
    ui.invoke_clip_selected(0);
    ui.set_inspector_open(true);
    ui.set_inspector_tab("Properties".into());
    ui.set_keyframe_property("opacity".into());
    ui.set_keyframe_interpolation("linear".into());
    for (time, value) in [("1/2", "0.2"), ("0", "1")] {
        ui.set_keyframe_time(time.into());
        ui.set_keyframe_value(value.into());
        ui.invoke_command_invoked("timeline.set_keyframe".into());
    }
    assert!(at_zero(runtime).is_some(), "{}", ui.get_feedback());
    // Tall enough that Effect Controls shows the Graph without scrolling.
    let monitor = ui.get_monitor_height();
    window.set_size(1440, 1400);
    ui.set_monitor_height(1150.0);
    window.draw("KEYFRAME_GRAPH")?;
    // The settings filter draws while it narrows the stack.
    ui.set_property_filter("radius".into());
    ui.set_animated_only(true);
    window.draw("PROPERTY_FILTER")?;
    assert!(
        window.probe().property_filter.is_some(),
        "the filter is drawn"
    );
    ui.set_property_filter(String::new());
    ui.set_animated_only(false);
    window.draw("KEYFRAME_GRAPH")?;
    let probe = window.probe();
    assert!(probe.graph_value.is_some(), "the value graph is drawn");
    let handle = probe.graph_ease_out.ok_or("no ease handle")?.center();
    window.drag(handle, handle + egui::vec2(60.0, 0.0))?;
    let first = at_zero(runtime).ok_or("no keyframe at 0")?;
    let KeyframeInterpolation::Bezier(ease) = first.interpolation else {
        return Err(format!("not a custom ease: {first:?} · {}", ui.get_feedback()).into());
    };
    let [out_x, out_y, ..] = ease.thousandths();
    assert!(out_x > 333, "the handle moved right: {out_x}");
    assert_eq!(out_y, 333, "a sideways drag keeps the handle's height");
    assert_eq!(ui.get_keyframe_interpolation().as_str(), "bezier");
    assert_eq!(
        runtime.undo.borrow().len(),
        depth + 3,
        "one step for the ease"
    );
    runtime.apply_history(ui, false)?;
    assert_eq!(
        at_zero(runtime).map(|key| key.interpolation),
        Some(KeyframeInterpolation::Linear)
    );
    while runtime.undo.borrow().len() > depth {
        runtime.apply_history(ui, false)?;
    }
    runtime.redo.borrow_mut().clear();
    assert_eq!(opacity_keys(runtime), before);
    window.set_size(1440, 900);
    ui.set_monitor_height(monitor);
    ui.set_keyframe_time("0".into());
    Ok(())
}
