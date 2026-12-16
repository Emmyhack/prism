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
    // Match Loudness, under the types, for any audio clip.
    let matching = studio.probe.borrow().sound_match.ok_or("no Match button")?;
    click(
        &mut screen,
        &studio,
        matching.center().x,
        matching.center().y - MENU,
    )?;
    let hum = studio
        .probe
        .borrow()
        .sound_hum
        .ok_or("no Find Hum button")?;
    click(&mut screen, &studio, hum.center().x, hum.center().y - MENU)?;
    assert_eq!(
        commands.borrow().as_slice(),
        ["sound.type.music", "sound.match", "sound.find_hum"]
    );

    // Typed Dialogue with Enhance Speech and Reduce Rumble on: their
    // sliders appear.
    studio.ui.set_sound_type("dialogue".into());
    studio
        .ui
        .set_sound_controls(toolkit::list(vec![5.0, -1.0, -1.0, -1.0, -1.0, 7.0]));
    studio
        .ui
        .set_sound_match_text("Matched 2 clips to -23.0 LUFS".into());
    studio
        .ui
        .set_sound_hum_text("Removed 50.0 Hz hum from 1 clip".into());
    let typed = settle(&mut screen, &studio, 3)?;
    snapshot(&typed, "SOUND_DIALOGUE");
    assert_ne!(untyped.pixels, typed.pixels, "the controls are drawn");
    Ok(())
}
