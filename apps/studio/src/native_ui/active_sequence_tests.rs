//! Sequence tabs in the running workspace: New Sequence opens an empty
//! sequence, a tab switches the Timeline back, and undo removes the new one.

use super::{ActiveSequence as _, set_active};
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

fn names(ui: &PrismStudio) -> Vec<String> {
    ui.get_sequence_tab_names()
        .iter()
        .map(|name| name.to_string())
        .collect()
}

#[test]
fn new_sequence_opens_in_its_own_tab() -> TestResult {
    set_active(None);
    let ui = PrismStudio::new()?;
    let fixture = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures/media/av-ntsc-48k.mp4");
    let mut project = Project::new("Tabs");
    insert_video_into_project(&mut project, &fixture, RationalTime::new(1, 1)?)?;
    let first = *project.active_sequence_key().ok_or("no sequence")?;
    let path = std::env::temp_dir().join(format!(
        "prism-seq-tabs-{}-{}.prism",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)?
            .as_nanos()
    ));
    prism_persistence::save_atomic(&project, &path)?;
    apply_project_summary(&ui, &project, &path);
    let runtime = Rc::new(NativeExportRuntime::new(Some(project), Some(path.clone())));
    bind_editor_callbacks(&ui, &runtime);
    let window = TestWindow::new(&ui, &runtime)?;
    ui.set_active_workspace("EDIT".into());
    assert_eq!(names(&ui).len(), 1);
    let clips = ui.get_clip_count();
    assert!(clips > 0);
    ui.set_selected_clip_index(0);

    ui.invoke_command_invoked("sequence.new".into());
    let tabs = names(&ui);
    assert_eq!(tabs.len(), 2, "{}", ui.get_feedback());
    assert!(tabs.contains(&"Sequence 01".to_owned()));
    assert_eq!(ui.get_sequence_name(), "Sequence 01");
    assert_eq!(
        usize::try_from(ui.get_sequence_tab())?,
        tabs.iter()
            .position(|name| name == "Sequence 01")
            .ok_or("tab")?
    );
    assert_eq!(ui.get_clip_count(), 0, "the new sequence is empty");
    assert_eq!(ui.get_selected_clip_index(), -1);
    assert_eq!(
        ui.get_tracks().row_count(),
        2,
        "one video and one audio track"
    );
    {
        let project = runtime.project.borrow();
        let project = project.as_ref().ok_or("no project")?;
        let open = project.active_sequence().ok_or("no open sequence")?;
        assert_eq!(open.name, "Sequence 01");
        assert_eq!(
            project.sequence_canvas(open.id),
            project.sequence_canvas(first),
            "sized like the sequence it came from"
        );
    }
    window.draw("sequence-tabs")?;

    // The other tab brings the first sequence back.
    let back = tabs
        .iter()
        .position(|name| name != "Sequence 01")
        .ok_or("tab")?;
    ui.invoke_command_invoked(format!("sequence.open.{back}").into());
    assert_eq!(ui.get_clip_count(), clips);
    assert_eq!(usize::try_from(ui.get_sequence_tab())?, back);
    ui.invoke_command_invoked("sequence.open.9".into());
    assert_eq!(ui.get_feedback(), "No such sequence");
    assert_eq!(ui.get_clip_count(), clips);

    // Undo removes the new sequence; the first stays open.
    runtime.apply_history(&ui, false)?;
    assert_eq!(names(&ui).len(), 1);
    assert_eq!(ui.get_clip_count(), clips);
    window.frame(Vec::new())?;

    duplicate(&ui, &runtime, clips)?;
    rename_and_delete(&ui, &runtime, &window, clips)?;
    set_active(None);
    let _ = std::fs::remove_file(&path);
    Ok(())
}

/// Duplicate Sequence copies the open sequence and opens the copy; Undo
/// removes it. Starts and ends with only the first sequence.
fn duplicate(ui: &PrismStudio, runtime: &NativeExportRuntime, clips: i32) -> TestResult {
    let original = ui.get_sequence_name().to_string();
    ui.invoke_command_invoked("sequence.duplicate".into());
    let copy = format!("{original} Copy");
    assert_eq!(ui.get_sequence_name(), copy.as_str(), "the copy opens");
    assert_eq!(ui.get_clip_count(), clips, "with the same clips");
    let tab = names(ui)
        .iter()
        .position(|name| *name == original)
        .ok_or("tab")?;
    ui.invoke_command_invoked(format!("sequence.open.{tab}").into());
    ui.invoke_command_invoked("sequence.duplicate".into());
    assert_eq!(
        ui.get_sequence_name(),
        format!("{original} Copy 2").as_str()
    );
    assert_eq!(names(ui).len(), 3);
    runtime.apply_history(ui, false)?;
    runtime.apply_history(ui, false)?;
    assert_eq!(names(ui), [original]);
    assert_eq!(ui.get_clip_count(), clips);
    Ok(())
}

/// Rename and Delete Sequence through their dialogs, and reopening the
/// sequence a saved workspace names. Starts with only the first sequence.
fn rename_and_delete(
    ui: &PrismStudio,
    runtime: &NativeExportRuntime,
    window: &TestWindow,
    clips: i32,
) -> TestResult {
    // Rename through the dialog.
    ui.invoke_command_invoked("sequence.new".into());
    ui.invoke_command_invoked("sequence.rename_open".into());
    assert_eq!(ui.get_sequence_dialog(), "rename");
    assert_eq!(ui.get_sequence_dialog_name(), "Sequence 01");
    window.draw("sequence-rename")?;
    ui.set_sequence_dialog_name("  ".into());
    ui.invoke_command_invoked("sequence.rename".into());
    assert_eq!(ui.get_feedback(), "Name the sequence first");
    ui.set_sequence_dialog_name("Social cut".into());
    ui.invoke_command_invoked("sequence.rename".into());
    assert_eq!(ui.get_sequence_dialog(), "");
    assert_eq!(ui.get_sequence_name(), "Social cut");
    assert!(names(ui).contains(&"Social cut".to_owned()));

    // A saved workspace reopens on the sequence that was open.
    let view = runtime.capture_project_view(ui);
    assert!(view.open_sequence.is_some());
    let first_tab = names(ui)
        .iter()
        .position(|name| name != "Social cut")
        .ok_or("tab")?;
    ui.invoke_command_invoked(format!("sequence.open.{first_tab}").into());
    assert_eq!(ui.get_clip_count(), clips);
    runtime.apply_project_view(ui, view);
    assert_eq!(ui.get_sequence_name(), "Social cut");

    // Delete asks first, then opens the remaining sequence; undo restores it.
    ui.invoke_command_invoked("sequence.delete_open".into());
    assert_eq!(ui.get_sequence_dialog(), "delete");
    assert!(
        ui.get_sequence_dialog_detail()
            .starts_with("Its 2 tracks, 0 clips"),
        "{}",
        ui.get_sequence_dialog_detail()
    );
    window.draw("sequence-delete")?;
    ui.invoke_command_invoked("sequence.delete".into());
    assert_eq!(ui.get_sequence_dialog(), "");
    assert_eq!(names(ui).len(), 1);
    assert_eq!(ui.get_clip_count(), clips);
    runtime.apply_history(ui, false)?;
    assert!(names(ui).contains(&"Social cut".to_owned()));
    Ok(())
}
