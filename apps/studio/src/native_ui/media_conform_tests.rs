//! File › Conform Frame Rate in Studio. Runs inside the offscreen workspace
//! test on the media of its V1 clip, real constant-rate media, so the
//! conformed copy is really made.

use super::{NativeExportRuntime, PrismStudio};
use prism_core::MediaAssetId;
use std::time::{Duration, Instant};

type TestResult<T = ()> = Result<T, Box<dyn std::error::Error>>;

/// The V1 clip's media, its index in the Project panel, and its path.
fn media(runtime: &NativeExportRuntime) -> TestResult<(MediaAssetId, i32, String)> {
    let project = runtime.project.borrow();
    let project = project.as_ref().ok_or("no project")?;
    let media_id = project
        .sequences
        .values()
        .next()
        .and_then(|sequence| sequence.tracks[0].clips.first())
        .map(|clip| clip.media_id)
        .ok_or("no V1 clip")?;
    let index = project
        .media
        .keys()
        .position(|id| *id == media_id)
        .ok_or("the clip's media is not in the project")?;
    Ok((
        media_id,
        i32::try_from(index)?,
        project.media[&media_id].source_path.clone(),
    ))
}

/// Polls until the conform finishes.
fn wait(ui: &PrismStudio, runtime: &NativeExportRuntime) -> TestResult {
    let started = Instant::now();
    while runtime.media_conform.borrow().is_some() {
        runtime.poll_media_conform(ui);
        if started.elapsed() > Duration::from_secs(60) {
            return Err("the conform took over a minute".into());
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    Ok(())
}

pub(super) fn exercise(ui: &PrismStudio, runtime: &NativeExportRuntime) -> TestResult {
    let depth = runtime.undo.borrow().len();
    let (media_id, index, original) = media(runtime)?;
    ui.set_selected_media_index(index);

    // Constant-rate media has nothing to conform at its own rate.
    let refused = runtime.conform_command("media.conform", ui);
    assert!(
        refused.is_err_and(|error| error.contains("already has a constant frame rate")),
        "constant media is refused"
    );
    assert!(runtime.media_conform.borrow().is_none());

    // Conform to Sequence Rate copies it in the background, then relinks
    // the media to the copy in one undoable step.
    ui.invoke_command_invoked("media.conform_sequence".into());
    assert!(
        ui.get_feedback().contains("Conforming to"),
        "{}",
        ui.get_feedback()
    );
    wait(ui, runtime)?;
    assert_eq!(ui.get_feedback(), "The media now has a constant frame rate");
    let (same, _, conformed) = media(runtime)?;
    assert_eq!(same, media_id, "the same media item, relinked");
    assert!(
        conformed.contains("conformed") && std::path::Path::new(&conformed).is_file(),
        "{conformed}"
    );
    assert_eq!(runtime.undo.borrow().len(), depth + 1, "one undoable step");

    // A conformed copy is not conformed again.
    let again = runtime.conform_command("media.conform_sequence", ui);
    assert!(again.is_err_and(|error| error.contains("already a conformed copy")));

    // Undo points the media back at the original; conforming again reuses
    // the copy at once instead of making it again.
    runtime.apply_history(ui, false)?;
    assert_eq!(media(runtime)?.2, original);
    ui.invoke_command_invoked("media.conform_sequence".into());
    assert!(runtime.media_conform.borrow().is_none(), "reuses the copy");
    assert_eq!(media(runtime)?.2, conformed);

    while runtime.undo.borrow().len() > depth {
        runtime.apply_history(ui, false)?;
    }
    runtime.redo.borrow_mut().clear();
    assert_eq!(media(runtime)?.2, original);
    ui.set_selected_media_index(-1);
    Ok(())
}
