//! Media intelligence search in Studio. Runs inside the offscreen workspace
//! test on its real fixture media; the analysis itself is tested in
//! `prism-media` (`tests/insight.rs`).

use super::egui_ui::test_window::TestWindow;
use super::familiarity_tests::draw;
use super::toolkit::Model;
use super::{NativeExportRuntime, PrismStudio};
use std::time::{Duration, Instant};

type TestResult = Result<(), Box<dyn std::error::Error>>;

fn names(ui: &PrismStudio) -> Vec<String> {
    ui.get_media_cards()
        .iter()
        .map(|card| card.name.to_string())
        .collect()
}

/// Analyses the media and waits for it.
fn analyse(ui: &PrismStudio, runtime: &NativeExportRuntime) -> TestResult {
    runtime.handle("media.analyse", ui)?;
    let deadline = Instant::now() + Duration::from_secs(120);
    while runtime.insights.borrow().job.is_some() {
        if Instant::now() > deadline {
            return Err("media analysis did not finish".into());
        }
        std::thread::sleep(Duration::from_millis(20));
        runtime.poll_insights(ui);
    }
    Ok(())
}

pub(super) fn exercise(
    ui: &PrismStudio,
    runtime: &NativeExportRuntime,
    window: &TestWindow,
) -> TestResult {
    ui.set_search("".into());
    runtime.filter_cards(ui);
    let all = names(ui);
    let card = ui.get_media_cards().row_data(0).ok_or("no media")?;
    let path = card.source_path.to_string();

    // Before analysis, Find Similar asks for it.
    runtime.select_media(ui, card.index);
    assert!(runtime.handle("media.find_similar", ui).is_err());

    analyse(ui, runtime)?;
    let found = runtime.insight(&path).ok_or("the media was not analysed")?;
    assert!(!found.signature.is_empty(), "{}", ui.get_feedback());
    assert!(
        ui.get_feedback().starts_with("Analysed"),
        "{}",
        ui.get_feedback()
    );
    // Analysing again finds nothing new.
    runtime.handle("media.analyse", ui)?;
    assert!(runtime.insights.borrow().job.is_none());
    assert_eq!(ui.get_feedback().as_str(), "All media is analysed");

    // Search finds media by how it looks or sounds.
    let tag = *found.tags().first().ok_or("no tags")?;
    ui.set_search(tag.into());
    runtime.filter_cards(ui);
    assert!(
        names(ui).contains(&card.name.to_string()),
        "{tag}: {:?}",
        names(ui)
    );
    ui.set_search("zzqx-no-such-thing".into());
    runtime.filter_cards(ui);
    assert!(names(ui).is_empty());
    ui.set_search("".into());

    // The Metadata panel lists the tags.
    runtime.select_media(ui, card.index);
    runtime.show_metadata(ui, &path);
    assert!(
        ui.get_metadata_rows()
            .iter()
            .any(|row| row.heading && row.label.as_str() == "Media intelligence")
    );

    // Find Similar lists the selected media first, then Show All.
    runtime.handle("media.find_similar", ui)?;
    assert_eq!(names(ui).first(), Some(&card.name.to_string()));
    let tab = ui.get_browser_tab();
    ui.set_browser_tab("Media".into());
    draw(window, "MEDIA_SIMILAR");
    ui.set_browser_tab(tab);
    runtime.handle("media.clear_similar", ui)?;
    assert_eq!(names(ui), all);
    Ok(())
}
