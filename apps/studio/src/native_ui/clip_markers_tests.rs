//! Clip markers in Studio. Runs inside the offscreen workspace test on its
//! single one-second V1 clip.

use super::egui_ui::test_window::TestWindow;
use super::familiarity_tests::draw;
use super::toolkit::Model;
use super::{NativeExportRuntime, PrismStudio};
use prism_timeline::RationalTime;

type TestResult<T = ()> = Result<T, Box<dyn std::error::Error>>;

/// (source marker count, sequence marker count) in the project.
fn counts(runtime: &NativeExportRuntime) -> (usize, usize) {
    runtime.project.borrow().as_ref().map_or((0, 0), |project| {
        (
            project.source_markers().len(),
            project
                .sequences
                .values()
                .next()
                .map_or(0, |sequence| sequence.markers.len()),
        )
    })
}

fn flags(ui: &PrismStudio) -> Vec<Vec<f32>> {
    ui.get_timeline_clips()
        .iter()
        .map(|clip| clip.markers.iter().map(|flag| flag.at).collect())
        .collect()
}

/// Shift+M and Ctrl/Cmd+Shift+M between sequence markers.
fn navigation(ui: &PrismStudio, runtime: &NativeExportRuntime) {
    // Shift+M goes to the next sequence marker and selects it; Ctrl/Cmd+
    // Shift+M goes back. Past the last one, the playhead stays put.
    let marker_time = |index: i32| {
        runtime.project.borrow().as_ref().and_then(|project| {
            let sequence = project.sequences.values().next()?;
            Some(sequence.markers.get(usize::try_from(index).ok()?)?.time)
        })
    };
    ui.invoke_seek(0.0);
    assert!(ui.invoke_edit_shortcut("M".into(), false, true, false));
    let reached = ui.get_selected_marker_index();
    assert_eq!(
        marker_time(reached),
        Some(runtime.playhead.get()),
        "{}",
        ui.get_feedback()
    );
    assert!(runtime.playhead.get() > RationalTime::ZERO);
    let last = runtime.project.borrow().as_ref().and_then(|project| {
        project
            .sequences
            .values()
            .next()?
            .markers
            .iter()
            .map(|m| m.time)
            .max()
    });
    ui.invoke_command_invoked("playback.end".into());
    let end = runtime.playhead.get();
    if last.is_some_and(|last| last <= end) {
        assert!(ui.invoke_edit_shortcut("m".into(), false, true, false));
        assert_eq!(runtime.playhead.get(), end, "no marker after the end");
    }
    assert!(ui.invoke_edit_shortcut("m".into(), true, true, false));
    assert_eq!(marker_time(ui.get_selected_marker_index()), last);
    assert_eq!(Some(runtime.playhead.get()), last);
}

/// Colouring a clip marker and a sequence marker through `marker.color.N`.
fn colours(ui: &PrismStudio, runtime: &NativeExportRuntime) -> TestResult {
    // Colour the clip marker from the Markers panel: its row, its flag on
    // the clip and on the Source bar take the colour; undo restores amber.
    let green = super::marker_colors_ui::marker_rgb(prism_project::MarkerColor::Green);
    let amber = super::marker_colors_ui::marker_rgb(prism_project::MarkerColor::Amber);
    ui.set_selected_marker_index(-1);
    ui.set_selected_clip_marker_index(0);
    let before_colour = runtime.undo.borrow().len();
    ui.invoke_command_invoked("marker.color.6".into());
    assert_eq!(
        runtime.undo.borrow().len(),
        before_colour + 1,
        "{}",
        ui.get_feedback()
    );
    assert_eq!(
        ui.get_clip_markers().row_data(0).map(|item| item.color),
        Some(green)
    );
    let flag_colours: Vec<_> = ui
        .get_timeline_clips()
        .iter()
        .flat_map(|clip| {
            clip.markers
                .iter()
                .map(|flag| flag.color)
                .collect::<Vec<_>>()
        })
        .collect();
    assert!(flag_colours.contains(&green), "{flag_colours:?}");
    runtime.apply_history(ui, false)?;
    assert_eq!(
        ui.get_clip_markers().row_data(0).map(|item| item.color),
        Some(amber),
        "undo"
    );

    // A sequence marker takes the colour when one is selected.
    ui.set_selected_marker_index(0);
    ui.invoke_command_invoked("marker.color.3".into());
    let violet = super::marker_colors_ui::marker_rgb(prism_project::MarkerColor::Violet);
    assert_eq!(
        ui.get_timeline_markers().row_data(0).map(|item| item.color),
        Some(violet),
        "{}",
        ui.get_feedback()
    );
    runtime.apply_history(ui, false)?;
    ui.set_selected_marker_index(-1);
    Ok(())
}

