//! The Effects browser and the effect stack in Effect Controls. Runs inside
//! the offscreen workspace test on its V1 clip.

use super::egui_ui::test_window::TestWindow;
use super::familiarity_tests::draw;
use super::toolkit::Model;
use super::{NativeExportRuntime, PrismStudio};
use prism_project::{VideoEffect, VideoEffectKind};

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
    window: &TestWindow,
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
    assert_eq!(ui.get_effect_catalog().row_count(), 7);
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

/// The Colour panel edits the clip's Basic Colour, Curves and Colour Wheels
/// effects, adding each on first use, one undoable step per change.
pub(super) fn colour(
    ui: &PrismStudio,
    runtime: &NativeExportRuntime,
    window: &TestWindow,
) -> TestResult {
    let depth = runtime.undo.borrow().len();
    ui.set_active_workspace("EDIT".into());
    ui.set_inspector_open(true);
    ui.set_inspector_tab("Colour".into());
    ui.set_selected_clips(String::new().into());
    ui.set_selected_clip_index(0);
    ui.invoke_clip_selected(0);
    assert!(ui.get_colour_clip(), "a video clip is selected");
    assert_eq!(
        ui.get_colour_wheels().iter().collect::<Vec<f32>>(),
        [0.0; 6]
    );

    run(ui, "colour.set.wheels.0=240,1=0.3");
    assert_eq!(names(runtime), ["Colour Wheels"], "{}", ui.get_feedback());
    assert_eq!(runtime.undo.borrow().len(), depth + 1, "one step");
    assert_eq!(
        ui.get_colour_wheels().iter().take(2).collect::<Vec<f32>>(),
        [240.0, 0.3]
    );
    // The same section edits the same effect rather than adding another.
    run(ui, "colour.set.wheels.5=0.1");
    run(ui, "colour.set.curves.2=0.6");
    run(ui, "colour.set.basic.0=0.5");
    assert_eq!(names(runtime), ["Colour Wheels", "Curves", "Basic Colour"]);
    assert_eq!(runtime.undo.borrow().len(), depth + 4);
    assert!(matches!(
        stack(runtime)[1].kind,
        VideoEffectKind::Curves { curves } if (curves[0][2] - 0.6).abs() < 1e-6
    ));
    // Out of range is refused and changes nothing.
    run(ui, "colour.set.wheels.1=2");
    assert_eq!(ui.get_feedback(), "Shadows amount must be from 0 to 1");
    assert_eq!(runtime.undo.borrow().len(), depth + 4);
    draw(window, "COLOUR");
    run(ui, "colour.reset.wheels");
    assert_eq!(
        ui.get_colour_wheels().iter().collect::<Vec<f32>>(),
        [0.0; 6]
    );
    assert_eq!(names(runtime).len(), 3, "reset keeps the effect, neutral");
    // Effect Controls shows the wheels' values as ordinary settings.
    assert_eq!(
        ui.get_clip_effects()
            .row_data(0)
            .and_then(|row| row.params.row_data(5))
            .map(|param| param.label.to_string()),
        Some("Highlights amount".to_owned())
    );

    ui.set_selected_clip_index(-1);
    ui.invoke_clip_selected(-1);
    assert!(!ui.get_colour_clip());
    run(ui, "colour.set.basic.0=1");
    assert!(
        ui.get_feedback().contains("Select"),
        "{}",
        ui.get_feedback()
    );

    while runtime.undo.borrow().len() > depth {
        runtime.apply_history(ui, false)?;
    }
    runtime.redo.borrow_mut().clear();
    assert!(stack(runtime).is_empty());
    ui.set_inspector_tab("Properties".into());
    Ok(())
}
