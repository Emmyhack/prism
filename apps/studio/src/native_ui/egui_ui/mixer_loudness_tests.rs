//! Per-track loudness in the Mixer: each strip's readout, and the Loudness
//! panel's source list and Match.

use super::Studio;
use super::offscreen::Offscreen;
use super::tests::{MENU, click, settle};
use crate::native_ui::toolkit::Model;
use std::cell::RefCell;

type TestResult = Result<(), Box<dyn std::error::Error>>;

/// A1 reads −18.2 LUFS; clicking it, or picking Mix from the panel's list,
/// asks for that source.
pub(super) fn read_track_loudness(
    screen: &mut Offscreen,
    studio: &Studio,
    actions: &RefCell<Vec<(i32, String, String)>>,
) -> TestResult {
    let rows = studio.ui.get_mixer_tracks();
    let mut a1 = rows.row_data(0).ok_or("no A1 strip")?;
    a1.loudness.short_term = -18.24;
    a1.loudness_source = true;
    rows.set_row_data(0, a1);
    let image = settle(screen, studio, 2)?;
    super::offscreen::snapshot(&image, "MIXER_TRACK_LOUDNESS");
    let (readout, source) = {
        let probe = studio.probe.borrow();
        (
            probe.mixer_strip_loudness.ok_or("no loudness readout")?,
            probe.mixer_loudness_source.ok_or("no source list")?,
        )
    };
    click(
        screen,
        studio,
        readout.center().x,
        readout.center().y - MENU,
    )?;
    assert_eq!(
        actions.borrow().last(),
        Some(&(0, "loudness-source".to_owned(), String::new()))
    );
    // The panel reads A1, 2.3 LU over the Web target: Match closes the gap.
    let matching = studio
        .probe
        .borrow()
        .mixer_loudness_match
        .ok_or("no Match button")?;
    click(
        screen,
        studio,
        matching.center().x,
        matching.center().y - MENU,
    )?;
    assert_eq!(
        actions.borrow().last(),
        Some(&(0, "loudness-match".to_owned(), "-14".to_owned()))
    );
    // The list opens below its button; Mix is its first entry.
    click(screen, studio, source.center().x, source.center().y - MENU)?;
    settle(screen, studio, 2)?;
    click(
        screen,
        studio,
        source.left() + 20.0,
        source.bottom() + 12.0 - MENU,
    )?;
    assert_eq!(
        actions.borrow().last(),
        Some(&(-1, "loudness-source".to_owned(), String::new()))
    );
    Ok(())
}
