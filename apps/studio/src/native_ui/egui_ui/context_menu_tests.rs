//! Right-click menu commands in the command palette (`docs/QUESTIONS.md`,
//! "Right-click commands in the command palette (#690)").

use super::offscreen::Offscreen;
use super::tests::{TestResult, key, recorded_commands, settle, studio};
use crate::native_ui::toolkit;

fn search(screen: &mut Offscreen, studio: &super::Studio, text: &str) -> TestResult {
    // A frame with it closed, so opening focuses the search field again.
    studio.ui.set_palette_open(false);
    settle(screen, studio, 1)?;
    studio.open_palette();
    settle(screen, studio, 1)?;
    screen.frame(vec![egui::Event::Text(text.into())], |ui| studio.draw(ui))?;
    settle(screen, studio, 1)?;
    Ok(())
}

#[test]
fn the_palette_runs_right_click_commands_on_the_selection() -> TestResult {
    let studio = studio()?;
    let commands = recorded_commands(&studio.ui);
    let mut screen = Offscreen::new(1440, 900, 2.0)?;
    screen.enable_accessibility();
    studio
        .ui
        .set_media_cards(toolkit::list(vec![crate::native_ui::MediaCard {
            index: 0,
            name: "interview.mp4".into(),
            ..Default::default()
        }]));

    // With no Project item selected, Generate Proxy is listed but runs
    // nothing.
    studio.ui.set_selected_media_index(-1);
    search(&mut screen, &studio, "generate proxy")?;
    assert!(screen.accessible_centre("Generate Proxy").is_some());
    screen.frame(vec![key(egui::Key::Enter)], |ui| studio.draw(ui))?;
    assert!(commands.borrow().is_empty(), "{:?}", commands.borrow());

    // Selected, it runs on the selection, as its right-click menu does, and
    // its path finds it.
    studio.ui.set_selected_media_index(0);
    search(&mut screen, &studio, "project item proxy")?;
    assert!(screen.accessible_centre("Generate Proxy").is_some());
    screen.frame(vec![key(egui::Key::Enter)], |ui| studio.draw(ui))?;
    assert_eq!(commands.borrow().as_slice(), ["media.generate_proxy"]);
    assert!(!studio.ui.get_palette_open());

    // A clip's sync items appear only while it is out of sync, as in its
    // menu.
    commands.borrow_mut().clear();
    let clip = |out_of_sync: &str| {
        toolkit::list(vec![crate::native_ui::TimelineClipItem {
            name: "interview.mp4".into(),
            out_of_sync: out_of_sync.into(),
            ..Default::default()
        }])
    };
    studio.ui.set_timeline_clips(clip(""));
    studio.ui.set_selected_clip_index(0);
    search(&mut screen, &studio, "into sync")?;
    assert!(screen.accessible_centre("Move into Sync").is_none());
    studio.ui.set_timeline_clips(clip("+2"));
    search(&mut screen, &studio, "move into sync")?;
    assert!(screen.accessible_centre("Move into Sync").is_some());
    screen.frame(vec![key(egui::Key::Enter)], |ui| studio.draw(ui))?;
    assert_eq!(commands.borrow().as_slice(), ["clip.move_into_sync"]);

    // A command the menu bar has is not listed again: Reveal in Project is
    // in Clip.
    search(&mut screen, &studio, "reveal in project")?;
    assert_eq!(screen.accessible_count("Reveal in Project"), 1);
    Ok(())
}
