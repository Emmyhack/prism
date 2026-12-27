//! Edit › Paste Attributes in Studio. Runs inside the offscreen workspace
//! test on its single one-second V1 clip, split in two here.

use super::egui_ui::test_window::TestWindow;
use super::familiarity_tests::draw;
use super::{NativeExportRuntime, PrismStudio};
use prism_project::ClipTransform;

type TestResult<T = ()> = Result<T, Box<dyn std::error::Error>>;

fn transforms(runtime: &NativeExportRuntime) -> Vec<ClipTransform> {
    runtime
        .project
        .borrow()
        .as_ref()
        .and_then(|project| project.sequences.values().next())
        .map(|sequence| {
            sequence.tracks[0]
                .clips
                .iter()
                .map(|clip| clip.transform)
                .collect()
        })
        .unwrap_or_default()
}

pub(super) fn exercise(
    ui: &PrismStudio,
    runtime: &NativeExportRuntime,
    window: &TestWindow,
) -> TestResult {
    let depth = runtime.undo.borrow().len();
    let clipboard = runtime.clipboard.borrow().clone();
    ui.set_active_workspace("EDIT".into());
    ui.set_selected_clips(String::new().into());
    ui.set_selected_clip_index(0);
    ui.invoke_seek(0.5);
    ui.invoke_command_invoked("timeline.split".into());

    // Nothing copied yet: the dialog does not open and says why.
    *runtime.clipboard.borrow_mut() = None;
    ui.invoke_command_invoked("edit.paste_attributes".into());
    assert!(!ui.get_paste_attributes_open());
    assert!(
        ui.get_feedback().contains("Copy a clip first"),
        "{}",
        ui.get_feedback()
    );

    // Scale the first half down and copy it.
    ui.set_selected_clip_index(0);
    runtime.update_inspector(ui);
    ui.set_clip_transform_scale_x("0.5".into());
    ui.set_clip_transform_scale_y("0.5".into());
    ui.invoke_command_invoked("timeline.apply_transform".into());
    ui.invoke_command_invoked("timeline.copy".into());
    let scaled = transforms(runtime)[0];
    assert!((scaled.scale_x - 0.5).abs() < 1e-6, "{}", ui.get_feedback());

    // Paste only Motion onto the second half: Ctrl/Cmd+Alt+V opens the
    // dialog, as in Premiere (#634).
    ui.set_selected_clip_index(1);
    ui.invoke_clip_selected(1);
    window.key(
        egui::Key::V,
        egui::Modifiers::COMMAND | egui::Modifiers::ALT,
    )?;
    assert!(ui.get_paste_attributes_open(), "{}", ui.get_feedback());
    draw(window, "PASTE_ATTRIBUTES");
    ui.set_paste_attributes_keyframes(false);
    ui.set_paste_attributes_speed(false);
    ui.set_paste_attributes_fades(false);
    let before = runtime.undo.borrow().len();
    ui.invoke_command_invoked("edit.paste_attributes_apply".into());
    assert!(!ui.get_paste_attributes_open(), "{}", ui.get_feedback());
    assert_eq!(ui.get_feedback(), "Pasted attributes onto 1 clip");
    assert_eq!(transforms(runtime)[1], scaled);
    assert_eq!(runtime.undo.borrow().len(), before + 1, "one undoable step");

    // Pasting again changes nothing, so it is refused and stays open.
    ui.invoke_command_invoked("edit.paste_attributes".into());
    ui.invoke_command_invoked("edit.paste_attributes_apply".into());
    assert!(ui.get_paste_attributes_open());
    assert!(
        ui.get_feedback().contains("already match"),
        "{}",
        ui.get_feedback()
    );
    ui.set_paste_attributes_open(false);

    runtime.apply_history(ui, false)?;
    assert_eq!(transforms(runtime)[1], ClipTransform::default(), "undo");
    while runtime.undo.borrow().len() > depth {
        runtime.apply_history(ui, false)?;
    }
    runtime.redo.borrow_mut().clear();
    *runtime.clipboard.borrow_mut() = clipboard;
    ui.set_paste_attributes_keyframes(true);
    ui.set_paste_attributes_speed(true);
    ui.set_paste_attributes_fades(true);
    ui.set_selected_clips(String::new().into());
    ui.set_selected_clip_index(-1);
    runtime.update_inspector(ui);
    Ok(())
}
