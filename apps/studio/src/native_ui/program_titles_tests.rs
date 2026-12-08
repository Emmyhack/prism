//! Edit Title in Program: a draft previews while typing, Escape discards
//! it and Apply saves one undoable text edit.

use prism_timeline::RationalTime;

pub(super) fn exercise(
    ui: &super::PrismStudio,
    runtime: &super::NativeExportRuntime,
    window: &super::egui_ui::test_window::TestWindow,
) -> Result<(), Box<dyn std::error::Error>> {
    let before = runtime.playhead.get();
    runtime.seek_time(ui, RationalTime::new(1, 2)?);
    let edit_text = |text: &str| -> Result<(), Box<dyn std::error::Error>> {
        window.draw("PROGRAM_TITLE")?;
        window.click(
            window
                .probe()
                .program_title_edit
                .ok_or("Missing Edit Title button")?
                .center(),
        )?;
        window.key(egui::Key::A, egui::Modifiers::COMMAND)?;
        window.type_text(text)?;
        assert_eq!(
            runtime
                .program_title_draft
                .borrow()
                .as_ref()
                .map(|draft| draft.text.as_str()),
            Some(text),
        );
        assert_eq!(ui.get_title_text(), "Edited in Studio");
        Ok(())
    };
    let depth = runtime.undo.borrow().len();
    edit_text("Discarded draft")?;
    window.key(egui::Key::Escape, egui::Modifiers::NONE)?;
    assert!(runtime.program_title_draft.borrow().is_none());
    assert_eq!(runtime.undo.borrow().len(), depth);
    edit_text("Program edit")?;
    window.click(
        window
            .probe()
            .program_title_apply
            .ok_or("Missing Apply button")?
            .center(),
    )?;
    assert_eq!(ui.get_title_text(), "Program edit");
    assert_eq!(runtime.undo.borrow().len(), depth + 1);
    runtime.apply_history(ui, false)?;
    assert_eq!(ui.get_title_text(), "Edited in Studio");
    runtime.seek_time(ui, before);
    Ok(())
}
