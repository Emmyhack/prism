//! Clip › Reverse in Studio. Runs inside the offscreen workspace test on its
//! single V1 clip of real media, so the reversed render really runs.

use super::{NativeExportRuntime, PrismStudio};
use prism_core::MediaAssetId;
use prism_timeline::RationalTime;
use std::time::{Duration, Instant};

type TestResult<T = ()> = Result<T, Box<dyn std::error::Error>>;

/// (media, source start, source duration) of the V1 clip, and the media count.
fn state(
    runtime: &NativeExportRuntime,
) -> TestResult<((MediaAssetId, RationalTime, RationalTime), usize)> {
    let project = runtime.project.borrow();
    let project = project.as_ref().ok_or("no project")?;
    let clip = project
        .sequences
        .values()
        .next()
        .and_then(|sequence| sequence.tracks[0].clips.first())
        .ok_or("no V1 clip")?;
    Ok((
        (clip.media_id, clip.source_start, clip.source_duration),
        project.media.len(),
    ))
}

/// Polls until the reversed render finishes.
fn wait(ui: &PrismStudio, runtime: &NativeExportRuntime) -> TestResult {
    let started = Instant::now();
    while runtime.clip_reverse.borrow().is_some() {
        runtime.poll_clip_reverse(ui);
        if started.elapsed() > Duration::from_secs(60) {
            return Err("the reversed render took over a minute".into());
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    Ok(())
}

pub(super) fn exercise(ui: &PrismStudio, runtime: &NativeExportRuntime) -> TestResult {
    let depth = runtime.undo.borrow().len();
    let ((original, start, duration), media) = state(runtime)?;
    ui.set_selected_clips(String::new().into());
    ui.set_selected_clip_index(0);

    // Reverse renders once in the background, then points the clip at the
    // render with a mirrored source range in one undoable step.
    ui.invoke_command_invoked("clip.reverse".into());
    assert!(
        ui.get_feedback().contains("Rendering the reversed clip"),
        "{}",
        ui.get_feedback()
    );
    wait(ui, runtime)?;
    assert_eq!(ui.get_feedback(), "Clip plays in reverse");
    let ((reversed, mirrored, kept), count) = state(runtime)?;
    assert_ne!(reversed, original);
    assert_eq!(count, media + 1, "the render joins the project as media");
    assert_eq!(kept, duration, "same length");
    let length = runtime
        .project
        .borrow()
        .as_ref()
        .and_then(|project| project.media.get(&original))
        .map(|asset| std::path::PathBuf::from(&asset.source_path))
        .ok_or("no source")?;
    // Probe the file fresh, as Reverse does: earlier checks seed the cache.
    let length = super::source_length(&length)?.ok_or("no source length")?;
    assert_eq!(mirrored, length.checked_sub(start)?.checked_sub(duration)?);
    assert_eq!(runtime.undo.borrow().len(), depth + 1, "one undoable step");

    // Reverse again points it back; the render is not redone.
    ui.invoke_command_invoked("clip.reverse".into());
    assert_eq!(ui.get_feedback(), "Clip plays forwards again");
    assert_eq!(state(runtime)?.0, (original, start, duration));
    ui.invoke_command_invoked("clip.reverse".into());
    assert!(runtime.clip_reverse.borrow().is_none(), "reuses the render");
    assert_eq!(state(runtime)?.0.0, reversed);
    assert_eq!(state(runtime)?.1, media + 1, "no second media item");

    while runtime.undo.borrow().len() > depth {
        runtime.apply_history(ui, false)?;
    }
    runtime.redo.borrow_mut().clear();
    assert_eq!(state(runtime)?, ((original, start, duration), media));
    ui.set_selected_clip_index(-1);
    runtime.update_inspector(ui);
    Ok(())
}
