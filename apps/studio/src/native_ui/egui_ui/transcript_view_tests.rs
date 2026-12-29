//! The Transcript view: clicking and Shift+clicking words selects them and
//! seeks, and the footer runs the transcript commands.

use super::offscreen::{Offscreen, snapshot};
use super::tests::{MENU, TestResult, click, recorded_commands, settle, studio};
use crate::native_ui::TranscriptWordItem;
use crate::native_ui::toolkit;

#[test]
fn transcript_words_select_and_cut() -> TestResult {
    let studio = studio()?;
    let commands = recorded_commands(&studio.ui);
    let seeks = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    let sink = std::rc::Rc::clone(&seeks);
    studio
        .ui
        .on_seek(move |ratio| sink.borrow_mut().push(ratio));
    studio.ui.set_active_workspace("EDIT".into());
    studio.ui.set_has_project(true);
    studio.ui.set_browser_tab("Text".into());
    studio.ui.set_text_view(1);
    let word = |text: &str, ratio: f32, caption| TranscriptWordItem {
        text: text.into(),
        ratio,
        end_ratio: ratio + 0.05,
        filler: text == "um",
        estimated: false,
        caption,
        speaker: "".into(),
    };
    studio.ui.set_transcript_words(toolkit::list(vec![
        word("So", 0.0, 0),
        word("um", 0.1, 0),
        word("we", 0.2, 0),
        word("start", 0.3, 0),
        word("Next", 0.6, 1),
        word("part", 0.7, 1),
    ]));
    studio.ui.set_text_query("part".into());
    let mut screen = Offscreen::new(1440, 900, 2.0)?;
    settle(&mut screen, &studio, 3)?;
    let at = |index: usize| -> TestResult<(f32, f32)> {
        let rect = *studio
            .probe
            .borrow()
            .transcript_words
            .get(index)
            .ok_or("word not drawn")?;
        Ok((rect.center().x, rect.center().y - MENU))
    };
    // The second caption starts a new paragraph.
    let (_, first_line) = at(0)?;
    let (_, second_line) = at(4)?;
    assert!(second_line > first_line, "one paragraph per caption");
    let (x, y) = at(1)?;
    click(&mut screen, &studio, x, y)?;
    assert_eq!(
        (
            studio.ui.get_transcript_from(),
            studio.ui.get_transcript_to()
        ),
        (1, 1)
    );
    assert_eq!(seeks.borrow().as_slice(), [0.1]);
    let (x, y) = at(3)?;
    shift_click(&mut screen, &studio, x, y)?;
    assert_eq!(
        (
            studio.ui.get_transcript_from(),
            studio.ui.get_transcript_to()
        ),
        (1, 3)
    );
    assert_eq!(seeks.borrow().len(), 1, "Shift+click does not seek");
    let image = settle(&mut screen, &studio, 2)?;
    snapshot(&image, "TRANSCRIPT");
    for command in ["transcript.delete", "transcript.pauses"] {
        let button = studio
            .probe
            .borrow()
            .transcript_buttons
            .iter()
            .rev()
            .find(|(name, _)| *name == command)
            .map(|(_, rect)| *rect)
            .ok_or("missing button")?;
        click(
            &mut screen,
            &studio,
            button.center().x,
            button.center().y - MENU,
        )?;
    }
    assert_eq!(
        commands.borrow().as_slice(),
        ["transcript.delete", "transcript.pauses"]
    );
    Ok(())
}

/// A left click with Shift held.
fn shift_click(screen: &mut Offscreen, studio: &super::Studio, x: f32, y: f32) -> TestResult {
    let pos = egui::pos2(x, y + MENU);
    let button = |pressed| egui::Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: egui::Modifiers::SHIFT,
    };
    for events in [
        vec![egui::Event::PointerMoved(pos)],
        vec![button(true)],
        vec![button(false)],
    ] {
        // Offscreen takes the modifiers from the button events.
        screen.frame(events, |ui| studio.draw(ui))?;
    }
    Ok(())
}
