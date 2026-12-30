//! Read XMP Sidecar (#732): another application's sidecar comes into the
//! selected media's logging fields from the Metadata panel, in one undoable
//! step, keeping fields the sidecar lacks.

use crate::native_ui::active_sequence::set_active;
use crate::native_ui::egui_ui::test_window::TestWindow;
use crate::native_ui::project_edit::insert_media_into_project;
use crate::native_ui::{NativeExportRuntime, PrismStudio, bind_editor_callbacks};
use prism_project::{MarkerColor, MediaLog, Project};
use prism_timeline::RationalTime;
use std::rc::Rc;

type TestResult<T = ()> = Result<T, Box<dyn std::error::Error>>;

const FOREIGN: &str = r#"<x:xmpmeta xmlns:x="adobe:ns:meta/"><rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#">
 <rdf:Description rdf:about="" xmlns:dc="http://purl.org/dc/elements/1.1/" xmlns:xmpDM="http://ns.adobe.com/xmp/1.0/DynamicMedia/" xmlns:xmp="http://ns.adobe.com/xap/1.0/"
   xmpDM:scene="21B" xmpDM:takeNumber="4" xmp:Label="Select">
  <dc:description><rdf:Alt><rdf:li xml:lang="x-default">Rooftop at dawn</rdf:li></rdf:Alt></dc:description>
 </rdf:Description></rdf:RDF></x:xmpmeta>"#;

fn logged(runtime: &NativeExportRuntime) -> MediaLog {
    runtime
        .project
        .borrow()
        .as_ref()
        .and_then(|project| {
            let id = *project.media.keys().next()?;
            project.media_log(id).cloned()
        })
        .unwrap_or_default()
}

#[test]
fn a_sidecar_is_read_into_the_logging_fields() -> TestResult {
    set_active(None);
    let folder = std::env::temp_dir().join(format!("prism-read-xmp-{}", std::process::id()));
    std::fs::create_dir_all(&folder)?;
    let media = folder.join("roof.mov");
    let mut project = Project::new("Sidecars");
    insert_media_into_project(&mut project, &media, RationalTime::from_integer(2), false)?;
    let ui = PrismStudio::new()?;
    let path = folder.join("sidecars.prism");
    prism_persistence::save_atomic(&project, &path)?;
    let runtime = Rc::new(NativeExportRuntime::new(Some(project), Some(path)));
    bind_editor_callbacks(&ui, &runtime);
    ui.set_selected_media_index(0);

    // No sidecar yet.
    let missing = runtime.handle("metadata.read_sidecar", &ui);
    assert_eq!(
        missing,
        Err("There is no roof.xmp beside the media".to_owned())
    );

    // Notes typed in Prism stay; the sidecar's values come in.
    {
        let id = *runtime
            .project
            .borrow()
            .as_ref()
            .ok_or("project")?
            .media
            .keys()
            .next()
            .ok_or("media")?;
        runtime.commit(
            &ui,
            prism_commands::Command::SetMediaLog {
                id,
                log: MediaLog {
                    notes: "Check focus".to_owned(),
                    scene: "old".to_owned(),
                    ..MediaLog::default()
                },
            },
            "Log",
        )?;
    }
    std::fs::write(folder.join("roof.xmp"), FOREIGN)?;
    let window = TestWindow::new(&ui, &runtime)?;
    window.set_size(1440, 900);
    ui.set_active_workspace("EDIT".into());
    ui.set_browser_tab("Metadata".into());
    ui.set_selected_media_index(0);
    runtime.show_metadata(&ui, &media.to_string_lossy());
    window.draw("READ_SIDECAR")?;
    let depth = runtime.undo.borrow().len();
    // The button is named by its hint.
    let read = window
        .named("Bring the values in the .xmp sidecar beside the media into these fields, whichever application wrote it; fields it lacks keep their values")
        .ok_or("no Read XMP Sidecar")?;
    window.click(read)?;
    window.draw("READ_SIDECAR_DONE")?;
    assert_eq!(
        ui.get_feedback().as_str(),
        "Read the logging fields from roof.xmp"
    );
    assert_eq!(runtime.undo.borrow().len(), depth + 1);
    let log = logged(&runtime);
    assert_eq!(log.description, "Rooftop at dawn");
    assert_eq!(log.scene, "21B");
    assert_eq!(log.take, "4");
    assert_eq!(log.notes, "Check focus");
    assert_eq!(log.label, Some(MarkerColor::Red));

    // Reading again changes nothing and adds no step.
    runtime.handle("metadata.read_sidecar", &ui)?;
    assert_eq!(
        ui.get_feedback().as_str(),
        "The logging fields already match roof.xmp"
    );
    assert_eq!(runtime.undo.borrow().len(), depth + 1);

    // One undo takes the read back.
    ui.invoke_command_invoked("edit.undo".into());
    assert_eq!(logged(&runtime).scene, "old");
    std::fs::remove_dir_all(&folder)?;
    Ok(())
}

/// #734: importing a file with a sidecar gives it the sidecar's logging
/// values in the import's own undo step.
#[test]
fn importing_media_reads_its_sidecar() -> TestResult {
    let folder = std::env::temp_dir().join(format!("prism-import-xmp-{}", std::process::id()));
    std::fs::create_dir_all(&folder)?;
    std::fs::write(folder.join("roof.xmp"), FOREIGN)?;
    let mut project = Project::new("Imports");
    let undo = insert_media_into_project(
        &mut project,
        &folder.join("roof.mov"),
        RationalTime::from_integer(2),
        false,
    )?;
    let id = *project.media.keys().next().ok_or("media")?;
    let log = project.media_log(id).cloned().unwrap_or_default();
    assert_eq!(log.description, "Rooftop at dawn");
    assert_eq!(log.scene, "21B");
    assert_eq!(log.label, Some(MarkerColor::Red));
    // Undoing the import takes the asset and its log away together.
    undo.apply(&mut project)?;
    assert!(project.media.is_empty());
    assert!(project.media_logs().is_empty());
    std::fs::remove_dir_all(&folder)?;
    Ok(())
}
