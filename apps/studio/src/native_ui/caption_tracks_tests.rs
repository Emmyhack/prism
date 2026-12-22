//! Caption tracks in Studio (`docs/QUESTIONS.md`, "Caption tracks"). Runs
//! inside the offscreen workspace test after the single-word caption checks.

use super::egui_ui::test_window::TestWindow;
use super::familiarity_tests::draw;
use super::toolkit::Model as _;
use super::{NativeExportRuntime, PrismStudio};
use egui::{Key, Modifiers};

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

fn names(ui: &PrismStudio) -> (Vec<String>, usize) {
    ui.caption_tracks()
}

fn open_menu(window: &TestWindow, name: &str) -> TestResult {
    let button = window
        .probe()
        .caption_track
        .ok_or("missing caption track button")?;
    window.click(button.center())?;
    draw(window, name);
    Ok(())
}

fn action(window: &TestWindow, name: &str) -> TestResult<egui::Pos2> {
    window
        .probe()
        .caption_track_actions
        .iter()
        .find(|(action, _)| *action == name)
        .map(|(_, rect)| rect.center())
        .ok_or_else(|| format!("missing caption track action {name}").into())
}

pub(super) fn exercise(
    ui: &PrismStudio,
    runtime: &NativeExportRuntime,
    window: &TestWindow,
) -> TestResult {
    let before = texts(runtime);
    let depth = runtime.undo.borrow().len();
    assert_eq!(names(ui), (vec!["Captions".to_owned()], 0));

    // New Track adds an empty track and makes it active.
    draw(window, "CAPTION_TRACKS");
    open_menu(window, "CAPTION_TRACKS_OPEN")?;
    assert_eq!(window.probe().caption_track_items.len(), 1);
    window.click(action(window, "new")?)?;
    draw(window, "CAPTION_TRACKS_NEW");
    assert_eq!(
        names(ui),
        (vec!["Captions".to_owned(), "Track 2".to_owned()], 1),
        "{}",
        ui.get_feedback()
    );
    assert!(texts(runtime).is_empty());
    assert_eq!(ui.get_captions().row_count(), 0);

    // Rename it by typing in the menu's name field.
    open_menu(window, "CAPTION_TRACKS_RENAME")?;
    window.click(action(window, "name")?)?;
    window.key(Key::A, Modifiers::COMMAND)?;
    window.type_text("Español")?;
    window.key(Key::Enter, Modifiers::NONE)?;
    draw(window, "CAPTION_TRACKS_RENAMED");
    assert_eq!(
        names(ui).0,
        ["Captions", "Español"],
        "{}",
        ui.get_feedback()
    );

    // Captions added now go to Español; choosing Captions shows the first
    // track's again.
    ui.invoke_command_invoked("caption.add".into());
    assert_eq!(texts(runtime).len(), 1, "{}", ui.get_feedback());
    open_menu(window, "CAPTION_TRACKS_CHOOSE")?;
    let first = window
        .probe()
        .caption_track_items
        .first()
        .copied()
        .ok_or("missing first track item")?;
    window.click(first.center())?;
    draw(window, "CAPTION_TRACKS_FIRST");
    assert_eq!(names(ui).1, 0);
    assert_eq!(texts(runtime), before);

    // Also show Español with it: Program and burn-in draw both tracks.
    open_menu(window, "CAPTION_TRACKS_WITH")?;
    let with = window.probe().caption_track_with;
    assert_eq!(with.len(), 2, "No Second Track and Español");
    window.click(with[1].center())?;
    draw(window, "CAPTION_TRACKS_BOTH");
    assert_eq!(
        ui.caption_track_shown_with(),
        Some(1),
        "{}",
        ui.get_feedback()
    );
    let overlays = {
        let project = runtime.project.borrow();
        let project = project.as_ref().ok_or("no project")?;
        let id = *project.sequences.keys().next().ok_or("no sequence")?;
        prism_export::caption_overlays(project, id, 1080, prism_export::CaptionStyle::STANDARD)
    };
    assert_eq!(overlays.len(), before.len() + 1);

    // A taken name is refused.
    ui.invoke_command_invoked("caption.track_rename español".into());
    assert!(
        ui.get_feedback().contains("name of its own"),
        "{}",
        ui.get_feedback()
    );

    // Delete Track removes the active track; Español is left.
    open_menu(window, "CAPTION_TRACKS_DELETE")?;
    window.click(action(window, "delete")?)?;
    draw(window, "CAPTION_TRACKS_DELETED");
    assert_eq!(names(ui), (vec!["Español".to_owned()], 0));
    assert_eq!(texts(runtime).len(), 1);

    // Undo brings every step back.
    ui.invoke_command_invoked("edit.undo".into());
    assert_eq!(names(ui).0, ["Captions", "Español"]);
    assert_eq!(texts(runtime), before);
    while runtime.undo.borrow().len() > depth {
        ui.invoke_command_invoked("edit.undo".into());
    }
    assert_eq!(names(ui), (vec!["Captions".to_owned()], 0));
    assert_eq!(texts(runtime), before);
    languages(ui, runtime, window)
}

