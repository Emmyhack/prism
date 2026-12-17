//! The caption lane in Studio (`docs/QUESTIONS.md`, "Caption lane"). Runs
//! inside the offscreen workspace test after the caption track checks.

use super::egui_ui::test_window::TestWindow;
use super::familiarity_tests::draw;
use super::{NativeExportRuntime, PrismStudio};
use egui::{Pos2, pos2};
use prism_timeline::RationalTime;

type TestResult<T = ()> = Result<T, Box<dyn std::error::Error>>;

fn timings(runtime: &NativeExportRuntime) -> Vec<(RationalTime, RationalTime)> {
    let project = runtime.project.borrow();
    let Some(project) = project.as_ref() else {
        return Vec::new();
    };
    project
        .sequences
        .keys()
        .next()
        .map(|id| {
            project
                .captions(*id)
                .iter()
                .map(|caption| (caption.start, caption.duration))
                .collect()
        })
        .unwrap_or_default()
}

fn block(window: &TestWindow, index: usize) -> TestResult<egui::Rect> {
    window
        .probe()
        .caption_lane_blocks
        .get(index)
        .copied()
        .ok_or_else(|| format!("caption {index} is not in the lane").into())
}

fn drag(window: &TestWindow, from: Pos2, to: Pos2, name: &str) -> TestResult {
    window.drag(from, to)?;
    draw(window, name);
    Ok(())
}

pub(super) fn exercise(
    ui: &PrismStudio,
    runtime: &NativeExportRuntime,
    window: &TestWindow,
) -> TestResult {
    draw(window, "CAPTION_LANE");
    let before = timings(runtime);
    assert!(!before.is_empty(), "the caption checks left captions");
    assert_eq!(window.probe().caption_lane_blocks.len(), before.len());
    let depth = runtime.undo.borrow().len();

    // Clicking a caption selects it for the Captions panel.
    let first = block(window, 0)?;
    window.click(first.center())?;
    draw(window, "CAPTION_LANE_SELECT");
    assert_eq!(ui.get_selected_caption(), 0);

    // Dragging the last caption later moves it, keeping its length.
    let last = before.len() - 1;
    let shape = block(window, last)?;
    let from = shape.center();
    drag(
        window,
        from,
        pos2(from.x + 60.0, from.y),
        "CAPTION_LANE_MOVE",
    )?;
    let moved = timings(runtime);
    assert!(moved[last].0 > before[last].0, "{}", ui.get_feedback());
    assert_eq!(moved[last].1, before[last].1);
    assert_eq!(runtime.undo.borrow().len(), depth + 1);
    ui.invoke_command_invoked("edit.undo".into());
    assert_eq!(timings(runtime), before);
    draw(window, "CAPTION_LANE_UNDO");

    // Dragging its end later lengthens it; its start stays.
    let shape = block(window, last)?;
    assert!(shape.width() >= 18.0, "wide enough to trim: {shape:?}");
    let edge = pos2(shape.right() - 2.0, shape.center().y);
    drag(
        window,
        edge,
        pos2(edge.x + 50.0, edge.y),
        "CAPTION_LANE_TRIM",
    )?;
    let trimmed = timings(runtime);
    assert_eq!(trimmed[last].0, before[last].0);
    assert!(trimmed[last].1 > before[last].1, "{}", ui.get_feedback());
    ui.invoke_command_invoked("edit.undo".into());
    assert_eq!(timings(runtime), before);
    Ok(())
}
