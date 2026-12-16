//! The Scopes panel reads the Program frame as the chosen signal.

use super::offscreen::{Offscreen, snapshot};
use super::tests::{TestResult, click, settle, studio};
use crate::native_ui::toolkit;

/// A 64 × 32 frame: grey at code 217 (about 2,700 nits in PQ) on the left,
/// code 128 (about 92 nits) on the right.
fn highlight_frame() -> toolkit::Image {
    let rgba: Vec<u8> = (0..64 * 32)
        .flat_map(|index| {
            let code = if index % 64 < 32 { 217 } else { 128 };
            [code, code, code, 255]
        })
        .collect();
    toolkit::rgba_image(&rgba, 64, 32)
}

#[test]
fn scopes_read_the_frame_as_the_chosen_signal() -> TestResult {
    let studio = studio()?;
    studio.ui.set_active_workspace("EDIT".into());
    studio.ui.set_inspector_open(true);
    studio.ui.set_inspector_tab("Scopes".into());
    studio.ui.set_program_scope_mode(1);
    studio.ui.set_program_frame(highlight_frame());
    studio.ui.set_has_program_frame(true);
    let mut screen = Offscreen::new(1440, 900, 2.0)?;
    let image = settle(&mut screen, &studio, 3)?;
    snapshot(&image, "SCOPES_SDR");
    let sdr = studio.scopes.last().ok_or("no SDR measurement")?;
    assert_eq!(
        sdr.frame.stats.samples,
        64 * 32,
        "a paused frame is measured whole"
    );
    assert!(sdr.frame.stats.over_limit.abs() < f32::EPSILON);
    let trace = image
        .pixels
        .iter()
        .filter(|pixel| pixel.g() > 120 && pixel.r() < pixel.g() && pixel.b() < pixel.g())
        .count();
    assert!(trace > 200, "the waveform trace is drawn: {trace}");

    // SDR units, then the PQ signal.
    click(&mut screen, &studio, 316.0, 129.0)?;
    assert_eq!(studio.ui.get_scope_units(), 2, "10-bit levels");
    click(&mut screen, &studio, 105.0, 129.0)?;
    assert_eq!(studio.ui.get_scope_signal(), 1, "PQ");
    let image = settle(&mut screen, &studio, 2)?;
    snapshot(&image, "SCOPES_PQ");
    let pq = studio.scopes.last().ok_or("no PQ measurement")?;
    assert!(
        (pq.frame.stats.over_limit - 0.5).abs() < 1e-3,
        "half the frame is over 1,000 nits: {}",
        pq.frame.stats.over_limit
    );
    assert!(pq.frame.stats.peak_nits > 2_000.0);

    studio.ui.set_program_scope_mode(2);
    let image = settle(&mut screen, &studio, 2)?;
    snapshot(&image, "SCOPES_VECTOR");
    Ok(())
}
