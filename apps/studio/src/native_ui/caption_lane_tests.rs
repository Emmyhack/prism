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
    snap_and_split(ui, runtime, window, &before)
}

/// A move ending a few points from the playhead lands exactly on it, and
/// the lane's menu splits a caption at the playhead.
fn snap_and_split(
    ui: &PrismStudio,
    runtime: &NativeExportRuntime,
    window: &TestWindow,
    before: &[(RationalTime, RationalTime)],
) -> TestResult {
    let (start, duration) = before[0];
    // Off the frame grid, so only snapping can land there.
    let playhead = start.checked_add(RationalTime::new(1, 7)?)?;
    runtime.seek_time(ui, playhead);
    draw(window, "CAPTION_LANE_PLAYHEAD");
    let shape = block(window, 0)?;
    #[allow(clippy::cast_possible_truncation)]
    let per_second = shape.width() / duration.as_seconds_f64() as f32;
    let reach = per_second / 7.0 - 3.0;
    let from = shape.center();
    drag(
        window,
        from,
        pos2(from.x + reach, from.y),
        "CAPTION_LANE_SNAP",
    )?;
    assert!(ui.get_snap_enabled());
    assert_eq!(timings(runtime)[0].0, playhead, "{}", ui.get_feedback());
    ui.invoke_command_invoked("edit.undo".into());
    assert_eq!(timings(runtime), before);

    draw(window, "CAPTION_LANE_UNSNAPPED");
    window.right_click(block(window, 0)?.center())?;
    draw(window, "CAPTION_LANE_MENU");
    let split = window
        .probe()
        .caption_lane_menu
        .first()
        .copied()
        .ok_or("missing lane menu")?;
    window.click(split.center())?;
    draw(window, "CAPTION_LANE_SPLIT");
    let parts = timings(runtime);
    assert_eq!(parts.len(), before.len() + 1, "{}", ui.get_feedback());
    assert_eq!(parts[1].0, playhead);
    ui.invoke_command_invoked("edit.undo".into());
    assert_eq!(timings(runtime), before);
    edit_text(ui, runtime, window)
}

fn first_text(runtime: &NativeExportRuntime) -> Option<String> {
    let project = runtime.project.borrow();
    let project = project.as_ref()?;
    let id = *project.sequences.keys().next()?;
    Some(project.captions(id).first()?.text.clone())
}

/// Double-clicking a caption edits its text in place: Enter saves (lines
/// typed as `one / two`), Escape cancels.
fn edit_text(ui: &PrismStudio, runtime: &NativeExportRuntime, window: &TestWindow) -> TestResult {
    let original = first_text(runtime).ok_or("no caption")?;
    let depth = runtime.undo.borrow().len();
    window.double_click(block(window, 0)?.center())?;
    draw(window, "CAPTION_LANE_EDIT");
    assert!(
        window.probe().caption_lane_editor.is_some(),
        "the field opens"
    );
    window.key(egui::Key::A, egui::Modifiers::COMMAND)?;
    window.type_text("Lane edit / Second")?;
    window.key(egui::Key::Enter, egui::Modifiers::NONE)?;
    draw(window, "CAPTION_LANE_EDITED");
    assert_eq!(
        first_text(runtime).as_deref(),
        Some("Lane edit\nSecond"),
        "{}",
        ui.get_feedback()
    );
    assert_eq!(runtime.undo.borrow().len(), depth + 1);
    ui.invoke_command_invoked("edit.undo".into());
    assert_eq!(first_text(runtime), Some(original.clone()));

    draw(window, "CAPTION_LANE_EDIT_AGAIN");
    window.double_click(block(window, 0)?.center())?;
    draw(window, "CAPTION_LANE_EDIT_OPEN");
    window.type_text(" discarded")?;
    window.key(egui::Key::Escape, egui::Modifiers::NONE)?;
    draw(window, "CAPTION_LANE_EDIT_CANCELLED");
    assert_eq!(first_text(runtime), Some(original));
    assert_eq!(runtime.undo.borrow().len(), depth);
    other_lanes(ui, runtime, window)
}

