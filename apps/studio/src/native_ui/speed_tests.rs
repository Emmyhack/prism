//! Clip speed in Studio: Clip › Speed/Duration and the Rate Stretch tool.
//! Runs inside the offscreen workspace test, after the other familiarity
//! checks, on its single one-second V1 clip.

use super::egui_ui::test_window::TestWindow;
use super::familiarity_tests::{across, drag, draw, lane, track_named};
use super::toolkit::Model;
use super::{NativeExportRuntime, PrismStudio};
use prism_timeline::RationalTime;

type TestResult<T = ()> = Result<T, Box<dyn std::error::Error>>;

/// (timeline start, source duration, speed, timeline length) of each V1 clip.
fn v1(runtime: &NativeExportRuntime) -> Vec<(f64, f64, RationalTime, f64)> {
    runtime
        .project
        .borrow()
        .as_ref()
        .and_then(|project| project.sequences.values().next())
        .map(|sequence| {
            sequence.tracks[0]
                .clips
                .iter()
                .map(|clip| {
                    (
                        clip.timeline_start.as_seconds_f64(),
                        clip.source_duration.as_seconds_f64(),
                        clip.speed,
                        clip.timeline_duration()
                            .map_or(f64::NAN, RationalTime::as_seconds_f64),
                    )
                })
                .collect()
        })
        .unwrap_or_default()
}

/// The frame sampling of V1's first clip.
fn first_sampling(runtime: &NativeExportRuntime) -> prism_project::FrameSampling {
    let project = runtime.project.borrow();
    project
        .as_ref()
        .and_then(|project| {
            let clip = project
                .sequences
                .values()
                .next()?
                .tracks
                .first()?
                .clips
                .first()?;
            Some(project.clip_frame_sampling(clip.id))
        })
        .unwrap_or_default()
}

fn undo_to(ui: &PrismStudio, runtime: &NativeExportRuntime, depth: usize) -> TestResult {
    while runtime.undo.borrow().len() > depth {
        runtime.apply_history(ui, false)?;
    }
    runtime.redo.borrow_mut().clear();
    Ok(())
}

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-9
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
    ui.set_snap_enabled(false);
    ui.set_timeline_zoom(1.0);
    ui.set_timeline_offset(0.0);
    ui.set_selected_clip_index(0);
    ui.invoke_seek(0.5);
    ui.invoke_command_invoked("timeline.split".into());
    let half = RationalTime::new(1, 2)?;
    let normal = RationalTime::from_integer(1);
    assert_eq!(v1(runtime).len(), 2, "{}", ui.get_feedback());
    ui.set_selected_clip_index(0);
    runtime.update_inspector(ui);
    assert!(
        ui.get_clip_speed().starts_with("100%"),
        "{}",
        ui.get_clip_speed()
    );

    // Speed/Duration at 50% without ripple: the clip would run into the
    // next one, so it is refused and the dialog stays open.
    ui.invoke_command_invoked("clip.speed_dialog".into());
    assert!(ui.get_speed_dialog_open());
    assert_eq!(ui.get_speed_dialog_speed(), "100%");
    assert_eq!(ui.get_speed_dialog_duration(), "1/2");
    draw(window, "SPEED_DIALOG");
    ui.set_speed_dialog_speed("50".into());
    ui.invoke_command_invoked("clip.speed_apply".into());
    assert!(ui.get_speed_dialog_open(), "refused, so still open");
    assert_eq!(v1(runtime)[0].2, normal, "{}", ui.get_feedback());

    // With ripple the next clip moves out of the way by the extra length.
    ui.set_speed_dialog_ripple(true);
    ui.invoke_command_invoked("clip.speed_apply".into());
    assert!(!ui.get_speed_dialog_open(), "{}", ui.get_feedback());
    let clips = v1(runtime);
    assert_eq!(clips[0].2, half);
    assert!(
        close(clips[0].1, 0.5) && close(clips[0].3, 1.0),
        "{clips:?}"
    );
    assert!(close(clips[1].0, 1.0), "the next clip moved: {clips:?}");
    assert!(ui.get_feedback().contains("50%"), "{}", ui.get_feedback());
    // The timeline draws the re-timed clip at its new length.
    let drawn = ui.get_timeline_clips();
    let (first, second) = (
        drawn.row_data(0).ok_or("clip")?,
        drawn.row_data(1).ok_or("clip")?,
    );
    assert!(
        (first.start_ratio + first.width_ratio - second.start_ratio).abs() < 1e-4,
        "drawn end meets the next clip"
    );
    assert!((first.width_ratio - 2.0 * second.width_ratio).abs() < 1e-4);
    undo_to(ui, runtime, depth + 1)?;
    assert!(close(v1(runtime)[1].0, 0.5), "one undo restores both");

    duration_sets_speed_and_sampling(ui, runtime, depth)?;

    ripple_moves_markers_and_titles(ui, runtime, depth + 1)?;

    // Rate Stretch (R with the standard keyboard layout): drag the first
    // clip's end left; it plays the same footage faster and the next clip
    // stays put.
    let preset = ui.get_keyboard_preset();
    ui.set_keyboard_preset("Premiere".into());
    assert!(ui.invoke_edit_shortcut("r".into(), false, false, false));
    assert_eq!(ui.get_active_tool(), "X");
    draw(window, "TIMELINE_CLICKS");
    // The first clip ends halfway: drag its end handle a sixth of the lanes left.
    let cut = lane(window, 0.5, track_named(ui, "V1")?)?;
    let from = egui::pos2(cut.x - 3.0, cut.y);
    drag(
        window,
        from,
        egui::pos2(from.x - across(window, 140.0)?, from.y),
    )?;
    let clips = v1(runtime);
    assert!(
        clips[0].2 > normal,
        "sped up: {clips:?} {}",
        ui.get_feedback()
    );
    assert!(close(clips[0].1, 0.5), "same footage: {clips:?}");
    assert!(clips[0].3 < 0.45, "shorter on the timeline: {clips:?}");
    assert!(
        close(clips[1].0, 0.5) && close(clips[1].1, 0.5),
        "{clips:?}"
    );
    undo_to(ui, runtime, depth)?;
    ui.set_keyboard_preset(preset);
    ui.set_active_tool("V".into());
    ui.set_snap_enabled(true);
    ui.set_selected_clip_index(-1);
    runtime.update_inspector(ui);
    Ok(())
}

