//! The Properties panel's text tools in the running workspace: a title's
//! text style applies with the title as one undoable step, the Layers list
//! shows the title at the playhead, Replace All works from Properties, and
//! Spelling flags an unknown word until it is added to the dictionary.

use crate::native_ui::active_sequence::ActiveSequence as _;
use crate::native_ui::egui_ui::test_window::TestWindow;
use crate::native_ui::text_tools::Speller;
use crate::native_ui::{
    NativeExportRuntime, PrismStudio, apply_project_summary, bind_editor_callbacks,
    insert_video_into_project,
};
use prism_project::{Project, TitleShadow, TitleStyle};
use prism_timeline::RationalTime;
use std::rc::Rc;

type TestResult<T = ()> = Result<T, Box<dyn std::error::Error>>;

fn first_title(runtime: &NativeExportRuntime) -> TestResult<(String, TitleStyle)> {
    let project = runtime.project.borrow();
    let project = project.as_ref().ok_or("no project")?;
    let title = project
        .active_sequence()
        .and_then(|sequence| sequence.titles.first())
        .ok_or("no title")?;
    Ok((title.text.clone(), project.title_style(title.id)))
}

fn misspelt(runtime: &NativeExportRuntime) -> Vec<String> {
    runtime
        .misspellings()
        .unwrap_or_default()
        .into_iter()
        .map(|misspelling| misspelling.word)
        .collect()
}

#[test]
fn titles_are_styled_layered_replaced_and_spell_checked() -> TestResult {
    let ui = PrismStudio::new()?;
    let fixture = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures/media/av-ntsc-48k.mp4");
    let mut project = Project::new("Text tools");
    insert_video_into_project(&mut project, &fixture, RationalTime::new(2, 1)?)?;
    let path = std::env::temp_dir().join(format!(
        "prism-text-tools-{}-{}.prism",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)?
            .as_nanos()
    ));
    prism_persistence::save_atomic(&project, &path)?;
    apply_project_summary(&ui, &project, &path);
    let runtime = Rc::new(NativeExportRuntime::new(Some(project), Some(path.clone())));
    bind_editor_callbacks(&ui, &runtime);
    let window = TestWindow::new(&ui, &runtime)?;
    // Tall enough that the Title tab shows its text tools without scrolling.
    window.set_size(1440, 1800);
    ui.set_monitor_height(1550.0);
    ui.set_active_workspace("EDIT".into());
    runtime.use_speller(Speller::from_words(["hello", "world", "title"]));

    runtime.seek_time(&ui, RationalTime::ZERO);
    runtime.add_title(&ui)?;
    let layers = runtime.title_layers();
    assert_eq!(layers.len(), 1);
    assert!(layers[0].live, "the new title is at the playhead");

    // Text and style apply together, as one step.
    let depth = runtime.undo.borrow().len();
    ui.set_title_text("Helo wrld".into());
    let style = TitleStyle {
        italic: true,
        tracking: 0.1,
        shadow: Some(TitleShadow {
            color: prism_project::RgbaColor {
                red: 0.0,
                green: 0.0,
                blue: 0.0,
                alpha: 0.75,
            },
            distance: 6.0,
            angle: 45.0,
            softness: 4.0,
        }),
        ..TitleStyle::DEFAULT
    };
    ui.set_title_style_draft(style);
    ui.set_title_shadow_color("#7F3FFFFF".into());
    ui.invoke_command_invoked("timeline.apply_title".into());
    assert_eq!(
        runtime.undo.borrow().len(),
        depth + 1,
        "{}",
        ui.get_feedback()
    );
    let (text, applied) = first_title(&runtime)?;
    assert_eq!(text, "Helo wrld");
    assert!(applied.italic && applied.tracking > 0.09);
    let shadow = applied.shadow.ok_or("no shadow")?;
    assert!(shadow.color.blue > 0.99 && shadow.color.red < 0.6);
    // Choosing the title again shows its style.
    ui.set_title_style_draft(TitleStyle::DEFAULT);
    ui.invoke_command_invoked("timeline.select_title".into());
    assert_eq!(ui.title_style_draft(), applied);

    // An out-of-range style is refused.
    ui.set_title_style_draft(TitleStyle {
        leading: 9.0,
        ..applied
    });
    ui.invoke_command_invoked("timeline.apply_title".into());
    assert_eq!(runtime.undo.borrow().len(), depth + 1);
    ui.invoke_command_invoked("timeline.select_title".into());

    window.draw("TITLE_TEXT_TOOLS")?;
    let probe = window.probe();
    assert!(probe.find_text.is_some(), "Find and Replace is drawn");
    assert_eq!(misspelt(&runtime), ["Helo", "wrld"]);

    // Adding a word to the dictionary stops it being flagged.
    let add = probe.add_word.ok_or("no Add to Dictionary")?.center();
    window.click(add)?;
    assert_eq!(misspelt(&runtime), ["wrld"], "{}", ui.get_feedback());

    // Replace All from Properties, without matching case.
    ui.set_text_query("WRLD".into());
    ui.set_text_replace("world".into());
    ui.set_text_match_case(false);
    window.draw("TITLE_TEXT_TOOLS")?;
    let replace = window.probe().replace_all.ok_or("no Replace All")?.center();
    window.click(replace)?;
    assert_eq!(
        first_title(&runtime)?.0,
        "Helo world",
        "{}",
        ui.get_feedback()
    );
    assert_eq!(runtime.undo.borrow().len(), depth + 2);
    assert!(misspelt(&runtime).is_empty());
    runtime.apply_history(&ui, false)?;
    assert_eq!(first_title(&runtime)?.0, "Helo wrld");
    let _ = std::fs::remove_file(&path);
    Ok(())
}
