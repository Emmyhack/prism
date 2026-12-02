//! Clip › Frame Hold in Studio. Runs inside the offscreen workspace test on
//! its single one-second V1 clip.

use super::{NativeExportRuntime, PrismStudio};
use prism_timeline::RationalTime;

type TestResult<T = ()> = Result<T, Box<dyn std::error::Error>>;

/// (timeline start, timeline length, held source time) of each V1 clip.
fn v1(runtime: &NativeExportRuntime) -> Vec<(f64, f64, Option<f64>)> {
    let project = runtime.project.borrow();
    let Some(project) = project.as_ref() else {
        return Vec::new();
    };
    project
        .sequences
        .values()
        .next()
        .map(|sequence| {
            sequence.tracks[0]
                .clips
                .iter()
                .map(|clip| {
                    (
                        clip.timeline_start.as_seconds_f64(),
                        clip.timeline_duration()
                            .map_or(f64::NAN, RationalTime::as_seconds_f64),
                        project.clip_hold(clip.id).map(RationalTime::as_seconds_f64),
                    )
                })
                .collect()
        })
        .unwrap_or_default()
}

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-3
}

fn run(ui: &PrismStudio, command: &str) {
    ui.set_feedback("".into());
    ui.invoke_command_invoked(command.into());
}

fn undo_to(ui: &PrismStudio, runtime: &NativeExportRuntime, depth: usize) -> TestResult {
    while runtime.undo.borrow().len() > depth {
        runtime.apply_history(ui, false)?;
    }
    runtime.redo.borrow_mut().clear();
    Ok(())
}

pub(super) fn exercise(ui: &PrismStudio, runtime: &NativeExportRuntime) -> TestResult {
    let depth = runtime.undo.borrow().len();
    ui.set_active_workspace("EDIT".into());
    ui.set_selected_clips(String::new().into());
    let source_start = runtime
        .project
        .borrow()
        .as_ref()
        .and_then(|project| project.sequences.values().next())
        .and_then(|sequence| sequence.tracks[0].clips.first())
        .map(|clip| clip.source_start.as_seconds_f64())
        .ok_or("no V1 clip")?;

    // Add Frame Hold: split at the playhead; the right part holds that frame.
    ui.set_selected_clip_index(0);
    ui.invoke_seek(0.5);
    let playhead = runtime.playhead.get().as_seconds_f64();
    run(ui, "clip.hold.add");
    let clips = v1(runtime);
    assert_eq!(clips.len(), 2, "{}", ui.get_feedback());
    assert_eq!(clips[0].2, None, "the left part plays normally");
    assert!(
        clips[1]
            .2
            .is_some_and(|held| close(held, source_start + playhead)),
        "holds the playhead frame: {clips:?}"
    );
    assert_eq!(runtime.undo.borrow().len(), depth + 1, "one undoable step");
    undo_to(ui, runtime, depth)?;

    // Insert Frame Hold Segment: a 2 s held clip at the playhead; the rest
    // of the clip moves later.
    ui.set_selected_clip_index(0);
    ui.invoke_seek(0.5);
    run(ui, "clip.hold.insert");
    let clips = v1(runtime);
    assert_eq!(clips.len(), 3, "{} {clips:?}", ui.get_feedback());
    assert!(
        close(clips[1].0, playhead) && close(clips[1].1, 2.0),
        "{clips:?}"
    );
    assert!(clips[1].2.is_some() && clips[0].2.is_none() && clips[2].2.is_none());
    assert!(close(clips[2].0, playhead + 2.0), "{clips:?}");
    undo_to(ui, runtime, depth)?;

    // Hold the whole clip on its first frame, then remove the hold.
    ui.set_selected_clip_index(0);
    run(ui, "clip.hold.first");
    assert!(v1(runtime)[0].2.is_some(), "{}", ui.get_feedback());
    run(ui, "clip.hold.off");
    assert_eq!(v1(runtime)[0].2, None, "{}", ui.get_feedback());
    run(ui, "clip.hold.off");
    assert!(
        ui.get_feedback().contains("no frame hold"),
        "{}",
        ui.get_feedback()
    );
    undo_to(ui, runtime, depth)?;
    ui.set_selected_clip_index(-1);
    runtime.update_inspector(ui);
    Ok(())
}
