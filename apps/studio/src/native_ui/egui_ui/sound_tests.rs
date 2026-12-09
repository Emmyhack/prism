//! The Sound panel draws for an untyped and a typed clip, and its type
//! buttons send `sound.type.*`.

use super::{MENU, Offscreen, TestResult, click, recorded_commands, settle, snapshot, studio};
use crate::native_ui::toolkit;

#[test]
fn the_sound_panel_offers_types_then_controls() -> TestResult {
    let studio = studio()?;
    let commands = recorded_commands(&studio.ui);
    studio.ui.set_active_workspace("EDIT".into());
    studio.ui.set_inspector_open(true);
    studio.ui.set_inspector_tab("Sound".into());
    studio.ui.set_sound_clip(true);
    let mut screen = Offscreen::new(1440, 900, 2.0)?;
    let untyped = settle(&mut screen, &studio, 3)?;
    snapshot(&untyped, "SOUND_UNTYPED");
    let music = studio.probe.borrow().sound_types[1].ok_or("no Music button")?;
    click(
        &mut screen,
        &studio,
        music.center().x,
        music.center().y - MENU,
    )?;
    assert_eq!(commands.borrow().as_slice(), ["sound.type.music"]);

    // Typed Dialogue with Reduce Rumble on: its slider appears.
    studio.ui.set_sound_type("dialogue".into());
    studio
        .ui
        .set_sound_controls(toolkit::list(vec![5.0, -1.0, -1.0]));
    let typed = settle(&mut screen, &studio, 3)?;
    snapshot(&typed, "SOUND_DIALOGUE");
    assert_ne!(untyped.pixels, typed.pixels, "the controls are drawn");
    Ok(())
}