/// Typing a Duration decides the speed: a quarter second is 200%. The same
/// edit draws the frames between source frames along the motion (#565).
fn duration_sets_speed_and_sampling(
    ui: &PrismStudio,
    runtime: &NativeExportRuntime,
    depth: usize,
) -> TestResult {
    ui.set_selected_clip_index(0);
    ui.invoke_command_invoked("clip.speed_dialog".into());
    assert!(
        ui.get_speed_dialog_video(),
        "a video clip has Frame Sampling"
    );
    assert_eq!(ui.get_speed_dialog_sampling(), "nearest");
    ui.set_speed_dialog_ripple(false);
    ui.set_speed_dialog_duration("1/4".into());
    ui.set_speed_dialog_by_duration(true);
    ui.set_speed_dialog_sampling("opticalFlow".into());
    ui.invoke_command_invoked("clip.speed_apply".into());
    assert_eq!(
        first_sampling(runtime),
        prism_project::FrameSampling::OpticalFlow
    );
    assert_eq!(runtime.undo.borrow().len(), depth + 2, "one undoable step");
    let clips = v1(runtime);
    assert_eq!(
        clips[0].2,
        RationalTime::from_integer(2),
        "{}",
        ui.get_feedback()
    );
    assert!(close(clips[1].0, 0.5), "without ripple later clips stay");
    undo_to(ui, runtime, depth + 1)?;
    assert_eq!(
        first_sampling(runtime),
        prism_project::FrameSampling::Nearest,
        "one undo restores both"
    );
    Ok(())
}

/// Speed/Duration with ripple also moves markers and titles at or after the
/// clip's old end, as the Ripple Edit tool does, in one undoable step; a
/// marker before it stays. Leaves the history at `depth`.
fn ripple_moves_markers_and_titles(
    ui: &PrismStudio,
    runtime: &NativeExportRuntime,
    depth: usize,
) -> TestResult {
    let half = RationalTime::new(1, 2)?;
    for (at, add) in [
        (0.25, "timeline.add_marker"),
        (0.75, "timeline.add_marker"),
        (0.75, "timeline.add_title"),
    ] {
        ui.invoke_seek(at);
        ui.invoke_command_invoked(add.into());
    }
    let marked = runtime.undo.borrow().len();
    assert_eq!(marked, depth + 3, "{}", ui.get_feedback());
    let marks = || {
        runtime
            .project
            .borrow()
            .as_ref()
            .and_then(|project| project.sequences.values().next())
            .map(|sequence| {
                (
                    sequence
                        .markers
                        .iter()
                        .map(|marker| marker.time.as_seconds_f64())
                        .collect::<Vec<_>>(),
                    sequence
                        .titles
                        .iter()
                        .map(|title| title.start.as_seconds_f64())
                        .collect::<Vec<_>>(),
                )
            })
            .unwrap_or_default()
    };
    // The playhead lands on whole frames, so compare with where they began.
    let (before_markers, before_titles) = marks();
    ui.set_selected_clip_index(0);
    ui.invoke_command_invoked("clip.speed_dialog".into());
    ui.set_speed_dialog_speed("50".into());
    ui.set_speed_dialog_ripple(true);
    ui.invoke_command_invoked("clip.speed_apply".into());
    let (markers, titles) = marks();
    assert_eq!(v1(runtime)[0].2, half, "{}", ui.get_feedback());
    assert!(
        markers.len() == 2
            && close(markers[0], before_markers[0])
            && close(markers[1], before_markers[1] + 0.5),
        "{before_markers:?} -> {markers:?}"
    );
    assert!(
        titles.len() == 1 && close(titles[0], before_titles[0] + 0.5),
        "{before_titles:?} -> {titles:?}"
    );
    assert_eq!(runtime.undo.borrow().len(), marked + 1, "one undoable step");
    undo_to(ui, runtime, marked)?;
    let (markers, titles) = marks();
    assert_eq!((markers, titles), (before_markers, before_titles));
    undo_to(ui, runtime, depth)
}
