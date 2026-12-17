//! Single-word captions in Studio (`docs/QUESTIONS.md`, "Single-word
//! captions"). Runs inside the offscreen workspace test after the caption
//! style checks.

use super::egui_ui::test_window::TestWindow;
use super::familiarity_tests::draw;
use super::toolkit::Model as _;
use super::{NativeExportRuntime, PrismStudio};

type TestResult<T = ()> = Result<T, Box<dyn std::error::Error>>;

fn texts(runtime: &NativeExportRuntime) -> Vec<String> {
    let project = runtime.project.borrow();
    let Some(project) = project.as_ref() else {
        return Vec::new();
    };
    project
        .sequences
        .keys()
        .next()
        .map(|id| {
            project
                .captions(*id)
                .iter()
                .map(|caption| caption.text.clone())
                .collect()
        })
        .unwrap_or_default()
}

pub(super) fn exercise(
    ui: &PrismStudio,
    runtime: &NativeExportRuntime,
    window: &TestWindow,
) -> TestResult {
    let before = texts(runtime);
    assert_eq!(before, ["Hello there\nSecond line"]);
    let depth = runtime.undo.borrow().len();
    draw(window, "CAPTION_WORDS");
    let button = window
        .probe()
        .caption_words
        .ok_or("missing caption Words button")?;
    window.click(button.center())?;
    draw(window, "CAPTION_WORDS_OPEN");
    let one = window
        .probe()
        .caption_word_items
        .first()
        .copied()
        .ok_or("missing One Word Each")?;
    window.click(one.center())?;
    draw(window, "CAPTION_WORDS_ONE");
    assert_eq!(
        texts(runtime),
        ["Hello", "there", "Second", "line"],
        "{}",
        ui.get_feedback()
    );
    assert_eq!(runtime.undo.borrow().len(), depth + 1);
    assert_eq!(ui.get_captions().row_count(), 4);
    assert!(
        ui.get_feedback().contains("4 captions"),
        "{}",
        ui.get_feedback()
    );

    ui.invoke_command_invoked("caption.words_2".into());
    assert_eq!(texts(runtime), ["Hello there", "Second line"]);
    ui.invoke_command_invoked("caption.words_9".into());
    assert!(
        ui.get_feedback().contains("one, two or three"),
        "{}",
        ui.get_feedback()
    );

    ui.invoke_command_invoked("edit.undo".into());
    ui.invoke_command_invoked("edit.undo".into());
    assert_eq!(texts(runtime), before);
    assert_eq!(runtime.undo.borrow().len(), depth);
    super::caption_tracks_tests::exercise(ui, runtime, window)
}
