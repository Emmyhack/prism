//! Your own presets in the Effects browser: listed under the built-in ones,
//! and a click applies one.

use super::{MENU, Offscreen, TestResult, click, recorded_commands, settle, snapshot, studio};
use crate::native_ui::toolkit;
use crate::saved_presets::SavedPreset;
use std::path::Path;

#[test]
fn your_presets_are_listed_and_apply_on_click() -> TestResult {
    let studio = studio()?;
    let commands = recorded_commands(&studio.ui);
    studio.ui.set_active_workspace("EDIT".into());
    studio.ui.set_has_project(true);
    studio.ui.set_browser_tab("Effects".into());
    studio
        .ui
        .set_effect_catalog(toolkit::list(crate::native_ui::effects_ui::catalog_items(
            "",
        )));
    studio.ui.set_own_presets(vec![
        SavedPreset::new(Path::new("/looks/Warm film.prism-effects.json"), false),
        SavedPreset::new(Path::new("/sound/Small room.prism-effects.json"), true),
    ]);
    let mut screen = Offscreen::new(1440, 900, 2.0)?;
    settle(&mut screen, &studio, 2)?;
    let tab = studio
        .probe
        .borrow()
        .effect_presets_tab
        .ok_or("missing Presets tab")?
        .center();
    click(&mut screen, &studio, tab.x, tab.y - MENU)?;
    let image = settle(&mut screen, &studio, 2)?;
    snapshot(&image, "OWN_PRESETS");
    let row = studio
        .probe
        .borrow()
        .own_preset_row
        .ok_or("your presets are not listed")?
        .center();
    click(&mut screen, &studio, row.x, row.y - MENU)?;
    assert_eq!(
        commands.borrow().last().map(String::as_str),
        Some("effect.preset.own.1")
    );
    Ok(())
}
