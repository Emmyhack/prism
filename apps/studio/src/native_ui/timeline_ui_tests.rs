//! Export Timeline and Import Timeline in the running workspace: the open
//! sequence is written in each format, a file is never replaced, and an
//! import opens as a new sequence that one undo removes.

use crate::native_ui::active_sequence::set_active;
use crate::native_ui::{
    NativeExportRuntime, PrismStudio, apply_project_summary, bind_editor_callbacks,
    insert_video_into_project,
};
use prism_project::Project;
use prism_timeline::RationalTime;
use std::rc::Rc;

type TestResult = Result<(), Box<dyn std::error::Error>>;

#[test]
fn a_sequence_goes_out_and_comes_back_as_a_new_one() -> TestResult {
    set_active(None);
    let ui = PrismStudio::new()?;
    let fixture = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures/media/av-ntsc-48k.mp4");
    let mut project = Project::new("Interchange");
    insert_video_into_project(&mut project, &fixture, RationalTime::new(1, 1)?)?;
    // An audio track, which an EDL leaves out.
    let sequence_id = *project.sequences.keys().next().ok_or("no sequence")?;
    prism_commands::CommandEngine::execute(
        &mut project,
        prism_commands::Command::CreateTrack {
            sequence_id,
            id: prism_core::TrackId::new(),
            kind: prism_project::TrackKind::Audio,
        },
    )?;
    let folder = std::env::temp_dir().join(format!("prism-timeline-ui-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(&folder)?;
    let path = folder.join("edit.prism");
    prism_persistence::save_atomic(&project, &path)?;
    apply_project_summary(&ui, &project, &path);
    let runtime = Rc::new(NativeExportRuntime::new(Some(project), Some(path)));
    bind_editor_callbacks(&ui, &runtime);
    ui.set_active_workspace("EDIT".into());
    let opened = ui.get_sequence_name().to_string();

    for name in ["cut.otio", "cut.fcpxml", "cut.xml", "cut.edl"] {
        let file = folder.join(name);
        runtime.export_timeline_to(&ui, &file)?;
        assert!(file.is_file(), "{name}");
        assert!(
            ui.get_feedback()
                .starts_with(&format!("Exported the timeline to {}", file.display())),
            "{}",
            ui.get_feedback()
        );
        let again = runtime.export_timeline_to(&ui, &file);
        assert!(again.is_err_and(|error| error.contains("already exists")));
    }
    assert!(
        ui.get_feedback()
            .ends_with(". 1 audio track was left out: export the sound separately"),
        "{}",
        ui.get_feedback()
    );

    let sequences = |runtime: &NativeExportRuntime| {
        runtime
            .project
            .borrow()
            .as_ref()
            .map_or(0, |project| project.sequences.len())
    };
    let (before, depth) = (sequences(&runtime), runtime.undo.borrow().len());
    runtime.import_timeline_from(&ui, &folder.join("cut.otio"))?;
    assert_eq!(sequences(&runtime), before + 1);
    assert_eq!(runtime.undo.borrow().len(), depth + 1, "one undo step");
    assert_eq!(
        ui.get_sequence_name().as_str(),
        opened,
        "the copy keeps the name"
    );
    assert_eq!(ui.get_feedback().as_str(), "Imported cut.otio");
    let open = runtime
        .project
        .borrow()
        .as_ref()
        .and_then(|project| {
            use crate::native_ui::active_sequence::ActiveSequence as _;
            project
                .active_sequence()
                .map(|sequence| sequence.tracks.len())
        })
        .ok_or("no open sequence")?;
    assert!(open > 0, "the imported sequence is open and has tracks");
    assert!(
        runtime
            .import_timeline_from(&ui, &folder.join("cut.edl"))
            .is_err_and(|error| error.contains("cannot import them"))
    );
    ui.invoke_command_invoked("edit.undo".into());
    assert_eq!(sequences(&runtime), before, "undo removes the import");
    std::fs::remove_dir_all(&folder)?;
    Ok(())
}
