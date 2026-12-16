//! The Mixer's record controls: each strip's arm button and the mix strip's
//! Record button, which reads Stop while a take runs.

use super::Studio;
use super::offscreen::Offscreen;
use super::tests::{MENU, click, settle};
use std::cell::RefCell;

type TestResult = Result<(), Box<dyn std::error::Error>>;

/// Clicks A1's arm button and Record, then checks Record shows the take.
pub(super) fn arm_and_record(
    screen: &mut Offscreen,
    studio: &Studio,
    actions: &RefCell<Vec<(i32, String, String)>>,
) -> TestResult {
    let (arm, record) = {
        let probe = studio.probe.borrow();
        (
            probe.mixer_arm.ok_or("no arm button")?,
            probe.mixer_record.ok_or("no Record button")?,
        )
    };
    click(screen, studio, arm.center().x, arm.center().y - MENU)?;
    assert_eq!(
        actions.borrow().last(),
        Some(&(0, "arm".to_owned(), String::new()))
    );
    click(screen, studio, record.center().x, record.center().y - MENU)?;
    assert_eq!(
        actions.borrow().last(),
        Some(&(-1, "record".to_owned(), String::new()))
    );
    studio.ui.set_input_recording("Recording 0:03".into());
    let image = settle(screen, studio, 2)?;
    super::offscreen::snapshot(&image, "MIXER_RECORDING");
    studio.ui.set_input_recording("".into());
    Ok(())
}