/// Another track with captions gets its own lane; clicking a caption there
/// makes that track active.
fn other_lanes(ui: &PrismStudio, runtime: &NativeExportRuntime, window: &TestWindow) -> TestResult {
    let captions = timings(runtime);
    let depth = runtime.undo.borrow().len();
    ui.invoke_command_invoked("caption.track_add".into());
    draw(window, "CAPTION_LANES");
    let probe = window.probe();
    assert_eq!(ui.caption_tracks().1, 1, "{}", ui.get_feedback());
    assert_eq!(probe.caption_lanes.len(), 2, "Captions and the new track");
    assert!(
        probe.caption_lane_blocks.is_empty(),
        "the new track is empty"
    );
    assert_eq!(probe.caption_other_blocks.len(), captions.len());

    let other = probe
        .caption_other_blocks
        .first()
        .copied()
        .ok_or("no block")?;
    window.click(other.center())?;
    draw(window, "CAPTION_LANES_SWITCHED");
    assert_eq!(ui.caption_tracks().1, 0, "{}", ui.get_feedback());
    assert_eq!(ui.get_selected_caption(), 0);
    let probe = window.probe();
    assert_eq!(probe.caption_lanes.len(), 1, "the empty track has no lane");
    assert_eq!(probe.caption_lane_blocks.len(), captions.len());

    while runtime.undo.borrow().len() > depth {
        ui.invoke_command_invoked("edit.undo".into());
    }
    assert_eq!(ui.caption_tracks().0, ["Captions"]);
    own_style(ui, runtime, window)
}

/// The selected caption's own style and the sequence's.
fn styles(
    runtime: &NativeExportRuntime,
) -> Option<(
    Vec<Option<prism_project::CaptionStyle>>,
    Option<prism_project::CaptionStyle>,
)> {
    let project = runtime.project.borrow();
    let project = project.as_ref()?;
    let id = *project.sequences.keys().next()?;
    Some((
        project
            .captions(id)
            .iter()
            .map(|caption| caption.style)
            .collect(),
        project.caption_style(id),
    ))
}

/// The Style popup's This Caption choice styles only the selected caption;
/// All Tracks makes it use the sequence's style again.
fn own_style(ui: &PrismStudio, runtime: &NativeExportRuntime, window: &TestWindow) -> TestResult {
    let depth = runtime.undo.borrow().len();
    let (before, sequence) = styles(runtime).ok_or("no project")?;
    assert!(before.iter().all(Option::is_none));
    window.click(block(window, 0)?.center())?;
    draw(window, "CAPTION_OWN_STYLE_SELECT");
    let button = window
        .probe()
        .caption_style
        .ok_or("missing caption Style button")?;
    window.click(button.center())?;
    draw(window, "CAPTION_OWN_STYLE_OPEN");
    let scope = window.probe().caption_style_scope;
    assert_eq!(scope.len(), 2, "All Tracks and This Caption");
    window.click(scope[1].center())?;
    draw(window, "CAPTION_OWN_STYLE_ON");
    let broadcast = window
        .probe()
        .caption_presets
        .iter()
        .find(|(name, _)| *name == "Broadcast")
        .map(|(_, rect)| rect.center())
        .ok_or("missing Broadcast preset")?;
    window.click(broadcast)?;
    draw(window, "CAPTION_OWN_STYLE_BROADCAST");
    let (own, after) = styles(runtime).ok_or("no project")?;
    assert_eq!(
        own[0],
        Some(prism_project::CaptionStyle::PRESETS[1].1),
        "{}",
        ui.get_feedback()
    );
    assert!(own[1..].iter().all(Option::is_none), "only that caption");
    assert_eq!(after, sequence, "the sequence's style stays put");

    window.click(window.probe().caption_style_scope[0].center())?;
    draw(window, "CAPTION_OWN_STYLE_OFF");
    assert_eq!(styles(runtime).ok_or("no project")?.0, before);
    window.key(egui::Key::Escape, egui::Modifiers::NONE)?;
    draw(window, "CAPTION_OWN_STYLE_DONE");
    while runtime.undo.borrow().len() > depth {
        ui.invoke_command_invoked("edit.undo".into());
    }
    Ok(())
}
