//! Panel focus and maximize in the Edit workspace (`docs/QUESTIONS.md`,
//! "Panel focus and maximize"), driven by the real keys.

use super::offscreen::{Offscreen, snapshot};
use super::tests::{TestResult, settle, studio};
use egui::{Key, Modifiers};

#[test]
fn shortcuts_focus_and_maximize_panel_groups() -> TestResult {
    let studio = studio()?;
    studio.ui.set_active_workspace("EDIT".into());
    let mut screen = Offscreen::new(1440, 900, 1.0)?;
    settle(&mut screen, &studio, 2)?;
    let normal = studio.probe.borrow().program.ok_or("no Program group")?;
    assert!(studio.probe.borrow().maximized.is_none());

    assert!(studio.key_pressed(Key::Num4, Modifiers::SHIFT, false));
    assert_eq!(studio.ui.get_focused_panel().as_str(), "program");
    assert!(studio.key_pressed(Key::Backtick, Modifiers::NONE, false));
    assert_eq!(studio.ui.get_maximized_panel().as_str(), "program");
    settle(&mut screen, &studio, 2)?;
    let probe = studio.probe.borrow().clone();
    let full = probe.maximized.ok_or("nothing maximized")?;
    assert_eq!(probe.program, Some(full), "Program fills the workspace");
    assert!(full.width() > normal.width() * 1.5 && full.height() > normal.height());

    // Focusing another group while maximized shows that group instead.
    assert!(studio.key_pressed(Key::Num1, Modifiers::SHIFT, false));
    assert_eq!(studio.ui.get_focused_panel().as_str(), "lower");
    assert_eq!(studio.ui.get_maximized_panel().as_str(), "lower");
    settle(&mut screen, &studio, 2)?;
    assert!(studio.probe.borrow().program.is_none(), "Program is hidden");

    // Shift+6 brings the Audio Track Mixer forward in the Source group,
    // and Shift+8 the Media Browser in the Project group.
    assert!(studio.key_pressed(Key::Num6, Modifiers::SHIFT, false));
    assert_eq!(studio.ui.get_focused_panel().as_str(), "upper");
    assert_eq!(studio.ui.get_maximized_panel().as_str(), "upper");
    assert_eq!(studio.ui.get_inspector_tab().as_str(), "Mixer");
    let image = settle(&mut screen, &studio, 2)?;
    snapshot(&image, "PANEL_MAXIMIZED_MIXER-1440");
    assert!(studio.key_pressed(Key::Num8, Modifiers::SHIFT, false));
    assert_eq!(studio.ui.get_browser_tab().as_str(), "Media Browser");
    assert_eq!(studio.ui.get_maximized_panel().as_str(), "lower");
    settle(&mut screen, &studio, 2)?;

    assert!(studio.key_pressed(Key::Num3, Modifiers::SHIFT, false));
    let image = settle(&mut screen, &studio, 2)?;
    snapshot(&image, "PANEL_MAXIMIZED_TIMELINE-1440");
    assert_eq!(studio.ui.get_maximized_panel().as_str(), "timeline");

    assert!(studio.key_pressed(Key::Backtick, Modifiers::NONE, false));
    settle(&mut screen, &studio, 2)?;
    assert!(studio.ui.get_maximized_panel().is_empty());
    assert!(studio.probe.borrow().maximized.is_none());
    assert_eq!(studio.probe.borrow().program, Some(normal));
    Ok(())
}

/// Maximize Frame in the Colour workspace (#654): the focused Colour group
/// fills it, the maximize belongs to Colour, and a tab click focuses a group.
#[test]
fn colour_workspace_maximizes_its_own_groups() -> TestResult {
    let studio = studio()?;
    studio.ui.set_active_workspace("COLOUR".into());
    // Focus left in an Edit group: Colour maximizes its monitor.
    studio.ui.set_focused_panel("upper".into());
    let mut screen = Offscreen::new(1440, 900, 1.0)?;
    settle(&mut screen, &studio, 2)?;
    let monitor = studio.probe.borrow().program.ok_or("no Colour Monitor")?;
    assert!(studio.probe.borrow().maximized.is_none());

    assert!(studio.key_pressed(Key::Backtick, Modifiers::NONE, false));
    assert_eq!(studio.ui.get_active_workspace().as_str(), "COLOUR");
    assert_eq!(studio.ui.get_maximized_panel().as_str(), "program");
    assert_eq!(studio.ui.get_maximized_workspace().as_str(), "COLOUR");
    let image = settle(&mut screen, &studio, 2)?;
    snapshot(&image, "COLOUR_MAXIMIZED_MONITOR-1440");
    let full = studio.probe.borrow().maximized.ok_or("nothing maximized")?;
    assert_eq!(studio.probe.borrow().program, Some(full));
    assert!(full.width() > monitor.width() * 1.5 && full.height() > monitor.height());

    // Edit keeps its own layout; Colour's maximize waits for its return.
    studio.ui.set_active_workspace("EDIT".into());
    settle(&mut screen, &studio, 2)?;
    assert!(
        studio.probe.borrow().maximized.is_none(),
        "Edit is not maximized"
    );
    studio.ui.set_active_workspace("COLOUR".into());
    settle(&mut screen, &studio, 2)?;
    let again = studio
        .probe
        .borrow()
        .maximized
        .ok_or("not maximized on return")?;
    assert_eq!(studio.probe.borrow().program, Some(again));
    assert!(again.min == full.min && (again.width() - full.width()).abs() < 0.5);

    // ` restores.
    assert!(studio.key_pressed(Key::Backtick, Modifiers::NONE, false));
    settle(&mut screen, &studio, 2)?;
    assert!(studio.ui.get_maximized_panel().is_empty());
    let restored = studio.probe.borrow().program.ok_or("no Colour Monitor")?;
    assert!((restored.left() - monitor.left()).abs() < 0.5);
    assert!(studio.probe.borrow().maximized.is_none());

    // Clicking the Clip Grid's tab focuses it; ` then fills Colour with it.
    super::tests::click(
        &mut screen,
        &studio,
        restored.left() - 200.0,
        restored.top() + 12.0,
    )?;
    assert_eq!(studio.ui.get_focused_panel().as_str(), "clip_grid");
    assert!(studio.key_pressed(Key::Backtick, Modifiers::NONE, false));
    assert_eq!(studio.ui.get_maximized_panel().as_str(), "clip_grid");
    let image = settle(&mut screen, &studio, 2)?;
    snapshot(&image, "COLOUR_MAXIMIZED_GRID-1440");
    assert!(
        studio.probe.borrow().program.is_none(),
        "the monitor is hidden"
    );
    assert!(studio.probe.borrow().maximized.is_some());

    // A focus key goes to Edit, which is not maximized.
    assert!(studio.key_pressed(Key::Num4, Modifiers::SHIFT, false));
    assert_eq!(studio.ui.get_active_workspace().as_str(), "EDIT");
    settle(&mut screen, &studio, 2)?;
    assert!(studio.probe.borrow().maximized.is_none());
    Ok(())
}
