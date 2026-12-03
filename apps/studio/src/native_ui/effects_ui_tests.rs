//! The Effects browser and the effect stack in Effect Controls. Runs inside
//! the offscreen workspace test on its V1 clip.

use super::familiarity_tests::draw;
use super::{NativeExportRuntime, PrismStudio};
use prism_project::{VideoEffect, VideoEffectKind};
use slint::Model;
use slint::platform::software_renderer::MinimalSoftwareWindow;

type TestResult<T = ()> = Result<T, Box<dyn std::error::Error>>;

/// The first V1 clip's effect stack.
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

fn names(runtime: &NativeExportRuntime) -> Vec<&'static str> {
    stack(runtime)
        .iter()
        .map(|effect| effect.kind.name())
        .collect()
}

fn run(ui: &PrismStudio, command: &str) {
    ui.set_feedback("".into());
    ui.invoke_command_invoked(command.into());
}

pub(super) fn exercise(
    ui: &PrismStudio,
    runtime: &NativeExportRuntime,
    window: &MinimalSoftwareWindow,
) -> TestResult {
    let depth = runtime.undo.borrow().len();
    ui.set_active_workspace("EDIT".into());
    ui.set_browser_tab("Effects".into());
    ui.set_selected_clips(String::new().into());
    ui.set_selected_clip_index(0);
    ui.invoke_clip_selected(0);

    // Search narrows the browser; Apply adds to the end of the stack.
    ui.invoke_effect_search("blur".into());
    assert_eq!(ui.get_effect_catalog().row_count(), 1);
    ui.invoke_effect_search("".into());
    assert_eq!(ui.get_effect_catalog().row_count(), 5);
    run(ui, "effect.apply.1");
    run(ui, "effect.apply.3");
    assert_eq!(
        names(runtime),
        ["Gaussian Blur", "Black & White"],
        "{}",
        ui.get_feedback()
    );
    assert_eq!(runtime.undo.borrow().len(), depth + 2, "one step each");
    assert_eq!(
        ui.get_clip_effects().row_count(),
        2,
        "Effect Controls lists them"
    );
    draw(window, "EFFECTS");

    // Edit a setting; out-of-range and non-numbers are refused.
    ui.invoke_effect_edit(0, 0, "25".into());
    assert_eq!(
        stack(runtime)[0].kind,
        VideoEffectKind::GaussianBlur { radius: 25.0 },
        "{}",
        ui.get_feedback()
    );
    ui.invoke_effect_edit(0, 0, "500".into());
    assert_eq!(ui.get_feedback(), "Radius must be from 0 to 100");
    ui.invoke_effect_edit(0, 0, "lots".into());
    assert!(ui.get_feedback().contains("not a number"));
    assert_eq!(
        ui.get_clip_effects()
            .row_data(0)
            .and_then(|row| row.params.row_data(0))
            .map(|param| param.value.to_string()),
        Some("25".to_owned()),
        "the field shows the stored value again"
    );

    // Bypass, reorder, reset and remove.
    run(ui, "effect.toggle.1");
    assert!(!stack(runtime)[1].enabled, "{}", ui.get_feedback());
    run(ui, "effect.up.1");
    assert_eq!(names(runtime), ["Black & White", "Gaussian Blur"]);
    run(ui, "effect.reset.1");
    assert_eq!(
        stack(runtime)[1].kind,
        VideoEffectKind::GaussianBlur { radius: 10.0 }
    );
    run(ui, "effect.remove.0");
    assert_eq!(names(runtime), ["Gaussian Blur"]);

    // With no clip selected, nothing is applied (audio clips are refused by
    // the engine; see prism-commands effect tests).
    ui.set_selected_clip_index(-1);
    ui.set_selected_clips(String::new().into());
    let before = runtime.undo.borrow().len();
    run(ui, "effect.apply.0");
    assert!(
        ui.get_feedback().contains("Select"),
        "{}",
        ui.get_feedback()
    );
    assert_eq!(runtime.undo.borrow().len(), before);

    while runtime.undo.borrow().len() > depth {
        runtime.apply_history(ui, false)?;
    }
    runtime.redo.borrow_mut().clear();
    assert!(stack(runtime).is_empty());
    ui.set_selected_clip_index(-1);
    ui.set_browser_tab("Media".into());
    Ok(())
}