/// The track menu's Language list sets the active track's language
/// (`docs/QUESTIONS.md`, "Caption track languages").
fn languages(ui: &PrismStudio, runtime: &NativeExportRuntime, window: &TestWindow) -> TestResult {
    let language = || {
        let project = runtime.project.borrow();
        let project = project.as_ref()?;
        let id = *project.sequences.keys().next()?;
        project.caption_tracks(id).tracks[0].language.clone()
    };
    assert_eq!(language(), None);
    open_menu(window, "CAPTION_TRACKS_LANGUAGE")?;
    let button = window
        .probe()
        .caption_track_language
        .ok_or("missing language button")?;
    window.click(button.center())?;
    draw(window, "CAPTION_TRACKS_LANGUAGES");
    let items = window.probe().caption_track_languages;
    assert_eq!(items.len(), 13, "None and twelve languages");
    window.click(items[2].center())?;
    draw(window, "CAPTION_TRACKS_SPANISH");
    assert_eq!(language().as_deref(), Some("spa"), "{}", ui.get_feedback());
    assert_eq!(ui.caption_track_language().as_deref(), Some("spa"));
    assert!(
        ui.get_feedback().contains("Spanish"),
        "{}",
        ui.get_feedback()
    );

    // Any listed code can be typed: the field names it and Set applies it
    // (`docs/QUESTIONS.md`, "Caption language codes").
    open_menu(window, "CAPTION_TRACKS_LANGUAGE")?;
    window.click(button.center())?;
    draw(window, "CAPTION_TRACKS_LANGUAGES_AGAIN");
    let probe = window.probe();
    let (field, set) = (
        probe.caption_language_code.ok_or("missing code field")?,
        probe.caption_language_set.ok_or("missing Set button")?,
    );
    window.click(field.center())?;
    window.type_text("YOR")?;
    draw(window, "CAPTION_TRACKS_YORUBA_TYPED");
    window.click(set.center())?;
    draw(window, "CAPTION_TRACKS_YORUBA");
    assert_eq!(language().as_deref(), Some("yor"), "{}", ui.get_feedback());
    assert!(
        ui.get_feedback().contains("Yoruba"),
        "{}",
        ui.get_feedback()
    );
    ui.invoke_command_invoked("edit.undo".into());
    assert_eq!(language().as_deref(), Some("spa"));
    ui.invoke_command_invoked("caption.track_language xyz".into());
    assert_eq!(
        language().as_deref(),
        Some("spa"),
        "an unlisted code is refused"
    );
    assert!(
        ui.get_feedback().contains("ISO 639-2"),
        "{}",
        ui.get_feedback()
    );

    ui.invoke_command_invoked("caption.track_language Spanish".into());
    assert!(
        ui.get_feedback().contains("ISO 639-2"),
        "{}",
        ui.get_feedback()
    );
    ui.invoke_command_invoked("edit.undo".into());
    assert_eq!(language(), None);
    assert_eq!(ui.caption_track_language(), None);
    styles(ui, runtime, window)
}

/// The Style popup styles one track on its own (`docs/QUESTIONS.md`,
/// "Caption track styles").
fn styles(ui: &PrismStudio, runtime: &NativeExportRuntime, window: &TestWindow) -> TestResult {
    let styles = || {
        let project = runtime.project.borrow();
        let project = project.as_ref()?;
        let id = *project.sequences.keys().next()?;
        Some((
            project.caption_style(id),
            project.caption_track_style(id, project.caption_track_names(id).1),
        ))
    };
    let depth = runtime.undo.borrow().len();
    ui.invoke_command_invoked("caption.track_add".into());
    draw(window, "CAPTION_TRACK_STYLE");
    let button = window
        .probe()
        .caption_style
        .ok_or("missing caption Style button")?;
    window.click(button.center())?;
    draw(window, "CAPTION_TRACK_STYLE_OPEN");
    let scope = window.probe().caption_style_scope;
    assert_eq!(scope.len(), 2, "All Tracks and Track 2 Only");
    window.click(scope[1].center())?;
    draw(window, "CAPTION_TRACK_STYLE_OWN");
    let (sequence, own) = styles().ok_or("no project")?;
    assert!(own.is_some(), "{}", ui.get_feedback());
    let broadcast = window
        .probe()
        .caption_presets
        .iter()
        .find(|(name, _)| *name == "Broadcast")
        .map(|(_, rect)| rect.center())
        .ok_or("missing Broadcast preset")?;
    window.click(broadcast)?;
    draw(window, "CAPTION_TRACK_STYLE_BROADCAST");
    assert_eq!(
        styles(),
        Some((sequence, Some(prism_project::CaptionStyle::PRESETS[1].1))),
        "only the track changes: {}",
        ui.get_feedback()
    );
    window.click(window.probe().caption_style_scope[0].center())?;
    draw(window, "CAPTION_TRACK_STYLE_ALL");
    assert_eq!(styles(), Some((sequence, None)));
    window.key(Key::Escape, Modifiers::NONE)?;
    draw(window, "CAPTION_TRACK_STYLE_DONE");
    while runtime.undo.borrow().len() > depth {
        ui.invoke_command_invoked("edit.undo".into());
    }
    assert_eq!(names(ui).0, ["Captions"]);
    super::caption_lane_tests::exercise(ui, runtime, window)
}
