//! The Text panel through the runtime: selecting a line moves the playhead
//! and selects the title or caption, editing a line changes it, and Replace
//! All changes every title and caption in one undoable step. Runs inside
//! the offscreen workspace test.

use super::toolkit::Model;
use super::{NativeExportRuntime, PrismStudio};

type TestResult<T = ()> = Result<T, Box<dyn std::error::Error>>;

fn texts(ui: &PrismStudio) -> Vec<(String, String)> {
    ui.get_text_items()
        .iter()
        .map(|item| (item.kind.to_string(), item.text.to_string()))
        .collect()
}

pub(super) fn exercise(ui: &PrismStudio, runtime: &NativeExportRuntime) -> TestResult {
    let depth = runtime.undo.borrow().len();
    runtime.seek_time(ui, prism_timeline::RationalTime::ZERO);
    runtime.add_title(ui)?;
    runtime.seek_time(ui, prism_timeline::RationalTime::new(1, 2)?);
    ui.invoke_command_invoked("caption.add".into());
    let lines = texts(ui);
    assert_eq!(lines.len(), 2, "{lines:?} {}", ui.get_feedback());
    assert_eq!(lines[0].0, "Title");
    assert_eq!(lines[1].0, "Caption");

    // Selecting the caption moves the playhead to it and selects it.
    runtime.seek_time(ui, prism_timeline::RationalTime::ZERO);
    ui.set_selected_text(1);
    ui.invoke_command_invoked("text.select".into());
    assert_eq!(
        runtime.playhead.get(),
        prism_timeline::RationalTime::new(1, 2)?
    );
    assert_eq!(ui.get_selected_caption(), 0);
    let expected_out = {
        let project = runtime.project.borrow();
        let project = project.as_ref().ok_or("missing project")?;
        let sequence = project
            .sequences
            .values()
            .next()
            .ok_or("missing sequence")?;
        project.captions(sequence.id)[0]
            .end()?
            .min(sequence.duration()?)
    };
    let old_marks = (runtime.sequence_in.get(), runtime.sequence_out.get());
    let before = runtime.undo.borrow().len();
    runtime.text_command("text.mark_range", ui)?;
    assert_eq!(
        runtime.sequence_in.get(),
        Some(prism_timeline::RationalTime::new(1, 2)?)
    );
    assert_eq!(runtime.sequence_out.get(), Some(expected_out));
    assert_eq!(runtime.undo.borrow().len(), before);
    runtime.sequence_in.set(old_marks.0);
    runtime.sequence_out.set(old_marks.1);
    runtime.show_sequence_marks(ui);

    // Edit it.
    ui.set_text_edit("Welcome to\nthe show".into());
    ui.invoke_command_invoked("text.apply".into());
    assert_eq!(
        texts(ui)[1].1,
        "Welcome to\nthe show",
        "{}",
        ui.get_feedback()
    );

    // Replace a word in the title and the caption at once; one undo restores both.
    let title = texts(ui)[0].1.clone();
    let word = title
        .split_whitespace()
        .next()
        .ok_or("title has no words")?
        .to_owned();
    ui.set_text_edit("".into());
    ui.set_text_query(word.as_str().into());
    ui.set_text_replace("Hello".into());
    let before = runtime.undo.borrow().len();
    ui.invoke_command_invoked("text.replace_all".into());
    assert_eq!(
        runtime.undo.borrow().len(),
        before + 1,
        "{}",
        ui.get_feedback()
    );
    assert!(texts(ui)[0].1.starts_with("Hello"), "{:?}", texts(ui));
    runtime.apply_history(ui, false)?;
    assert_eq!(texts(ui)[0].1, title, "undo");

    // Empty text is refused.
    ui.set_selected_text(0);
    ui.set_text_edit("  ".into());
    ui.invoke_command_invoked("text.apply".into());
    assert_eq!(texts(ui)[0].1, title);

    while runtime.undo.borrow().len() > depth {
        runtime.apply_history(ui, false)?;
    }
    runtime.redo.borrow_mut().clear();
    ui.set_selected_text(-1);
    ui.set_text_query("".into());
    ui.set_text_replace("".into());
    Ok(())
}
