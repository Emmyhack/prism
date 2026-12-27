//! Sequence › Drop-Frame Timecode.

use crate::native_ui::active_sequence::{ActiveSequence as _, set_active};
use crate::native_ui::project_edit::insert_stream_media_into_project;
use crate::native_ui::{
    NativeExportRuntime, PrismStudio, apply_project_summary, bind_editor_callbacks,
};
use prism_commands::{Command, CommandEngine};
use prism_project::Project;
use prism_timeline::RationalTime;
use std::rc::Rc;

type TestResult = Result<(), Box<dyn std::error::Error>>;

/// A project whose only sequence holds 70 s of stand-in `rate` footage.
fn session(
    name: &str,
    rate: RationalTime,
) -> Result<(PrismStudio, Rc<NativeExportRuntime>), Box<dyn std::error::Error>> {
    set_active(None);
    let ui = PrismStudio::new()?;
    let folder = std::env::temp_dir().join(format!("prism-tc-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(&folder)?;
    let take = folder.join("take.mp4");
    std::fs::write(&take, b"take")?;
    let mut project = Project::new("Timecode");
    insert_stream_media_into_project(
        &mut project,
        &take,
        RationalTime::from_integer(70),
        true,
        false,
        Some(rate),
    )?;
    let path = folder.join("edit.prism");
    prism_persistence::save_atomic(&project, &path)?;
    apply_project_summary(&ui, &project, &path);
    let runtime = Rc::new(NativeExportRuntime::new(Some(project), Some(path)));
    bind_editor_callbacks(&ui, &runtime);
    ui.set_active_workspace("EDIT".into());
    Ok((ui, runtime))
}

fn drop_frame(runtime: &NativeExportRuntime) -> bool {
    let project = runtime.project.borrow();
    project.as_ref().is_some_and(|project| {
        project
            .active_sequence_key()
            .is_some_and(|id| project.sequence_drop_frame(*id))
    })
}

#[test]
fn ntsc_sequences_start_drop_frame_and_the_menu_switches_the_count() -> TestResult {
    let (ui, runtime) = session("ntsc", RationalTime::NTSC_FRAME_RATE)?;
    // 70 s at 29.97 is frame 2097: 00:01:09;29 dropping, 00:01:09:27 not.
    assert!(drop_frame(&runtime), "NTSC footage defaults to drop-frame");
    assert!(ui.get_sequence_drop_frame() && ui.get_sequence_drop_frame_allowed());
    assert_eq!(ui.get_duration_label().as_str(), "00:01:09;29");

    ui.invoke_command_invoked("sequence.drop_frame".into());
    assert!(!drop_frame(&runtime), "{}", ui.get_feedback());
    assert!(!ui.get_sequence_drop_frame());
    assert_eq!(ui.get_duration_label().as_str(), "00:01:09:27");

    ui.invoke_command_invoked("edit.undo".into());
    assert!(drop_frame(&runtime), "undo restores drop-frame");
    assert!(ui.get_sequence_drop_frame());
    assert_eq!(ui.get_duration_label().as_str(), "00:01:09;29");

    // A new sequence counts like the open one.
    ui.invoke_command_invoked("sequence.new".into());
    assert!(drop_frame(&runtime), "{}", ui.get_feedback());
    Ok(())
}

#[test]
fn other_rates_refuse_drop_frame() -> TestResult {
    let (ui, runtime) = session("pal", RationalTime::from_integer(25))?;
    assert!(!drop_frame(&runtime));
    assert!(!ui.get_sequence_drop_frame_allowed());
    ui.invoke_command_invoked("sequence.drop_frame".into());
    assert!(!drop_frame(&runtime));
    assert!(
        ui.get_feedback().contains("29.97 or 59.94"),
        "{}",
        ui.get_feedback()
    );
    // The engine refuses it too.
    let mut project = runtime.project.borrow().clone().ok_or("a project")?;
    let sequence_id = *project.active_sequence_key().ok_or("a sequence")?;
    assert!(
        CommandEngine::execute(
            &mut project,
            Command::SetSequenceTimecode {
                sequence_id,
                drop_frame: true,
            },
        )
        .is_err()
    );
    Ok(())
}
