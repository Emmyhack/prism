//! File › Import Image Sequence in Studio. Runs inside the offscreen
//! workspace test: six real PNG frames are imported at 24 fps as one media
//! item, then undone.

use super::{NativeExportRuntime, PrismStudio, media_tool};
use prism_timeline::RationalTime;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

type TestResult<T = ()> = Result<T, Box<dyn std::error::Error>>;

/// Writes six numbered PNG frames into a new folder.
fn frames() -> TestResult<PathBuf> {
    let folder = std::env::temp_dir().join(format!("prism-studio-frames-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(&folder)?;
    for index in 1..=6 {
        let status = std::process::Command::new(media_tool("ffmpeg"))
            .args(["-v", "error", "-y", "-f", "lavfi", "-i"])
            .arg(format!("color=c=0x{:02x}2040:s=64x36", 40 * index))
            .args(["-frames:v", "1"])
            .arg(folder.join(format!("render.{index:03}.png")))
            .status()?;
        if !status.success() {
            return Err("could not write a frame".into());
        }
    }
    Ok(folder)
}

fn media_paths(runtime: &NativeExportRuntime) -> Vec<String> {
    runtime
        .project
        .borrow()
        .as_ref()
        .map_or_else(Vec::new, |project| {
            project
                .media
                .values()
                .map(|asset| asset.source_path.clone())
                .collect()
        })
}

/// Polls until the render finishes.
fn wait(ui: &PrismStudio, runtime: &NativeExportRuntime) -> TestResult {
    let started = Instant::now();
    while runtime.sequence_import.borrow().is_some() {
        runtime.poll_sequence_import(ui);
        if started.elapsed() > Duration::from_secs(60) {
            return Err("the image sequence took over a minute".into());
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    Ok(())
}

pub(super) fn exercise(ui: &PrismStudio, runtime: &NativeExportRuntime) -> TestResult {
    let folder = frames()?;
    let depth = runtime.undo.borrow().len();
    let before = media_paths(runtime);
    let rate = RationalTime::from_integer(24);
    let picked = folder.join("render.004.png");

    runtime.import_image_sequence(ui, &picked, rate)?;
    assert!(
        ui.get_feedback()
            .contains("Importing 6 frames of render.[001-006].png at 24fps"),
        "{}",
        ui.get_feedback()
    );
    wait(ui, runtime)?;
    assert_eq!(ui.get_feedback(), "Imported the image sequence");
    let after = media_paths(runtime);
    assert_eq!(after.len(), before.len() + 1, "one media item");
    let added = after
        .iter()
        .find(|path| !before.contains(path))
        .ok_or("no new media")?;
    assert!(
        added.ends_with("render.[001-006] 24fps.mov") && Path::new(added).is_file(),
        "{added}"
    );
    let length = super::source_length(Path::new(added))?.ok_or("no length")?;
    assert_eq!(length, RationalTime::new(1, 4)?, "six frames at 24 fps");
    assert_eq!(runtime.undo.borrow().len(), depth + 1, "one undoable step");

    // The same run at the same rate is in the project already.
    let again = runtime.import_image_sequence(ui, &picked, rate);
    assert!(again.is_err_and(|error| error.contains("already in the project")));

    // After Undo, importing again reuses the render at once.
    runtime.apply_history(ui, false)?;
    assert_eq!(media_paths(runtime), before);
    runtime.import_image_sequence(ui, &folder.join("render.001.png"), rate)?;
    assert!(
        runtime.sequence_import.borrow().is_none(),
        "reuses the render"
    );
    assert_eq!(media_paths(runtime).len(), before.len() + 1);

    // A picture with no numbered neighbours is refused.
    let lone = folder.join("cover.png");
    std::fs::copy(folder.join("render.001.png"), &lone)?;
    assert!(runtime.import_image_sequence(ui, &lone, rate).is_err());

    while runtime.undo.borrow().len() > depth {
        runtime.apply_history(ui, false)?;
    }
    runtime.redo.borrow_mut().clear();
    assert_eq!(media_paths(runtime), before);
    let _ = std::fs::remove_dir_all(&folder);
    Ok(())
}
