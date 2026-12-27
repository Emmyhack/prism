//! Floating panels in a window (#640): Undock Panel from a tab's menu,
//! the panel drawn in its own window and gone from its group, the Dock
//! button, Window › Dock All Panels, and the saved workspace.

use crate::native_ui::active_sequence::set_active;
use crate::native_ui::egui_ui::test_window::TestWindow;
use crate::native_ui::project_edit::insert_media_into_project;
use crate::native_ui::{
    NativeExportRuntime, PrismStudio, apply_project_summary, bind_editor_callbacks,
};
use prism_project::Project;
use prism_timeline::RationalTime;
use std::rc::Rc;

type TestResult<T = ()> = Result<T, Box<dyn std::error::Error>>;

fn floating(ui: &PrismStudio) -> Vec<String> {
    ui.get_floating_panels()
        .into_iter()
        .map(|panel| panel.id)
        .collect()
}

#[test]
fn panels_float_in_their_own_windows_and_dock_back() -> TestResult {
    set_active(None);
    let folder = std::env::temp_dir().join(format!("prism-floating-{}", std::process::id()));
    std::fs::create_dir_all(&folder)?;
    let mut project = Project::new("Floating");
    insert_media_into_project(
        &mut project,
        &folder.join("clip.mp4"),
        RationalTime::from_integer(2),
        true,
    )?;
    let path = folder.join("floating.prism");
    prism_persistence::save_atomic(&project, &path)?;
    let ui = PrismStudio::new()?;
    apply_project_summary(&ui, &project, &path);
    let runtime = Rc::new(NativeExportRuntime::new(Some(project), Some(path)));
    bind_editor_callbacks(&ui, &runtime);
    let window = TestWindow::new(&ui, &runtime)?;
    ui.set_active_workspace("EDIT".into());
    ui.set_inspector_open(true);
    ui.set_inspector_tab("Mixer".into());
    window.draw("FLOATING_BEFORE")?;

    // Right-click the Audio Track Mixer tab and undock it.
    let tab = window.named("Audio Track Mixer").ok_or("no mixer tab")?;
    window.right_click(tab)?;
    window.draw("FLOATING_MENU")?;
    let undock = window.named("Undock Panel").ok_or("no Undock Panel")?;
    window.click(undock)?;
    window.draw("FLOATING_MIXER")?;
    assert_eq!(floating(&ui), ["Mixer"], "{}", ui.get_feedback());
    assert!(!ui.get_inspector_open(), "the group shows Source");
    let probe = window.probe();
    let (id, contents) = probe.floating.first().ok_or("no floating window")?;
    assert_eq!(id, "Mixer");
    assert!(
        contents.width() >= 150.0 && contents.height() >= 150.0,
        "{contents:?}"
    );
    // Its tab has left the group: the only thing named for it now is its
    // window's title bar, just above the window's contents.
    let window_area = contents.expand2(egui::vec2(0.0, 60.0));
    assert!(
        window
            .named("Audio Track Mixer")
            .is_none_or(|at| window_area.contains(at)),
        "the tab is gone from the group"
    );

    // The saved workspace keeps it, and a fresh one has none.
    let view = runtime.capture_project_view(&ui);
    assert_eq!(view.floating_panels.len(), 1);
    assert!(view.validate().is_ok());

    // Scopes too; then its window's Dock button puts it back in front.
    ui.set_inspector_open(true);
    ui.set_inspector_tab("Scopes".into());
    window.draw("FLOATING_MIXER")?;
    window.right_click(window.named("Scopes").ok_or("no scopes tab")?)?;
    window.draw("FLOATING_MENU")?;
    window.click(window.named("Undock Panel").ok_or("no Undock Panel")?)?;
    window.draw("FLOATING_TWO")?;
    assert_eq!(floating(&ui), ["Mixer", "Scopes"]);
    let dock = window
        .named("Put Scopes back in its panel group")
        .ok_or("no Dock button")?;
    window.click(dock)?;
    window.draw("FLOATING_DOCKED")?;
    assert_eq!(floating(&ui).len(), 1, "{}", ui.get_feedback());
    assert!(ui.get_inspector_open(), "docked in front");

    // Window › Dock All Panels brings the rest back.
    ui.invoke_command_invoked("window.dock_all".into());
    assert!(floating(&ui).is_empty(), "{}", ui.get_feedback());
    assert_eq!(ui.get_feedback().as_str(), "Docked 1 panel");
    window.draw("FLOATING_AFTER")?;
    assert!(window.probe().floating.is_empty());
    let _ = std::fs::remove_dir_all(&folder);
    Ok(())
}
