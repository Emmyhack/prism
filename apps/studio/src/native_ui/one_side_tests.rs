//! Linked Selection in a window (#636): Alt-click edits one side of a
//! linked pair; with Linked Selection off a drag moves one side; the link
//! stays, so with it back on both sides edit together.

use crate::native_ui::active_sequence::{ActiveSequence as _, set_active};
use crate::native_ui::egui_ui::test_window::{TestWindow, clip_centre};
use crate::native_ui::project_edit::insert_media_into_project;
use crate::native_ui::{
    NativeExportRuntime, PrismStudio, append_source_commands, apply_project_summary,
    bind_editor_callbacks,
};
use prism_commands::CommandEngine;
use prism_core::ClipId;
use prism_project::Project;
use prism_timeline::RationalTime;
use std::rc::Rc;

type TestResult<T = ()> = Result<T, Box<dyn std::error::Error>>;

/// Every clip as (ID, start), in timeline order: video then audio.
fn clips(runtime: &NativeExportRuntime) -> Vec<(ClipId, RationalTime)> {
    runtime
        .project
        .borrow()
        .as_ref()
        .map_or_else(Vec::new, |project| {
            project
                .active_sequence()
                .map(|sequence| {
                    sequence
                        .tracks
                        .iter()
                        .flat_map(|track| &track.clips)
                        .map(|clip| (clip.id, clip.timeline_start))
                        .collect()
                })
                .unwrap_or_default()
        })
}

fn linked(runtime: &NativeExportRuntime, clip: ClipId) -> bool {
    runtime
        .project
        .borrow()
        .as_ref()
        .is_some_and(|project| project.link_of_clip(clip).is_some())
}

#[test]
#[allow(clippy::too_many_lines)]
fn alt_click_and_linked_selection_edit_one_side() -> TestResult {
    set_active(None);
    let folder = std::env::temp_dir().join(format!("prism-one-side-{}", std::process::id()));
    std::fs::create_dir_all(&folder)?;
    // Two linked picture and sound pairs: video clips 0 and 1, audio 2 and 3.
    let mut project = Project::new("One side");
    let media = folder.join("interview.mp4");
    let two = RationalTime::from_integer(2);
    insert_media_into_project(&mut project, &media, two, true)?;
    let media_id = *project.media.keys().next().ok_or("media")?;
    let append = append_source_commands(&project, media_id, RationalTime::ZERO, two)?;
    CommandEngine::execute_transaction(&mut project, "Append", append)?;
    let path = folder.join("one-side.prism");
    prism_persistence::save_atomic(&project, &path)?;
    let ui = PrismStudio::new()?;
    apply_project_summary(&ui, &project, &path);
    let runtime = Rc::new(NativeExportRuntime::new(Some(project), Some(path)));
    bind_editor_callbacks(&ui, &runtime);
    let window = TestWindow::new(&ui, &runtime)?;
    ui.set_active_workspace("EDIT".into());
    ui.set_snap_enabled(false);
    window.draw("LINKED_SELECTION")?;
    let before = clips(&runtime);
    assert_eq!(before.len(), 4);
    let (video, audio) = (before[0].0, before[2].0);
    assert!(linked(&runtime, video) && linked(&runtime, audio));
    let depth = runtime.undo.borrow().len();

    // Alt-click the first video clip and clear it: the sound stays, alone.
    let first = clip_centre(&window.probe(), 0).ok_or("first clip not drawn")?;
    window.click_with(first, egui::PointerButton::Primary, egui::Modifiers::ALT)?;
    assert_eq!(ui.get_selected_companion_index(), -1, "no partner shown");
    ui.invoke_command_invoked("timeline.delete".into());
    let after: Vec<ClipId> = clips(&runtime).into_iter().map(|(id, _)| id).collect();
    assert!(!after.contains(&video), "{}", ui.get_feedback());
    assert!(after.contains(&audio), "the sound stays");
    assert!(!linked(&runtime, audio), "a link of one is no link");
    assert_eq!(runtime.undo.borrow().len(), depth + 1, "one undoable step");
    runtime.apply_history(&ui, false)?;
    assert!(linked(&runtime, video), "undo restores the link");

    // A plain click goes back to linked editing: its partner is shown.
    window.draw("LINKED_SELECTION")?;
    let first = clip_centre(&window.probe(), 0).ok_or("first clip not drawn")?;
    window.click(first)?;
    assert!(ui.get_selected_companion_index() >= 0, "partner shown");

    // Linked Selection off: a drag moves only the second video clip, which
    // stays linked to its sound.
    ui.invoke_command_invoked("timeline.toggle_linked_selection".into());
    assert!(!ui.get_linked_selection());
    assert!(!runtime.capture_project_view(&ui).linked_selection, "saved");
    window.draw("LINKED_SELECTION_OFF")?;
    let probe = window.probe();
    let second = clip_centre(&probe, 1).ok_or("second clip not drawn")?;
    let (video_two, audio_two) = (before[1], before[3]);
    window.drag(second, second + egui::vec2(120.0, 0.0))?;
    let moved = clips(&runtime);
    let start = |id: ClipId| {
        moved
            .iter()
            .find(|(clip, _)| *clip == id)
            .map(|(_, at)| *at)
    };
    assert!(
        start(video_two.0) > Some(video_two.1),
        "the picture moves: {}",
        ui.get_feedback()
    );
    assert_eq!(start(audio_two.0), Some(audio_two.1), "the sound stays");
    assert!(linked(&runtime, video_two.0) && linked(&runtime, audio_two.0));

    // Back on: clearing the moved picture takes its (out of sync) sound too.
    ui.invoke_command_invoked("timeline.toggle_linked_selection".into());
    window.draw("LINKED_SELECTION")?;
    let second = clip_centre(&window.probe(), 1).ok_or("second clip not drawn")?;
    window.click(second)?;
    ui.invoke_command_invoked("timeline.delete".into());
    let left: Vec<ClipId> = clips(&runtime).into_iter().map(|(id, _)| id).collect();
    assert!(!left.contains(&video_two.0) && !left.contains(&audio_two.0));
    let _ = std::fs::remove_dir_all(&folder);
    Ok(())
}
