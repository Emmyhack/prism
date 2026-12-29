//! Custom guides (#712): added from the menu commands, dragged and dragged
//! off in a real window, locked, saved with the view, and kept as named
//! sets applied in another project.

use crate::native_ui::active_sequence::set_active;
use crate::native_ui::egui_ui::test_window::TestWindow;
use crate::native_ui::project_edit::insert_media_into_project;
use crate::native_ui::{
    NativeExportRuntime, PrismStudio, apply_project_summary, bind_editor_callbacks,
};
use crate::view_preferences::Guide;
use prism_project::Project;
use prism_timeline::RationalTime;
use std::rc::Rc;

type TestResult<T = ()> = Result<T, Box<dyn std::error::Error>>;

fn fixture(name: &str) -> TestResult<(PrismStudio, Rc<NativeExportRuntime>, std::path::PathBuf)> {
    set_active(None);
    let folder = std::env::temp_dir().join(format!("prism-guides-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&folder)?;
    let mut project = Project::new("Guides");
    insert_media_into_project(
        &mut project,
        &folder.join("shot.mp4"),
        RationalTime::from_integer(4),
        true,
    )?;
    let path = folder.join("guides.prism");
    prism_persistence::save_atomic(&project, &path)?;
    let ui = PrismStudio::new()?;
    apply_project_summary(&ui, &project, &path);
    let runtime = Rc::new(NativeExportRuntime::new(Some(project), Some(path)));
    bind_editor_callbacks(&ui, &runtime);
    Ok((ui, runtime, folder))
}

fn run(runtime: &NativeExportRuntime, ui: &PrismStudio, command: &str) -> TestResult {
    runtime.handle(command, ui)?;
    Ok(())
}

#[test]
fn guides_add_drag_lock_and_save_as_sets() -> TestResult {
    let (ui, runtime, folder) = fixture("sets")?;
    *runtime.guide_set_store.borrow_mut() = Some(folder.join("guide-sets.json"));
    run(&runtime, &ui, "guides.add_vertical")?;
    run(&runtime, &ui, "guides.add_horizontal")?;
    run(&runtime, &ui, "guides.add_vertical")?;
    assert_eq!(ui.get_custom_guides().len(), 3);
    assert!((ui.get_custom_guides()[2].at - 1.0 / 3.0).abs() < 1e-6);

    // Saved as a set under the name in the dialog, then applied after Clear.
    run(&runtime, &ui, "guides.save_dialog")?;
    assert_eq!(ui.get_sequence_dialog().as_str(), "save-guides");
    assert_eq!(ui.get_sequence_dialog_name().as_str(), "Guides 1");
    ui.set_sequence_dialog_name("Thirds".into());
    run(&runtime, &ui, "guides.save_set")?;
    assert!(ui.get_sequence_dialog().is_empty());
    let saved = ui.get_custom_guides();
    run(&runtime, &ui, "guides.clear")?;
    assert!(ui.get_custom_guides().is_empty());
    assert!(
        runtime.handle("guides.clear", &ui).is_err(),
        "nothing to clear"
    );
    assert!(
        runtime.handle("guides.save_dialog", &ui).is_err(),
        "no guides to save"
    );

    // Another runtime (another project) reads the set from the file.
    let (other_ui, other, _) = fixture("other")?;
    *other.guide_set_store.borrow_mut() = Some(folder.join("guide-sets.json"));
    assert_eq!(other.guide_sets().len(), 1);
    run(&other, &other_ui, "guides.set.apply.0")?;
    assert_eq!(other_ui.get_custom_guides(), saved);
    run(&other, &other_ui, "guides.set.delete.0")?;
    assert!(other.guide_sets().is_empty());
    assert!(crate::guide_sets::load(&folder.join("guide-sets.json"))?.is_empty());

    // Guides, shown and locked are kept with the project's view.
    other_ui.set_custom_guides_locked(true);
    let view = super::capture_view(&other_ui);
    assert_eq!(view.custom_guides, saved);
    assert!(view.custom_guides_locked);
    view.validate()?;
    let fresh = PrismStudio::new()?;
    super::apply_view(&fresh, &view);
    assert_eq!(fresh.get_custom_guides(), saved);
    assert!(fresh.get_custom_guides_locked());
    Ok(())
}

#[test]
fn guides_drag_in_the_program_monitor() -> TestResult {
    let (ui, runtime, _) = fixture("window")?;
    let window = TestWindow::new(&ui, &runtime)?;
    window.set_size(1440, 900);
    ui.set_active_workspace("EDIT".into());
    run(&runtime, &ui, "guides.add_vertical")?;
    window.draw("GUIDES")?;
    let picture = window.probe().guide_picture.ok_or("no guides drawn")?;
    let at = |guide: &Guide| picture.left() + guide.at * picture.width();

    // Drag the middle guide to a quarter of the way across.
    let guide = ui.get_custom_guides()[0];
    let y = picture.center().y;
    window.drag(
        egui::pos2(at(&guide), y),
        egui::pos2(picture.left() + picture.width() * 0.25, y),
    )?;
    let moved = ui.get_custom_guides()[0];
    assert!((moved.at - 0.25).abs() < 0.01, "{moved:?}");

    // Locked, it stays put.
    run(&runtime, &ui, "guides.toggle_lock")?;
    window.draw("GUIDES_LOCKED")?;
    window.drag(
        egui::pos2(at(&moved), y),
        egui::pos2(picture.left() + picture.width() * 0.75, y),
    )?;
    assert_eq!(ui.get_custom_guides()[0], moved);

    // Unlocked, dragging it off the picture removes it.
    run(&runtime, &ui, "guides.toggle_lock")?;
    window.draw("GUIDES_UNLOCKED")?;
    window.drag(
        egui::pos2(at(&moved), y),
        egui::pos2(picture.left() - 40.0, y),
    )?;
    assert!(ui.get_custom_guides().is_empty(), "{}", ui.get_feedback());
    Ok(())
}