fn comments(ui: &PrismStudio, runtime: &NativeExportRuntime, window: &TestWindow) -> TestResult {
    ui.set_selected_marker_index(-1);
    ui.set_selected_clip_marker_index(0);
    let tab = ui.get_browser_tab();
    ui.set_browser_tab("Markers".into());
    window.draw("MARKER_COMMENT")?;
    let field = window
        .probe()
        .marker_comment
        .ok_or("missing marker comment field")?;
    window.click(field.center())?;
    window.type_text("Source note")?;
    window.key(egui::Key::Enter, egui::Modifiers::NONE)?;
    ui.set_browser_tab(tab);
    assert_eq!(
        ui.get_clip_markers()
            .row_data(0)
            .map(|row| row.comment.to_string()),
        Some("Source note".to_owned())
    );
    runtime.apply_history(ui, false)?;

    ui.set_selected_clip_marker_index(-1);
    ui.set_selected_marker_index(0);
    runtime.set_marker_comment(ui, "Sequence note".to_owned())?;
    let comment = || {
        ui.get_timeline_markers()
            .row_data(0)
            .map(|row| row.comment.to_string())
    };
    assert_eq!(comment().as_deref(), Some("Sequence note"));
    assert!(runtime.set_marker_comment(ui, "é".repeat(2049)).is_err());
    runtime.set_marker_comment(ui, String::new())?;
    assert_eq!(comment().as_deref(), Some(""));
    runtime.apply_history(ui, false)?;
    assert_eq!(comment().as_deref(), Some("Sequence note"));
    runtime.apply_history(ui, false)?;
    ui.set_selected_marker_index(-1);
    Ok(())
}

/// The source marker's time and the sequence marker times, by ID.
fn marker_times(runtime: &NativeExportRuntime) -> Vec<(prism_core::MarkerId, RationalTime)> {
    runtime
        .project
        .borrow()
        .as_ref()
        .map_or_else(Vec::new, |project| {
            let sequence = project.sequences.values().next().map(|s| s.markers.clone());
            sequence
                .unwrap_or_default()
                .into_iter()
                .map(|marker| (marker.id, marker.time))
                .chain(
                    project
                        .source_markers()
                        .into_iter()
                        .map(|marker| (marker.id, marker.time)),
                )
                .collect()
        })
}

/// Dragging a ruler flag and Move to Playhead move markers; Show and
/// Colour filter the Markers panel.
fn moves_and_filters(
    ui: &PrismStudio,
    runtime: &NativeExportRuntime,
    window: &TestWindow,
) -> TestResult {
    let before = marker_times(runtime);
    let first = runtime
        .project
        .borrow()
        .as_ref()
        .and_then(|project| Some(project.sequences.values().next()?.markers.first()?.id))
        .ok_or("no sequence marker")?;
    ui.set_active_workspace("EDIT".into());
    draw(window, "MARKER_FLAGS");
    let probe = window.probe();
    let flag = probe
        .first_marker_flag
        .ok_or("first marker flag not drawn")?;
    let (_, view) = probe.lanes.ok_or("the timeline is not drawn")?;
    super::familiarity_tests::drag(
        window,
        flag.center(),
        egui::pos2(view.x(0.9), flag.center().y),
    )?;
    let moved = marker_times(runtime);
    let time = |times: &[(prism_core::MarkerId, RationalTime)], id| {
        times
            .iter()
            .find(|(found, _)| *found == id)
            .map(|found| found.1)
    };
    let length = runtime
        .project
        .borrow()
        .as_ref()
        .and_then(|project| project.sequences.values().next()?.duration().ok())
        .ok_or("no sequence")?;
    let landed = time(&moved, first).ok_or("marker lost")?;
    assert!(
        (landed.as_seconds_f64() / length.as_seconds_f64() - 0.9).abs() < 0.05,
        "flag dragged to 90%: {landed:?} of {length:?} ({})",
        ui.get_feedback()
    );
    assert_eq!(runtime.playhead.get(), landed, "the playhead follows");
    assert_eq!(moved.len(), before.len());
    runtime.apply_history(ui, false)?;
    assert_eq!(marker_times(runtime), before, "undo puts it back");

    // Move to Playhead: a clip marker moves in source time on its clip; off
    // that clip it is refused.
    let row = ui
        .get_clip_markers()
        .iter()
        .position(|marker| marker.ratio > 0.5)
        .ok_or("no clip marker on the second piece")?;
    ui.set_selected_marker_index(-1);
    ui.set_selected_clip_marker_index(i32::try_from(row)?);
    ui.invoke_seek(0.25);
    ui.invoke_command_invoked("marker.move_to_playhead".into());
    assert_eq!(marker_times(runtime), before, "{}", ui.get_feedback());
    ui.set_selected_clip_marker_index(i32::try_from(row)?);
    ui.invoke_seek(0.9);
    ui.invoke_command_invoked("marker.move_to_playhead".into());
    let after = marker_times(runtime);
    let changed: Vec<_> = after
        .iter()
        .filter(|entry| !before.contains(entry))
        .collect();
    assert_eq!(changed.len(), 1, "{}", ui.get_feedback());
    assert!(
        (changed[0].1.as_seconds_f64() - 0.9).abs() < 0.05,
        "{changed:?}"
    );
    assert!(
        ui.get_selected_clip_marker_index() >= 0,
        "it stays selected"
    );
    runtime.apply_history(ui, false)?;
    assert_eq!(marker_times(runtime), before);

    filters(ui, window)
}

