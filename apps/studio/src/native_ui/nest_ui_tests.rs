//! Nested sequences in the running workspace: Insert Sequence places one
//! sequence inside another, loops are refused, the Project panel names the
//! nest, and Open Nested Sequence goes back to the original.

use crate::native_ui::active_sequence::set_active;
use crate::native_ui::toolkit::Model;
use crate::native_ui::{
    NativeExportRuntime, PrismStudio, apply_project_summary, bind_editor_callbacks,
    insert_video_into_project,
};
use prism_project::Project;
use prism_timeline::RationalTime;
use std::rc::Rc;

type TestResult = Result<(), Box<dyn std::error::Error>>;

fn tab(ui: &PrismStudio, name: &str) -> Result<usize, String> {
    ui.get_sequence_tab_names()
        .iter()
        .position(|tab| tab.as_str() == name)
        .ok_or_else(|| format!("no tab {name}"))
}

#[test]
fn a_sequence_is_placed_inside_another_and_opened_from_its_clip() -> TestResult {
    set_active(None);
    let ui = PrismStudio::new()?;
    let fixture = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures/media/av-ntsc-48k.mp4");
    let mut project = Project::new("Nest");
    insert_video_into_project(&mut project, &fixture, RationalTime::new(1, 1)?)?;
    let path = std::env::temp_dir().join(format!("prism-nest-ui-{}.prism", std::process::id()));
    let _ = std::fs::remove_file(&path);
    prism_persistence::save_atomic(&project, &path)?;
    apply_project_summary(&ui, &project, &path);
    let runtime = Rc::new(NativeExportRuntime::new(Some(project), Some(path.clone())));
    bind_editor_callbacks(&ui, &runtime);
    ui.set_active_workspace("EDIT".into());
    let original = ui.get_sequence_name().to_string();

    // The open sequence cannot go inside itself.
    ui.invoke_command_invoked(format!("sequence.nest.{}", tab(&ui, &original)?).into());
    assert!(
        ui.get_feedback().contains("cannot go inside"),
        "{}",
        ui.get_feedback()
    );

    ui.invoke_command_invoked("sequence.new".into());
    assert_eq!(ui.get_clip_count(), 0);
    ui.invoke_command_invoked(format!("sequence.nest.{}", tab(&ui, &original)?).into());
    assert!(ui.get_clip_count() > 0, "{}", ui.get_feedback());
    let card = runtime
        .cards
        .borrow()
        .iter()
        .find(|card| card.name.as_str() == format!("Sequence: {original}"))
        .cloned()
        .ok_or("no nest card")?;
    assert!(!card.offline);
    let cards = runtime.cards.borrow().len();
    runtime.apply_history(&ui, false)?;
    assert_eq!(
        runtime.cards.borrow().len(),
        cards - 1,
        "undo removes the nest"
    );
    runtime.apply_history(&ui, true)?;
    assert_eq!(runtime.cards.borrow().len(), cards);

    // The original cannot take the sequence that now shows it.
    ui.invoke_command_invoked(format!("sequence.open.{}", tab(&ui, &original)?).into());
    ui.invoke_command_invoked(format!("sequence.nest.{}", tab(&ui, "Sequence 01")?).into());
    assert!(
        ui.get_feedback().contains("cannot go inside"),
        "{}",
        ui.get_feedback()
    );

    // Open Nested Sequence goes from the nest's clip to its sequence.
    ui.invoke_command_invoked(format!("sequence.open.{}", tab(&ui, "Sequence 01")?).into());
    runtime.seek_time(&ui, RationalTime::ZERO);
    assert_eq!(
        ui.get_preview_status(),
        "Rendering the nested sequence for preview…"
    );
    if std::env::var_os("PRISM_FFMPEG").is_some() {
        // The render finishes in the background, then the Program monitor
        // draws the nest like any clip.
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(60);
        while !ui.get_has_program_frame() && std::time::Instant::now() < deadline {
            runtime.poll(&ui);
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        assert!(ui.get_has_program_frame(), "{}", ui.get_preview_status());
    }
    ui.set_selected_clip_index(0);
    runtime.update_inspector(&ui);
    assert_eq!(
        ui.get_inspector_name(),
        original.as_str(),
        "named after its sequence"
    );
    ui.invoke_command_invoked("clip.open_nest".into());
    assert_eq!(ui.get_sequence_name(), original.as_str());
    ui.set_selected_clip_index(0);
    ui.invoke_command_invoked("clip.open_nest".into());
    assert!(ui.get_feedback().contains("not a nested sequence"));

    set_active(None);
    let _ = std::fs::remove_file(&path);
    let _ = std::fs::remove_dir_all(path.with_extension("prism-cache"));
    Ok(())
}
