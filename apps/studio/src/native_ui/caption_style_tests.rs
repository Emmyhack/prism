//! Caption styles in Studio (`docs/QUESTIONS.md`, "Caption styles"). Runs
//! inside the offscreen workspace test after the Captions panel checks.

use super::egui_ui::test_window::TestWindow;
use super::familiarity_tests::draw;
use super::{NativeExportRuntime, PrismStudio, program_preview_target};
use prism_project::{CaptionPlacement, CaptionStyle, FontFamily};
use prism_timeline::RationalTime;

type TestResult<T = ()> = Result<T, Box<dyn std::error::Error>>;

fn saved_style(runtime: &NativeExportRuntime) -> Option<CaptionStyle> {
    let project = runtime.project.borrow();
    let project = project.as_ref()?;
    project.caption_style(*project.sequences.keys().next()?)
}

/// A font button sets the family as one more step after the Social preset;
/// picking a preset afterwards keeps it.
fn font_buttons_set_the_family(
    ui: &PrismStudio,
    runtime: &NativeExportRuntime,
    window: &TestWindow,
    depth: usize,
) -> TestResult {
    let merriweather = window
        .probe()
        .caption_fonts
        .iter()
        .find(|(family, _)| *family == FontFamily::Merriweather)
        .map(|(_, rect)| rect.center())
        .ok_or("missing Merriweather button")?;
    window.click(merriweather)?;
    draw(window, "CAPTION_FONT_CHOSEN");
    let merriweather = CaptionStyle {
        font: FontFamily::Merriweather,
        ..CaptionStyle::PRESETS[3].1
    };
    assert_eq!(
        saved_style(runtime),
        Some(merriweather),
        "{}",
        ui.get_feedback()
    );
    assert_eq!(runtime.undo.borrow().len(), depth + 2);
    let outline = window
        .probe()
        .caption_presets
        .iter()
        .find(|(name, _)| *name == "Outline")
        .map(|(_, rect)| rect.center())
        .ok_or("missing Outline preset")?;
    window.click(outline)?;
    draw(window, "CAPTION_STYLE_OUTLINE");
    assert_eq!(
        saved_style(runtime).map(|style| style.font),
        Some(FontFamily::Merriweather)
    );
    ui.invoke_command_invoked("edit.undo".into());
    assert_eq!(saved_style(runtime), Some(merriweather));
    Ok(())
}

pub(super) fn exercise(
    ui: &PrismStudio,
    runtime: &NativeExportRuntime,
    window: &TestWindow,
) -> TestResult {
    assert_eq!(saved_style(runtime), None, "a new sequence has no style");

    // Older menu commands now set the sequence's style, one undo each.
    let depth = runtime.undo.borrow().len();
    ui.invoke_command_invoked("caption.size_large".into());
    ui.invoke_command_invoked("caption.place_top".into());
    let style = saved_style(runtime).ok_or_else(|| ui.get_feedback().to_string())?;
    assert!(
        (style.size - 0.07).abs() < f32::EPSILON,
        "{}",
        ui.get_feedback()
    );
    assert_eq!(style.placement, CaptionPlacement::Top);
    assert_eq!(runtime.undo.borrow().len(), depth + 2);
    ui.invoke_command_invoked("edit.undo".into());
    ui.invoke_command_invoked("edit.undo".into());
    assert_eq!(saved_style(runtime), None);

    // The Style popup's Social preset is one undoable step.
    draw(window, "CAPTION_STYLE");
    let button = window
        .probe()
        .caption_style
        .ok_or("missing caption Style button")?;
    window.click(button.center())?;
    draw(window, "CAPTION_STYLE_OPEN");
    let social = window
        .probe()
        .caption_presets
        .iter()
        .find(|(name, _)| *name == "Social")
        .map(|(_, rect)| rect.center())
        .ok_or("missing Social preset")?;
    window.click(social)?;
    draw(window, "CAPTION_STYLE_SOCIAL");
    assert_eq!(
        saved_style(runtime),
        Some(CaptionStyle::PRESETS[3].1),
        "{}",
        ui.get_feedback()
    );
    assert_eq!(runtime.undo.borrow().len(), depth + 1);

    font_buttons_set_the_family(ui, runtime, window, depth)?;

    // Program draws captions in the sequence's style, whatever the
    // fallback style passed in.
    {
        let project = runtime.project.borrow();
        let project = project.as_ref().ok_or("no project")?;
        let sequence = project.sequences.values().next().ok_or("no sequence")?;
        let caption = project
            .captions(sequence.id)
            .first()
            .cloned()
            .ok_or("no caption")?;
        let target = program_preview_target(
            project,
            sequence,
            RationalTime::new(1, 4)?,
            super::playback_resolution::PlaybackResolution::Full,
            Some(CaptionStyle::STANDARD),
            |asset| std::path::PathBuf::from(&asset.source_path),
        )
        .ok_or("no Program target")?;
        let (title, style) = target
            .titles
            .iter()
            .find(|(title, _)| title.text == caption.text)
            .ok_or("caption not drawn")?;
        assert!(style.all_caps && title.stroke.is_some() && title.background.is_none());
        assert_eq!(title.font_family, "Merriweather");
        assert!(style.offset[1] < 0.0, "Middle lifts the caption");
    }

    // Use Standard clears the sequence's style again.
    ui.invoke_command_invoked("caption.reset_style".into());
    assert_eq!(saved_style(runtime), None);
    window.key(egui::Key::Escape, egui::Modifiers::NONE)?;
    draw(window, "CAPTION_STYLE_DONE");
    super::caption_words_tests::exercise(ui, runtime, window)
}