/// Show and Colour filter the Markers panel's lists.
fn filters(ui: &PrismStudio, window: &TestWindow) -> TestResult {
    use super::egui_ui::markers_panel::{MarkerFilter, MarkerKind};
    let tab = ui.get_browser_tab();
    ui.set_browser_tab("Markers".into());
    let listed = |filter: MarkerFilter| -> TestResult<Vec<(bool, i32)>> {
        window.filter_markers(filter);
        window.draw("MARKER_FILTERS")?;
        Ok(window.probe().marker_rows)
    };
    let all = listed(MarkerFilter::default())?;
    assert!(
        all.iter().any(|row| row.0) && all.iter().any(|row| !row.0),
        "{all:?}"
    );
    let clips = listed(MarkerFilter {
        kind: MarkerKind::Clip,
        ..MarkerFilter::default()
    })?;
    assert!(
        !clips.is_empty() && clips.iter().all(|row| row.0),
        "{clips:?}"
    );
    let sequence = listed(MarkerFilter {
        kind: MarkerKind::Sequence,
        ..MarkerFilter::default()
    })?;
    assert!(!sequence.is_empty() && sequence.iter().all(|row| !row.0));
    let none = listed(MarkerFilter {
        colour: Some(prism_project::MarkerColor::Cyan),
        ..MarkerFilter::default()
    })?;
    assert!(none.is_empty(), "no cyan markers: {none:?}");
    window.filter_markers(MarkerFilter::default());
    ui.set_browser_tab(tab);
    Ok(())
}

pub(super) fn exercise(
    ui: &PrismStudio,
    runtime: &NativeExportRuntime,
    window: &TestWindow,
) -> TestResult {
    let depth = runtime.undo.borrow().len();
    let before = counts(runtime);
    ui.set_active_workspace("EDIT".into());
    ui.set_focused_panel("timeline".into());
    ui.set_selected_clips(String::new().into());

    // M with the clip selected and the playhead over it marks the clip.
    ui.set_selected_clip_index(0);
    ui.invoke_seek(0.75);
    assert!(ui.invoke_edit_shortcut("m".into(), false, false, false));
    assert_eq!(
        counts(runtime),
        (before.0 + 1, before.1),
        "{}",
        ui.get_feedback()
    );
    assert_eq!(ui.get_clip_markers().row_count(), 1);
    let on_clip = flags(ui);
    assert!(
        on_clip[0].len() == 1 && (on_clip[0][0] - 0.75).abs() < 0.05,
        "{on_clip:?}"
    );
    draw(window, "CLIP_MARKERS");

    // Split before it: the marker now shows on the right-hand piece only,
    // because it lives on the source.
    ui.invoke_seek(0.5);
    ui.invoke_command_invoked("timeline.split".into());
    let split = flags(ui);
    assert!(split[0].is_empty() && split[1].len() == 1, "{split:?}");

    // With no clip selected, M adds a sequence marker as before.
    ui.set_selected_clip_index(-1);
    assert!(ui.invoke_edit_shortcut("m".into(), false, false, false));
    assert_eq!(counts(runtime), (before.0 + 1, before.1 + 1));

    navigation(ui, runtime);

    // In the Source monitor, M marks the source at its playhead.
    runtime.select_media(ui, 0);
    runtime.source_duration.set(RationalTime::from_integer(1));
    runtime.source_position.set(RationalTime::new(1, 4)?);
    ui.set_source_ready(true);
    ui.set_focused_panel("upper".into());
    let inspector = ui.get_inspector_open();
    ui.set_inspector_open(false); // The Source tab is in front.
    assert!(ui.invoke_edit_shortcut("m".into(), false, false, false));
    assert_eq!(counts(runtime).0, before.0 + 2, "{}", ui.get_feedback());
    runtime.update_source_labels(ui);
    assert_eq!(ui.get_source_marker_ratios().row_count(), 2);
    ui.set_inspector_open(inspector);

    comments(ui, runtime, window)?;
    colours(ui, runtime)?;
    moves_and_filters(ui, runtime, window)?;

    // Rename and delete from the Markers panel; undo restores.
    ui.set_focused_panel("timeline".into());
    ui.set_selected_clip_marker_index(0);
    ui.set_clip_marker_label("Laugh".into());
    ui.invoke_command_invoked("clip.rename_marker".into());
    assert_eq!(
        ui.get_clip_markers()
            .row_data(0)
            .map(|item| item.label.to_string()),
        Some("Laugh".to_owned()),
        "{}",
        ui.get_feedback()
    );
    ui.set_selected_clip_marker_index(0);
    ui.invoke_command_invoked("clip.delete_marker".into());
    assert_eq!(counts(runtime).0, before.0 + 1);
    runtime.apply_history(ui, false)?;
    assert_eq!(counts(runtime).0, before.0 + 2, "undo");

    while runtime.undo.borrow().len() > depth {
        runtime.apply_history(ui, false)?;
    }
    runtime.redo.borrow_mut().clear();
    assert_eq!(counts(runtime), before);
    ui.set_selected_clip_index(-1);
    runtime.update_inspector(ui);
    Ok(())
}
