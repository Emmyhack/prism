//! Clip groups in Studio (#613): Group selects the clips together, a click
//! selects the whole group, Alt-click one clip, and edits act on the group.

use crate::native_ui::active_sequence::set_active;
use crate::native_ui::project_edit::insert_media_into_project;
use crate::native_ui::{
    NativeExportRuntime, PrismStudio, append_source_commands, apply_project_summary,
    bind_editor_callbacks,
};
use prism_commands::CommandEngine;
use prism_project::Project;
use prism_timeline::RationalTime;
use std::rc::Rc;

type TestResult<T = ()> = Result<T, Box<dyn std::error::Error>>;

fn clip_count(runtime: &NativeExportRuntime) -> usize {
    runtime.project.borrow().as_ref().map_or(0, |project| {
        project
            .sequences
            .values()
            .flat_map(|sequence| &sequence.tracks)
            .map(|track| track.clips.len())
            .sum()
    })
}

fn selected(ui: &PrismStudio) -> usize {
    ui.get_selected_clips()
        .split(',')
        .filter(|id| !id.is_empty())
        .count()
}

#[test]
fn grouped_clips_select_and_delete_together() -> TestResult {
    set_active(None);
    let folder = std::env::temp_dir().join(format!("prism-groups-ui-{}", std::process::id()));
    std::fs::create_dir_all(&folder)?;
    // Two linked picture and sound pairs, one after the other: video
    // clips 0 and 1, audio clips 2 and 3.
    let mut project = Project::new("Groups");
    let media = folder.join("interview.mp4");
    let two = RationalTime::from_integer(2);
    insert_media_into_project(&mut project, &media, two, true)?;
    let media_id = *project.media.keys().next().ok_or("media")?;
    let append = append_source_commands(&project, media_id, RationalTime::ZERO, two)?;
    CommandEngine::execute_transaction(&mut project, "Append", append)?;
    let path = folder.join("groups.prism");
    prism_persistence::save_atomic(&project, &path)?;
    let ui = PrismStudio::new()?;
    apply_project_summary(&ui, &project, &path);
    let runtime = Rc::new(NativeExportRuntime::new(Some(project), Some(path)));
    bind_editor_callbacks(&ui, &runtime);
    ui.set_active_workspace("EDIT".into());
    assert_eq!(clip_count(&runtime), 4);

    // Select the two video clips (each brings no partner: links are not
    // selection) and group them.
    ui.invoke_clip_selected(0);
    ui.invoke_clip_extend_selected(1);
    assert_eq!(selected(&ui), 2);
    ui.invoke_command_invoked("clip.group".into());
    assert_eq!(ui.get_feedback().as_str(), "Grouped 2 clips");
    // The two grouped clips carry the group badge (#708); the sound does
    // not, until undo and redo take it away and bring it back.
    let grouped = || -> Vec<bool> {
        use crate::native_ui::toolkit::Model as _;
        ui.get_timeline_clips()
            .iter()
            .map(|clip| clip.grouped)
            .collect()
    };
    assert_eq!(grouped(), [true, true, false, false]);
    ui.invoke_command_invoked("edit.undo".into());
    assert_eq!(grouped(), [false; 4]);
    ui.invoke_command_invoked("edit.redo".into());
    assert_eq!(grouped(), [true, true, false, false]);
    ui.invoke_clip_selected(0);
    ui.invoke_clip_extend_selected(1);

    // A click on either selects both; Alt-click selects one.
    ui.invoke_clip_selected(1);
    assert_eq!(selected(&ui), 2, "the click selects the group");
    ui.set_select_single_clip(true);
    ui.invoke_clip_selected(1);
    ui.set_select_single_clip(false);
    assert_eq!(selected(&ui), 1, "Alt-click selects one clip");
    // Shift-click on a grouped clip adds and removes the whole group.
    ui.invoke_clip_selected(2);
    ui.invoke_clip_extend_selected(0);
    assert_eq!(selected(&ui), 3);
    ui.invoke_clip_extend_selected(1);
    assert_eq!(selected(&ui), 1);

    // Deleting after a click on one member deletes the group (with the
    // linked sound of each), in one undoable step.
    ui.invoke_clip_selected(0);
    ui.set_selected_clip_index(0);
    ui.invoke_command_invoked("timeline.delete".into());
    assert_eq!(clip_count(&runtime), 0, "{}", ui.get_feedback());
    ui.invoke_command_invoked("edit.undo".into());
    assert_eq!(clip_count(&runtime), 4);
    let groups = |runtime: &NativeExportRuntime| {
        runtime
            .project
            .borrow()
            .as_ref()
            .map_or(0, |project| project.clip_groups().count())
    };
    assert_eq!(groups(&runtime), 1, "undo brings the group back");

    // Ungroup: a click selects one clip again.
    ui.invoke_clip_selected(0);
    ui.set_selected_clip_index(0);
    ui.invoke_command_invoked("clip.ungroup".into());
    assert_eq!(groups(&runtime), 0, "{}", ui.get_feedback());
    ui.invoke_clip_selected(0);
    assert_eq!(selected(&ui), 1);
    ui.invoke_command_invoked("clip.ungroup".into());
    assert_eq!(
        ui.get_feedback().as_str(),
        "The selected clips are not grouped"
    );
    let _ = std::fs::remove_dir_all(&folder);
    Ok(())
}
