//! Blend Mode in Studio. Runs inside the offscreen workspace test on its
//! single V1 clip.

use super::{NativeExportRuntime, PrismStudio};
use prism_project::ClipBlendMode;

type TestResult = Result<(), Box<dyn std::error::Error>>;

/// The first V1 clip's blend mode.
fn mode(runtime: &NativeExportRuntime) -> Option<ClipBlendMode> {
    let project = runtime.project.borrow();
    let project = project.as_ref()?;
    let clip = project.sequences.values().next()?.tracks[0].clips.first()?;
    Some(project.clip_blend_mode(clip.id))
}

pub(super) fn exercise(ui: &PrismStudio, runtime: &NativeExportRuntime) -> TestResult {
    let depth = runtime.undo.borrow().len();
    ui.set_active_workspace("EDIT".into());
    ui.set_selected_clip_index(0);
    ui.invoke_command_invoked("clip.blend.screen".into());
    assert_eq!(mode(runtime), Some(ClipBlendMode::Screen));
    assert_eq!(ui.get_clip_blend_mode().as_str(), "screen");
    assert_eq!(runtime.undo.borrow().len(), depth + 1);

    // Choosing the current mode again adds no history step.
    ui.invoke_command_invoked("clip.blend.screen".into());
    assert_eq!(runtime.undo.borrow().len(), depth + 1);

    runtime.apply_history(ui, false)?;
    assert_eq!(mode(runtime), Some(ClipBlendMode::Normal));
    assert_eq!(ui.get_clip_blend_mode().as_str(), "normal");
    runtime.redo.borrow_mut().clear();
    Ok(())
}
