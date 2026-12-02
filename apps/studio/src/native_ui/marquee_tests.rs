//! Marquee selection: with the Selection tool, dragging a box from empty
//! timeline space selects every clip it touches. Runs inside the offscreen
//! workspace test on its single one-second V1 clip, split in two here.

use super::familiarity_tests::{drag, draw};
use super::{NativeExportRuntime, PrismStudio};
use slint::Model;
use slint::platform::software_renderer::MinimalSoftwareWindow;
use slint::platform::{PointerEventButton, WindowEvent};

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
    window: &MinimalSoftwareWindow,
) -> TestResult {
    let depth = runtime.undo.borrow().len();
    window.set_size(slint::PhysicalSize::new(1440, 900));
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

    // V1 runs along y = 515, the clips meet near x = 965 and the space
    // below V1 is empty. A box from there across the cut takes both clips.
    drag(window, (900.0, 600.0), (1_020.0, 505.0));
    assert_eq!(selected(ui), [true, true], "{}", ui.get_feedback());
    assert_eq!(ui.get_feedback(), "Selected 2 clips");
    assert!(ui.get_selected_clip_index() >= 0, "the inspector follows");

    // A box over the first clip only replaces the selection with it.
    drag(window, (600.0, 600.0), (700.0, 505.0));
    assert_eq!(selected(ui), [true, false], "{}", ui.get_feedback());
    assert_eq!(ui.get_selected_clip_index(), 0);

    // Shift adds what the box touches to the selection.
    let (left, right) = (0.8_f32, 0.9_f32);
    ui.invoke_timeline_marquee(left, right, 0.2, 0.4, true);
    assert_eq!(selected(ui), [true, true], "{}", ui.get_feedback());

    // A box that touches no clip clears the selection.
    drag(window, (600.0, 620.0), (900.0, 580.0));
    assert_eq!(selected(ui), [false, false], "{}", ui.get_feedback());
    assert_eq!(ui.get_selected_clip_index(), -1);
    assert_eq!(ui.get_feedback(), "No clips selected");

    // A plain click in empty space still moves the playhead.
    ui.invoke_seek(0.0);
    let position = slint::LogicalPosition::new(1_100.0, 600.0);
    let button = PointerEventButton::Left;
    window.dispatch_event(WindowEvent::PointerMoved { position });
    window.dispatch_event(WindowEvent::PointerPressed { position, button });
    window.dispatch_event(WindowEvent::PointerReleased { position, button });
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
