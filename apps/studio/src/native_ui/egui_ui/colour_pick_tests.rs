//! The Colour panel's eyedropper: Pick from Program arms it, and a click on
//! the Program picture sets the HSL Secondary key to the colour there.

use super::{MENU, Offscreen, TestResult, click, recorded_commands, settle, snapshot, studio};
use crate::native_ui::toolkit;

#[test]
fn the_eyedropper_sets_the_key_from_the_program_picture() -> TestResult {
    let studio = studio()?;
    let commands = recorded_commands(&studio.ui);
    studio.ui.set_active_workspace("EDIT".into());
    studio.ui.set_inspector_open(true);
    studio.ui.set_inspector_tab("Colour".into());
    studio.ui.set_monitor_height(1100.0);
    studio.ui.set_colour_clip(true);
    let secondary = prism_project::VIDEO_EFFECTS[10].values();
    studio.ui.set_colour_secondary(toolkit::list(secondary));
    // A 16 by 9 frame: red on the left half, blue on the right.
    let pixels: Vec<u8> = (0..16 * 9)
        .flat_map(|index| {
            if index % 16 < 8 {
                [0xff, 0x00, 0x00, 0xff]
            } else {
                [0x00, 0x00, 0xff, 0xff]
            }
        })
        .collect();
    studio.ui.set_sequence_width(1920);
    studio.ui.set_sequence_height(1080);
    studio.ui.set_has_program_frame(true);
    studio
        .ui
        .set_program_frame(toolkit::rgba_image(&pixels, 16, 9));
    let mut screen = Offscreen::new(1440, 1500, 2.0)?;
    settle(&mut screen, &studio, 3)?;
    let pick = |screen: &mut Offscreen| -> TestResult {
        let button = studio.probe.borrow().colour_pick.ok_or("no Pick button")?;
        click(screen, &studio, button.center().x, button.center().y - MENU)
    };
    let picture = studio
        .probe
        .borrow()
        .program_image
        .ok_or("no Program picture")?;
    let at = |across: f32| {
        (
            picture.left() + picture.width() * across,
            picture.center().y - MENU,
        )
    };
    // Unarmed, a click on the picture picks nothing.
    let (x, y) = at(0.25);
    click(&mut screen, &studio, x, y)?;
    assert!(commands.borrow().is_empty());
    pick(&mut screen)?;
    assert!(studio.ui.colour_picking());
    let armed = settle(&mut screen, &studio, 2)?;
    snapshot(&armed, "COLOUR_PICK");
    click(&mut screen, &studio, x, y)?;
    assert!(!studio.ui.colour_picking(), "one pick, then it stands down");
    assert_eq!(
        commands.borrow().last().map(String::as_str),
        Some("colour.set.secondary.0=0.0,1=1.000,2=0.500")
    );
    pick(&mut screen)?;
    let (x, y) = at(0.75);
    click(&mut screen, &studio, x, y)?;
    assert_eq!(
        commands.borrow().last().map(String::as_str),
        Some("colour.set.secondary.0=240.0,1=1.000,2=0.500")
    );
    // Clicking the button again stands the eyedropper down.
    pick(&mut screen)?;
    pick(&mut screen)?;
    assert!(!studio.ui.colour_picking());
    assert_eq!(commands.borrow().len(), 2);
    Ok(())
}
