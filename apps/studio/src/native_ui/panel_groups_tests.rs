//! Dragging panel tabs between groups (#662) with the real pointer: a tab
//! dropped on the other group joins it, commands and focus keys find it
//! there, the workspace saves it, and Window › Reset Panel Groups returns
//! it.

use crate::native_ui::active_sequence::set_active;
use crate::native_ui::egui_ui::test_window::TestWindow;
use crate::native_ui::project_edit::insert_media_into_project;
use crate::native_ui::{
    NativeExportRuntime, PrismStudio, apply_project_summary, bind_editor_callbacks, panel_groups,
};
use prism_project::Project;
use prism_timeline::RationalTime;
use std::rc::Rc;

type TestResult<T = ()> = Result<T, Box<dyn std::error::Error>>;

#[test]
fn tabs_drag_between_panel_groups_and_reset() -> TestResult {
    set_active(None);
    let folder = std::env::temp_dir().join(format!("prism-panel-groups-{}", std::process::id()));
    std::fs::create_dir_all(&folder)?;
    let mut project = Project::new("Groups");
    insert_media_into_project(
        &mut project,
        &folder.join("clip.mp4"),
        RationalTime::from_integer(2),
        true,
    )?;
    let path = folder.join("groups.prism");
    prism_persistence::save_atomic(&project, &path)?;
    let ui = PrismStudio::new()?;
    apply_project_summary(&ui, &project, &path);
    let runtime = Rc::new(NativeExportRuntime::new(Some(project), Some(path)));
    bind_editor_callbacks(&ui, &runtime);
    let window = TestWindow::new(&ui, &runtime)?;
    ui.set_active_workspace("EDIT".into());
    ui.set_inspector_open(true);
    ui.set_inspector_tab("Properties".into());
    window.draw("GROUPS_BEFORE")?;

    // Drag the Effects tab from the Project group onto the Source group.
    let effects = window.named("Effects").ok_or("no Effects tab")?;
    let controls = window
        .named("Effect Controls")
        .ok_or("no Effect Controls tab")?;
    assert!(
        effects.y > controls.y + 100.0,
        "Effects starts in the lower group"
    );
    // Half way, its name follows the pointer and the Source group is
    // outlined; let go there.
    let button = |pos, pressed| egui::Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: egui::Modifiers::NONE,
    };
    window.frame(vec![egui::Event::PointerMoved(effects)])?;
    window.frame(vec![button(effects, true)])?;
    for step in 1..=8_u8 {
        let at = effects + (controls + egui::vec2(0.0, 60.0) - effects) * (f32::from(step) / 8.0);
        window.frame(vec![egui::Event::PointerMoved(at)])?;
    }
    window.draw("GROUPS_DRAGGING")?;
    window.frame(vec![button(controls + egui::vec2(0.0, 60.0), false)])?;
    window.frame(Vec::new())?;
    assert_eq!(
        panel_groups::group_of(&ui, "Effects"),
        "upper",
        "{}",
        ui.get_feedback()
    );
    assert_eq!(
        ui.get_feedback().as_str(),
        "Effects moved to the Source group"
    );
    assert!(ui.get_inspector_open());
    assert_eq!(ui.get_inspector_tab().as_str(), "Effects", "it is in front");
    assert_eq!(ui.get_focused_panel().as_str(), "upper");
    window.draw("GROUPS_EFFECTS_UP")?;
    let moved = window.named("Effects").ok_or("Effects is not drawn")?;
    assert!(
        (moved.y - controls.y).abs() < 4.0,
        "its tab is in the Source group"
    );

    // The Audio Track Mixer goes down, dropped on the Project group's body.
    let mixer = window.named("Audio Track Mixer").ok_or("no mixer tab")?;
    let project_tab = window.named("Project: Groups").ok_or("no Project tab")?;
    window.drag(mixer, project_tab + egui::vec2(0.0, 120.0))?;
    assert_eq!(panel_groups::group_of(&ui, "Mixer"), "lower");
    assert_eq!(ui.get_browser_tab().as_str(), "Mixer");
    window.draw("GROUPS_MIXER_DOWN")?;
    let mixer = window
        .named("Audio Track Mixer")
        .ok_or("the mixer is not drawn")?;
    assert!(
        (mixer.y - project_tab.y).abs() < 4.0,
        "its tab is in the Project group"
    );

    // A focus key names the mixer by the Source group; it is found below.
    ui.invoke_command_invoked("panel.focus_track_mixer".into());
    window.draw("GROUPS_FOCUS_MIXER")?;
    assert!(!ui.get_inspector_open());
    assert_eq!(ui.get_browser_tab().as_str(), "Mixer");

    // The workspace keeps the moves and accepts the tabs in front.
    let view = runtime.capture_project_view(&ui);
    assert_eq!(view.moved_panels.len(), 2);
    assert!(view.validate().is_ok());

    // Dragging Effects home stores nothing for it.
    let effects = window.named("Effects").ok_or("no Effects tab")?;
    let project_tab = window.named("Project: Groups").ok_or("no Project tab")?;
    window.drag(effects, project_tab)?;
    assert_eq!(panel_groups::group_of(&ui, "Effects"), "lower");
    assert_eq!(ui.get_moved_panels().len(), 1);

    // Window › Reset Panel Groups.
    ui.invoke_command_invoked("window.reset_panel_groups".into());
    assert!(ui.get_moved_panels().is_empty());
    window.draw("GROUPS_RESET")?;
    let mixer = window.named("Audio Track Mixer").ok_or("no mixer tab")?;
    assert!((mixer.y - controls.y).abs() < 4.0, "the mixer is home");
    let _ = std::fs::remove_dir_all(&folder);
    Ok(())
}

