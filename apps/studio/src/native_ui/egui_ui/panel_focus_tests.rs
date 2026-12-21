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
