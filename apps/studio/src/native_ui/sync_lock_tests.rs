//! The sync-lock toggle on each track header. Runs inside the offscreen
//! workspace test on its single V1 clip.

use super::egui_ui::test_window::TestWindow;
use super::familiarity_tests::draw;
use super::toolkit::Model;
use super::{NativeExportRuntime, PrismStudio};

type TestResult<T = ()> = Result<T, Box<dyn std::error::Error>>;

/// (header shows sync-locked, project says sync-locked) for V1.
fn v1(ui: &PrismStudio, runtime: &NativeExportRuntime) -> (bool, bool) {
    let shown = ui
        .get_tracks()
        .row_data(0)
        .is_some_and(|track| track.sync_locked);
    let stored = runtime
        .project
        .borrow()
        .as_ref()
        .and_then(|project| {
            let sequence = project.sequences.values().next()?;
            Some(project.is_sync_locked(sequence.tracks.first()?.id))
        })
        .unwrap_or(false);
    (shown, stored)
}

pub(super) fn exercise(
    ui: &PrismStudio,
    runtime: &NativeExportRuntime,
    window: &TestWindow,
) -> TestResult {
    let depth = runtime.undo.borrow().len();
    window.set_size(1440, 900);
    ui.set_active_workspace("EDIT".into());
    ui.set_layout_preset("Editing".into());
    draw(window, "TIMELINE_CLICKS");
    assert_eq!(v1(ui, runtime), (true, true), "on by default");

    // The button after V1's eye: one click turns sync-lock off, one undoable step.
    let header = window
        .probe()
        .track_headers
        .first()
        .copied()
        .flatten()
        .ok_or("no V1 header")?;
    let sync = egui::pos2(header.left() + 103.0, header.center().y);
    window.click(sync)?;
    assert_eq!(v1(ui, runtime), (false, false), "{}", ui.get_feedback());
    assert_eq!(runtime.undo.borrow().len(), depth + 1);
    window.click(sync)?;
    assert_eq!(v1(ui, runtime), (true, true), "{}", ui.get_feedback());

    // The right-click menu's action does the same; undo restores it.
    ui.invoke_track_action(0, "sync".into());
    assert_eq!(v1(ui, runtime), (false, false));
    runtime.apply_history(ui, false)?;
    assert_eq!(v1(ui, runtime), (true, true), "undo");
    while runtime.undo.borrow().len() > depth {
        runtime.apply_history(ui, false)?;
    }
    runtime.redo.borrow_mut().clear();
    Ok(())
}
