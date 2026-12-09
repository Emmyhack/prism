//! The Time Remapping section in the running workspace: add a point, set
//! speeds, freeze, remove, and undo, each one step.

use crate::native_ui::egui_ui::test_window::TestWindow;
use crate::native_ui::toolkit::Model;
use crate::native_ui::{
    NativeExportRuntime, PrismStudio, apply_project_summary, bind_editor_callbacks,
    insert_video_into_project,
};
use prism_project::Project;
use prism_timeline::RationalTime;
use std::rc::Rc;

type TestResult = Result<(), Box<dyn std::error::Error>>;

fn speeds(ui: &PrismStudio) -> Vec<String> {
    ui.get_remap_speeds()
        .iter()
        .map(|s| s.to_string())
        .collect()
}

fn run(ui: &PrismStudio, command: &str) {
    ui.set_feedback("".into());
    ui.invoke_command_invoked(command.into());
}

#[test]
fn a_clip_is_remapped_from_effect_controls() -> TestResult {
    let ui = PrismStudio::new()?;
    let fixture = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures/media/av-ntsc-48k.mp4");
    let mut project = Project::new("Remap");
    insert_video_into_project(&mut project, &fixture, RationalTime::new(2, 1)?)?;
    let path = std::env::temp_dir().join(format!(
        "prism-remap-ui-{}-{}.prism",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)?
            .as_nanos()
    ));
    prism_persistence::save_atomic(&project, &path)?;
    apply_project_summary(&ui, &project, &path);
    let runtime = Rc::new(NativeExportRuntime::new(Some(project), Some(path.clone())));
    runtime.source_lengths.borrow_mut().insert(
        fixture.display().to_string(),
        Some(RationalTime::new(2, 1)?),
    );
    bind_editor_callbacks(&ui, &runtime);
    let window = TestWindow::new(&ui, &runtime)?;
    ui.set_active_workspace("EDIT".into());
    ui.set_selected_clip_index(0);
    runtime.update_inspector(&ui);
    assert!(ui.get_remap_clip(), "the first clip is video");
    assert!(speeds(&ui).is_empty());

    runtime.seek_time(&ui, RationalTime::from_integer(1));
    run(&ui, "remap.add");
    assert_eq!(speeds(&ui), ["100%", "100%"], "{}", ui.get_feedback());
    run(&ui, "remap.add");
    assert!(ui.get_feedback().contains("inside the clip"));

    run(&ui, "remap.speed.0.50");
    assert_eq!(speeds(&ui), ["50%", "150%"]);
    run(&ui, "remap.speed.0.5000");
    assert!(ui.get_feedback().starts_with("Speed must be"));
    run(&ui, "remap.speed.1.1000");
    assert!(
        ui.get_feedback().starts_with("Not possible"),
        "the stretch would start before the clip's footage: {}",
        ui.get_feedback()
    );
    run(&ui, "remap.freeze.0");
    assert_eq!(speeds(&ui), ["Freeze", "200%"]);
    window.draw("time-remap")?;

    // Removing the only point leaves the plain clip; undo brings it back.
    run(&ui, "remap.remove.1");
    assert!(speeds(&ui).is_empty());
    runtime.apply_history(&ui, false)?;
    ui.set_selected_clip_index(0);
    runtime.update_inspector(&ui);
    assert_eq!(speeds(&ui), ["Freeze", "200%"]);
    run(&ui, "remap.clear");
    assert!(speeds(&ui).is_empty());

    // With nothing selected the section is hidden.
    ui.set_selected_clip_index(-1);
    runtime.update_inspector(&ui);
    assert!(!ui.get_remap_clip());
    let _ = std::fs::remove_file(&path);
    Ok(())
}
