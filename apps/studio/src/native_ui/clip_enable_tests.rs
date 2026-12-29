//! Clip › Enable in Studio (`docs/QUESTIONS.md`, "Clip Enable (#682)").

use crate::native_ui::active_sequence::{ActiveSequence as _, set_active};
use crate::native_ui::playback_resolution::PlaybackResolution;
use crate::native_ui::preview::program_preview_target;
use crate::native_ui::project_edit::insert_media_into_project;
use crate::native_ui::toolkit::Model as _;
use crate::native_ui::{
    NativeExportRuntime, PrismStudio, append_source_commands, apply_project_summary,
    bind_editor_callbacks,
};
use prism_commands::CommandEngine;
use prism_project::Project;
use prism_timeline::RationalTime;
use std::path::PathBuf;
use std::rc::Rc;

type TestResult<T = ()> = Result<T, Box<dyn std::error::Error>>;

/// How many timeline clips are disabled, and whether the first is.
fn disabled(ui: &PrismStudio) -> (usize, bool) {
    let clips = ui.get_timeline_clips();
    (
        clips.iter().filter(|clip| clip.disabled).count(),
        clips.row_data(0).is_some_and(|clip| clip.disabled),
    )
}

/// Whether the Program monitor shows a clip at one second.
fn shows_a_clip(runtime: &NativeExportRuntime) -> TestResult<bool> {
    let project = runtime.project.borrow();
    let project = project.as_ref().ok_or("project")?;
    let sequence = project.active_sequence().ok_or("sequence")?;
    Ok(program_preview_target(
        project,
        sequence,
        RationalTime::from_integer(1),
        PlaybackResolution::Full,
        None,
        |asset| PathBuf::from(&asset.source_path),
    )
    .is_some())
}

#[test]
fn enable_toggles_the_clip_and_its_partner_with_undo() -> TestResult {
    set_active(None);
    let folder = std::env::temp_dir().join(format!("prism-enable-ui-{}", std::process::id()));
    std::fs::create_dir_all(&folder)?;
    // Two linked picture and sound pairs, one after the other.
    let mut project = Project::new("Enable");
    let media = folder.join("interview.mp4");
    let two = RationalTime::from_integer(2);
    insert_media_into_project(&mut project, &media, two, true)?;
    let media_id = *project.media.keys().next().ok_or("media")?;
    let append = append_source_commands(&project, media_id, RationalTime::ZERO, two)?;
    CommandEngine::execute_transaction(&mut project, "Append", append)?;
    let path = folder.join("enable.prism");
    prism_persistence::save_atomic(&project, &path)?;
    let ui = PrismStudio::new()?;
    apply_project_summary(&ui, &project, &path);
    let runtime = Rc::new(NativeExportRuntime::new(Some(project), Some(path)));
    bind_editor_callbacks(&ui, &runtime);
    ui.set_active_workspace("EDIT".into());
    assert_eq!(disabled(&ui), (0, false));
    assert!(shows_a_clip(&runtime)?);

    ui.invoke_clip_selected(0);
    ui.invoke_command_invoked("clip.enable".into());
    assert_eq!(ui.get_feedback().as_str(), "2 clips disabled");
    assert_eq!(disabled(&ui), (2, true), "the linked sound goes too");
    assert!(!shows_a_clip(&runtime)?, "Program shows nothing there");

    ui.invoke_command_invoked("edit.undo".into());
    assert_eq!(disabled(&ui), (0, false));
    ui.invoke_command_invoked("edit.redo".into());
    assert_eq!(disabled(&ui), (2, true));
    ui.invoke_clip_selected(0);
    ui.invoke_command_invoked("clip.enable".into());
    assert_eq!(ui.get_feedback().as_str(), "2 clips enabled");
    assert_eq!(disabled(&ui), (0, false));
    assert!(shows_a_clip(&runtime)?);
    let _ = std::fs::remove_dir_all(&folder);
    Ok(())
}
