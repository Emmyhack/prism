//! Marquee selection: with the Selection tool, dragging a box from empty
//! timeline space selects every clip it touches. Runs inside the offscreen
//! workspace test on its single one-second V1 clip, split in two here.

use super::egui_ui::test_window::TestWindow;
use super::familiarity_tests::{drag, draw, lane, track_named};
use super::toolkit::Model;
use super::{NativeExportRuntime, PrismStudio};

type TestResult<T = ()> = Result<T, Box<dyn std::error::Error>>;

fn selected(ui: &PrismStudio) -> Vec<bool> {
    ui.get_timeline_clips()
        .iter()
        .map(|clip| clip.selected)
        .collect()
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
    ui.set_timeline_zoom(1.0);
    ui.set_timeline_offset(0.0);
    ui.set_selected_clip_index(0);
    ui.invoke_seek(0.5);
    ui.invoke_command_invoked("timeline.split".into());
    assert_eq!(
        ui.get_timeline_clips().row_count(),
        2,
        "{}",
        ui.get_feedback()
    );
    ui.set_active_tool("V".into());
    ui.set_selected_clips(String::new().into());
    ui.set_selected_clip_index(-1);
    draw(window, "TIMELINE_CLICKS");

    // Points at a sequence ratio, `below` points under V1's middle; the
    // clips meet at 0.5 and the space well below V1 is empty.
    let v1 = track_named(ui, "V1")?;
    let at = |ratio: f32, below: f32| -> TestResult<egui::Pos2> {
        let point = lane(window, ratio, v1)?;
        Ok(egui::pos2(point.x, point.y + below))
    };
    // A box from empty space across the cut takes both clips.
    drag(window, at(0.42, 85.0)?, at(0.565, -10.0)?)?;
    assert_eq!(selected(ui), [true, true], "{}", ui.get_feedback());
    assert_eq!(ui.get_feedback(), "Selected 2 clips");
    assert!(ui.get_selected_clip_index() >= 0, "the inspector follows");

    // A box over the first clip only replaces the selection with it.
    drag(window, at(0.062, 85.0)?, at(0.18, -10.0)?)?;
    assert_eq!(selected(ui), [true, false], "{}", ui.get_feedback());
    assert_eq!(ui.get_selected_clip_index(), 0);

    // Shift adds what the box touches to the selection.
    let (left, right) = (0.8_f32, 0.9_f32);
    ui.invoke_timeline_marquee(left, right, 0.2, 0.4, true);
    assert_eq!(selected(ui), [true, true], "{}", ui.get_feedback());

    // A box that touches no clip clears the selection.
    drag(window, at(0.062, 105.0)?, at(0.42, 65.0)?)?;
    assert_eq!(selected(ui), [false, false], "{}", ui.get_feedback());
    assert_eq!(ui.get_selected_clip_index(), -1);
    assert_eq!(ui.get_feedback(), "No clips selected");

    // A plain click in empty space still moves the playhead.
    ui.invoke_seek(0.0);
    window.click(at(0.661, 85.0)?)?;
    assert!(runtime.playhead.get().as_seconds_f64() > 0.5, "click seeks");

    while runtime.undo.borrow().len() > depth {
        runtime.apply_history(ui, false)?;
    }
    runtime.redo.borrow_mut().clear();
    ui.set_selected_clips(String::new().into());
    ui.set_selected_clip_index(-1);
    runtime.update_inspector(ui);
    Ok(())
}
