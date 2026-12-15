//! Masks that limit an effect in Studio: a Mask's Mode row switches it to
//! Limit Next Effect, Effect Controls says which effect it limits, the
//! choice is one undoable step, and only shape masks may limit. Runs inside
//! the offscreen workspace test on the first V1 clip.

use super::egui_ui::test_window::TestWindow;
use super::familiarity_tests::draw;
use super::toolkit::Model;
use super::{NativeExportRuntime, PrismStudio};
use prism_project::{VIDEO_EFFECTS, VideoEffect, VideoEffectKind};

type TestResult<T = ()> = Result<T, Box<dyn std::error::Error>>;

fn stack(runtime: &NativeExportRuntime) -> Vec<VideoEffect> {
    let project = runtime.project.borrow();
    project
        .as_ref()
        .and_then(|project| {
            let clip = project.sequences.values().next()?.tracks[0].clips.first()?;
            Some(project.clip_effects(clip.id).to_vec())
        })
        .unwrap_or_default()
}

fn catalog(name: &str) -> TestResult<usize> {
    VIDEO_EFFECTS
        .iter()
        .position(|kind| kind.name() == name)
        .ok_or_else(|| format!("no {name} in the catalogue").into())
}

fn limits(ui: &PrismStudio, index: usize) -> String {
    ui.get_clip_effects()
        .row_data(index)
        .map(|item| item.limits.to_string())
        .unwrap_or_default()
}

pub(super) fn exercise(
    ui: &PrismStudio,
    runtime: &NativeExportRuntime,
    window: &TestWindow,
) -> TestResult {
    let depth = runtime.undo.borrow().len();
    let before = stack(runtime);
    ui.set_active_workspace("EDIT".into());
    ui.set_selected_clips(String::new().into());
    ui.invoke_clip_selected(0);
    let base = before.len();
    for name in ["Mask", "Black & White"] {
        runtime.handle(&format!("effect.apply.{}", catalog(name)?), ui)?;
    }
    assert_eq!(stack(runtime).len(), base + 2, "{}", ui.get_feedback());
    assert!(ui.get_clip_effects().row_count() >= base + 2);
    assert!(limits(ui, base).is_empty(), "a new mask cuts the clip");

    // The Mode row's Limit Next Effect switches the mask over. A tall
    // window keeps the mask's settings in view.
    let monitor = ui.get_monitor_height();
    window.set_size(1440, 1800);
    ui.set_monitor_height(1550.0);
    ui.set_inspector_open(true);
    ui.set_inspector_tab("Properties".into());
    ui.set_inspector_section("Clip".into());
    draw(window, "EFFECT_MASK_MODE");
    let button = window
        .probe()
        .limit_next_effect
        .ok_or("the Mode row is not drawn")?;
    window.click(button.center())?;
    assert!(stack(runtime)[base].limits_next, "{}", ui.get_feedback());
    assert_eq!(limits(ui, base), "Black & White");
    assert_eq!(ui.get_feedback().as_str(), "Mask now limits Black & White");
    assert_eq!(runtime.undo.borrow().len(), depth + 3, "one step");
    draw(window, "EFFECT_MASK_MODE");
    window.set_size(1440, 900);
    ui.set_monitor_height(monitor);
    ui.invoke_clip_selected(0);

    // With the effect below bypassed, the mask has nothing to limit yet.
    runtime
        .handle(&format!("effect.toggle.{}", base + 1), ui)
        .map_err(|error| format!("toggle: {error} (clip {})", ui.get_selected_clip_index()))?;
    assert_eq!(limits(ui, base), "nothing");
    runtime.apply_history(ui, false)?;
    ui.invoke_clip_selected(0);
    assert_eq!(limits(ui, base), "Black & White");

    // Only shape masks limit; switching back cuts the clip again.
    let refused = runtime.handle(&format!("effect.limit.{}", base + 1), ui);
    assert_eq!(
        refused,
        Err("Only a Mask or Path Mask can limit an effect".to_owned())
    );
    runtime
        .handle(&format!("effect.limit.{base}"), ui)
        .map_err(|error| format!("limit: {error} (clip {})", ui.get_selected_clip_index()))?;
    assert!(!stack(runtime)[base].limits_next);
    assert_eq!(ui.get_feedback().as_str(), "Mask cuts the clip again");
    assert!(matches!(
        stack(runtime)[base].kind,
        VideoEffectKind::Mask { .. }
    ));

    while runtime.undo.borrow().len() > depth {
        runtime.apply_history(ui, false)?;
    }
    runtime.redo.borrow_mut().clear();
    assert_eq!(stack(runtime), before);
    Ok(())
}
