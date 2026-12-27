//! Sequence › Render In to Out and Delete Render Files in the running
//! workspace.

use crate::native_ui::active_sequence::set_active;
use crate::native_ui::{
    NativeExportRuntime, PrismStudio, apply_project_summary, bind_editor_callbacks,
    insert_video_into_project,
};
use prism_project::Project;
use prism_timeline::RationalTime;
use std::rc::Rc;

type TestResult = Result<(), Box<dyn std::error::Error>>;

fn fixture() -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/media/av-ntsc-48k.mp4")
}

/// A workspace with a one-second clip of its own copy of the fixture
/// (`take.mp4`), saved in `name`'s folder when `saved`.
fn workspace(
    name: &str,
    saved: bool,
) -> Result<(PrismStudio, Rc<NativeExportRuntime>, std::path::PathBuf), Box<dyn std::error::Error>>
{
    set_active(None);
    let ui = PrismStudio::new()?;
    let folder = std::env::temp_dir().join(format!("prism-render-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(&folder)?;
    let take = folder.join("take.mp4");
    std::fs::copy(fixture(), &take)?;
    let mut project = Project::new("Render");
    insert_video_into_project(&mut project, &take, RationalTime::new(1, 1)?)?;
    let path = folder.join("edit.prism");
    let runtime = if saved {
        prism_persistence::save_atomic(&project, &path)?;
        apply_project_summary(&ui, &project, &path);
        Rc::new(NativeExportRuntime::new(Some(project), Some(path)))
    } else {
        Rc::new(NativeExportRuntime::new(Some(project), None))
    };
    bind_editor_callbacks(&ui, &runtime);
    ui.set_active_workspace("EDIT".into());
    Ok((ui, runtime, folder))
}

#[test]
fn rendering_needs_a_saved_project() -> TestResult {
    let (ui, runtime, folder) = workspace("unsaved", false)?;
    let refused = runtime.render_in_to_out(&ui);
    assert!(
        refused.is_err_and(|error| error.starts_with("Save the project before rendering")),
        "rendered frames live beside the project"
    );
    assert!(!runtime.rendering() && !runtime.playing.get());
    assert!(runtime.delete_render_files(&ui).is_err());
    std::fs::remove_dir_all(&folder)?;
    Ok(())
}

#[test]
#[ignore = "decodes the media fixture with FFmpeg"]
fn render_in_to_out_keeps_every_frame_and_playback_shows_them() -> TestResult {
    let (ui, runtime, folder) = workspace("range", true)?;
    // Ten frames from the third.
    let frame = runtime.frame_duration();
    let at = |frames: i64| {
        frame.checked_mul_ratio(
            RationalTime::from_integer(frames),
            RationalTime::from_integer(1),
        )
    };
    runtime.sequence_in.set(Some(at(3)?));
    runtime.sequence_out.set(Some(at(13)?));
    ui.invoke_command_invoked("sequence.render".into());
    assert!(runtime.rendering() && runtime.playing.get());
    let started = std::time::Instant::now();
    while runtime.rendering() {
        runtime.poll(&ui);
        assert!(
            started.elapsed() < std::time::Duration::from_secs(60),
            "the render finishes: {}",
            ui.get_feedback()
        );
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    assert!(
        ui.get_feedback().starts_with("Rendered 10 frames in "),
        "{}",
        ui.get_feedback()
    );
    assert!(!runtime.playing.get() && !ui.get_playing());
    let cache = runtime
        .project_render_cache()
        .ok_or("the project is saved")?;
    assert_eq!(cache.size().0, 10, "one file per frame");

    // Rendering again finds every frame already kept.
    ui.invoke_command_invoked("sequence.render".into());
    while runtime.rendering() {
        runtime.poll(&ui);
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    assert_eq!(cache.size().0, 10);

    // Playing between frame starts finds the rendered frames, even once
    // the media no longer decodes (it looks the same on disk).
    let media = folder.join("take.mp4");
    let modified = std::fs::metadata(&media)?.modified()?;
    std::fs::write(
        &media,
        vec![0_u8; usize::try_from(std::fs::metadata(&media)?.len())?],
    )?;
    std::fs::File::options()
        .write(true)
        .open(&media)?
        .set_modified(modified)?;
    runtime.playing.set(true);
    let inside = at(5)?.checked_add(RationalTime::new(7, 1000)?)?;
    runtime.seek_time(&ui, inside);
    let started = std::time::Instant::now();
    while !ui.get_preview_status().starts_with("Frame ready") {
        runtime.poll(&ui);
        assert!(
            runtime.playing.get(),
            "the frame came from the cache, not the broken media: {}",
            ui.get_feedback()
        );
        assert!(started.elapsed() < std::time::Duration::from_secs(10));
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    runtime.stop_playback(&ui);

    ui.invoke_command_invoked("sequence.delete_renders".into());
    assert_eq!(
        ui.get_feedback().split(" (").next(),
        Some("Deleted 10 rendered frames")
    );
    assert_eq!(cache.size(), (0, 0));
    std::fs::remove_dir_all(&folder)?;
    Ok(())
}

#[test]
fn frames_are_floored_exactly() -> TestResult {
    use crate::native_ui::runtime::floor_to_frame;
    let ntsc = RationalTime::new(1001, 30_000)?;
    // Ten frames exactly stays ten frames, though 10 × 0.0333… in floats
    // falls just short.
    let ten = ntsc.checked_mul_i64(10)?;
    assert_eq!(floor_to_frame(ten, ntsc), ten);
    assert_eq!(
        floor_to_frame(RationalTime::new(517, 1000)?, ntsc),
        ntsc.checked_mul_i64(15)?
    );
    assert_eq!(floor_to_frame(RationalTime::ZERO, ntsc), RationalTime::ZERO);
    Ok(())
}
