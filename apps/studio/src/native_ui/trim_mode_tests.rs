//! Trim mode in the offscreen workspace test: Shift+T opens it at the cut
//! made in V1's clip, both frames decode, Ctrl/⌘ arrows roll and ripple the
//! edit as undoable steps, undo moves Trim mode with the edit, and Shift+T
//! closes it.

use super::egui_ui::test_window::TestWindow;
use super::familiarity_tests::draw;
use super::trim_mode::TrimSide;
use super::{NativeExportRuntime, PrismStudio};
use crate::native_ui::active_sequence::ActiveSequence as _;
use prism_timeline::RationalTime;

type TestResult<T = ()> = Result<T, Box<dyn std::error::Error>>;

/// V1's first two clips as (timeline start, length).
fn v1_clips(runtime: &NativeExportRuntime) -> TestResult<[(RationalTime, RationalTime); 2]> {
    let project = runtime.project.borrow();
    let sequence = project
        .as_ref()
        .and_then(|project| project.active_sequence())
        .ok_or("no sequence")?;
    let clips = &sequence.tracks.first().ok_or("no V1")?.clips;
    let timing = |index: usize| -> TestResult<(RationalTime, RationalTime)> {
        let clip = clips.get(index).ok_or("V1 needs two clips")?;
        Ok((clip.timeline_start, clip.timeline_duration()?))
    };
    Ok([timing(0)?, timing(1)?])
}

fn edit_time(runtime: &NativeExportRuntime) -> TestResult<RationalTime> {
    Ok(runtime
        .trim
        .borrow()
        .as_ref()
        .ok_or("Trim mode is closed")?
        .edit
        .time)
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
    ui.set_selected_clip_index(0);
    ui.invoke_seek(0.5);
    ui.invoke_command_invoked("timeline.split".into());
    let [first, second] = v1_clips(runtime)?;
    let cut = second.0;
    assert_eq!(first.0.checked_add(first.1)?, cut, "the halves touch");

    // Shift+T opens Trim mode at the cut, rolling by default.
    ui.invoke_seek(0.1);
    assert!(ui.invoke_edit_shortcut("t".into(), false, true, false));
    assert_eq!(edit_time(runtime)?, cut, "{}", ui.get_feedback());
    assert_eq!(runtime.playhead.get(), cut);
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(20);
    loop {
        runtime.poll(ui);
        let decoded = runtime
            .trim
            .borrow()
            .as_ref()
            .is_some_and(|session| session.frames.iter().all(|frame| frame.image.is_some()));
        if decoded {
            break;
        }
        if std::time::Instant::now() > deadline {
            return Err("Trim mode's frames never decoded".into());
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    draw(window, "TRIM_MODE");
    let captions = runtime
        .trim
        .borrow()
        .as_ref()
        .map(|session| session.frames.each_ref().map(|frame| frame.caption.clone()))
        .ok_or("Trim mode closed")?;
    assert!(captions[0].starts_with("Out ") && captions[1].starts_with("In "));

    // Ctrl/⌘ → rolls the edit one frame later: one undoable step.
    let frame = runtime.frame_duration();
    assert!(ui.invoke_edit_shortcut("Right".into(), true, false, false));
    let [rolled_first, rolled_second] = v1_clips(runtime)?;
    assert_eq!(
        rolled_first.1,
        first.1.checked_add(frame)?,
        "{}",
        ui.get_feedback()
    );
    assert_eq!(rolled_second.0, cut.checked_add(frame)?);
    assert_eq!(rolled_second.1, second.1.checked_sub(frame)?);
    assert_eq!(edit_time(runtime)?, rolled_second.0);
    assert_eq!(runtime.undo.borrow().len(), depth + 2);

    // Out ripples: five frames off the outgoing clip pull the incoming
    // clip, whose length is unchanged, five frames earlier.
    ui.invoke_command_invoked("trim.side.out".into());
    assert_eq!(
        runtime.trim.borrow().as_ref().map(|session| session.side),
        Some(TrimSide::Out)
    );
    assert!(ui.invoke_edit_shortcut("Left".into(), true, true, false));
    let five = frame.checked_mul_i64(5)?;
    let [rippled_first, rippled_second] = v1_clips(runtime)?;
    assert_eq!(rippled_first.1, rolled_first.1.checked_sub(five)?);
    assert_eq!(rippled_second.0, rolled_second.0.checked_sub(five)?);
    assert_eq!(rippled_second.1, rolled_second.1);
    assert_eq!(edit_time(runtime)?, rippled_second.0);

    // Undo follows the edit back to the cut.
    runtime.apply_history(ui, false)?;
    runtime.apply_history(ui, false)?;
    runtime.poll(ui);
    assert_eq!(edit_time(runtime)?, cut);

    // Shift+T again closes Trim mode.
    assert!(ui.invoke_edit_shortcut("t".into(), false, true, false));
    assert!(runtime.trim.borrow().is_none());
    while runtime.undo.borrow().len() > depth {
        runtime.apply_history(ui, false)?;
    }
    runtime.redo.borrow_mut().clear();
    ui.set_selected_clip_index(-1);
    Ok(())
}