/// Reordering tabs (#666): along a group's own strip, and into a place on
/// the other group's strip.
#[test]
fn tabs_reorder_along_a_strip_and_land_where_dropped() -> TestResult {
    set_active(None);
    let ui = PrismStudio::new()?;
    let runtime = Rc::new(NativeExportRuntime::new(None, None));
    bind_editor_callbacks(&ui, &runtime);
    let window = TestWindow::new(&ui, &runtime)?;
    ui.set_active_workspace("EDIT".into());
    ui.set_inspector_open(true);
    ui.set_inspector_tab("Properties".into());
    window.draw("ORDER_BEFORE")?;

    // Timecode, last of the Source group, dragged to just before Effect
    // Controls.
    let timecode = window.named("Timecode").ok_or("no Timecode tab")?;
    let controls = window
        .named("Effect Controls")
        .ok_or("no Effect Controls tab")?;
    assert!(timecode.x > controls.x);
    window.drag(timecode, controls - egui::vec2(8.0, 0.0))?;
    assert_eq!(
        ui.get_feedback().as_str(),
        "Timecode moved along the Source group's tabs"
    );
    window.draw("ORDER_TIMECODE_FIRST")?;
    let timecode = window.named("Timecode").ok_or("no Timecode tab")?;
    let controls = window
        .named("Effect Controls")
        .ok_or("no Effect Controls tab")?;
    let source = window.named("Source: (no clips)").ok_or("no Source tab")?;
    assert!(
        source.x < timecode.x && timecode.x < controls.x,
        "the anchor, then Timecode, then Effect Controls"
    );
    assert!((timecode.y - controls.y).abs() < 4.0, "still in its group");

    // Effects, from the Project group, dropped just before Scopes (after
    // Colour), with the bar showing where while it is held there. (The
    // header's Colour workspace tab shares the Colour panel's name.)
    let effects = window.named("Effects").ok_or("no Effects tab")?;
    let mixer = window.named("Audio Track Mixer").ok_or("no mixer tab")?;
    let scopes = window.named("Scopes").ok_or("no Scopes tab")?;
    let target = scopes - egui::vec2(10.0, 0.0);
    let button = |pos, pressed| egui::Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: egui::Modifiers::NONE,
    };
    window.frame(vec![egui::Event::PointerMoved(effects)])?;
    window.frame(vec![button(effects, true)])?;
    for step in 1..=8_u8 {
        window.frame(vec![egui::Event::PointerMoved(
            effects + (target - effects) * (f32::from(step) / 8.0),
        )])?;
    }
    window.draw("ORDER_DRAGGING")?;
    window.frame(vec![button(target, false)])?;
    window.frame(Vec::new())?;
    assert_eq!(panel_groups::group_of(&ui, "Effects"), "upper");
    window.draw("ORDER_EFFECTS_PLACED")?;
    let effects = window.named("Effects").ok_or("no Effects tab")?;
    let scopes = window.named("Scopes").ok_or("no Scopes tab")?;
    assert!(
        mixer.x < effects.x && effects.x < scopes.x && (effects.y - scopes.y).abs() < 4.0,
        "in the Source group, just before Scopes: {mixer:?} {effects:?} {scopes:?}"
    );

    // Saved with the workspace; Reset Panel Groups restores the default.
    let view = runtime.capture_project_view(&ui);
    assert!(!view.panel_order.is_empty());
    assert!(view.validate().is_ok());
    ui.invoke_command_invoked("window.reset_panel_groups".into());
    assert!(ui.get_panel_order().is_empty());
    window.draw("ORDER_RESET")?;
    let timecode = window.named("Timecode").ok_or("no Timecode tab")?;
    let sound = window.named("Sound").ok_or("no Sound tab")?;
    assert!(sound.x < timecode.x, "Timecode is back after Sound");
    Ok(())
}
