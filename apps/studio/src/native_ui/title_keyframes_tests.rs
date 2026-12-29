//! Title keyframes from the Properties panel (`docs/QUESTIONS.md`, "Title
//! keyframes (#714)"): Key on the Scale row keys the title at the
//! playhead, a changed value keys it again later, Apply Title saves both as
//! one undoable step written to the project file, and the renderer draws
//! the title larger as the keyframes say.

use crate::native_ui::egui_ui::test_window::TestWindow;
use crate::native_ui::{
    NativeExportRuntime, PrismStudio, apply_project_summary, bind_editor_callbacks,
    insert_video_into_project,
};
use prism_project::{Project, TitleProperty};
use prism_timeline::RationalTime;
use std::rc::Rc;

type TestResult<T = ()> = Result<T, Box<dyn std::error::Error>>;

/// How much of a 160 × 90 frame the title covers at `time`.
fn coverage(
    title: &prism_project::Title,
    style: &prism_project::TitleStyle,
    time: RationalTime,
) -> TestResult<usize> {
    let mut rgba = vec![0_u8; 160 * 90 * 4];
    prism_render::render_styled_titles_rgba8(&mut rgba, 160, 90, &[(title, style.clone())], time)?;
    Ok(rgba.chunks_exact(4).filter(|pixel| pixel[3] > 0).count())
}

#[test]
fn keys_at_the_playhead_are_applied_saved_and_drawn() -> TestResult {
    let ui = PrismStudio::new()?;
    let fixture = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures/media/av-ntsc-48k.mp4");
    let mut project = Project::new("Title keyframes");
    insert_video_into_project(&mut project, &fixture, RationalTime::new(2, 1)?)?;
    let path = std::env::temp_dir().join(format!(
        "prism-title-keyframes-{}-{}.prism",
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
    window.set_size(1440, 2600);
    ui.set_monitor_height(2300.0);
    ui.set_active_workspace("EDIT".into());
    runtime.seek_time(&ui, RationalTime::ZERO);
    runtime.add_title(&ui)?;

    // Key on the Scale row keys the title at the playhead, at 100%.
    window.draw("TITLE_KEYFRAMES_IN")?;
    let key = window
        .probe()
        .title_scale_key
        .ok_or("the Keyframes section is not drawn")?;
    window.click(key.center())?;
    let keys = ui.title_style_draft().keyframes;
    assert_eq!(keys.len(), 1);
    assert_eq!(keys[0].property, TitleProperty::Scale);
    assert_eq!(keys[0].time, RationalTime::ZERO);
    assert!((keys[0].value - 1.0).abs() < 1e-6);
    window.draw("TITLE_KEYFRAMES_IN")?;

    // A second key, a second later at twice the size, as a changed value
    // there would make it.
    let mut style = ui.title_style_draft();
    style.keyframes = super::egui_ui::title_keyframes_ui::keyed(
        &style.keyframes,
        TitleProperty::Scale,
        RationalTime::from_integer(1),
        Some(2.0),
    );
    ui.set_title_style_draft(style.clone());

    // Apply Title saves them as one step written to the file.
    let depth = runtime.undo.borrow().len();
    ui.invoke_command_invoked("timeline.apply_title".into());
    assert_eq!(
        runtime.undo.borrow().len(),
        depth + 1,
        "{}",
        ui.get_feedback()
    );
    let project = runtime.project.borrow().clone().ok_or("no project")?;
    let title = project
        .sequences
        .values()
        .flat_map(|sequence| &sequence.titles)
        .next()
        .ok_or("no title")?
        .clone();
    let saved = project.title_style(title.id);
    assert_eq!(saved.keyframes, style.keyframes);
    assert_eq!(
        prism_persistence::load(&path)?
            .title_style(title.id)
            .keyframes,
        style.keyframes
    );

    // Drawn larger a second in than at its start.
    let start = coverage(&title, &saved, title.start)?;
    let later = coverage(
        &title,
        &saved,
        title.start.checked_add(RationalTime::from_integer(1))?,
    )?;
    assert!(later > start * 2, "{start} {later}");

    // Away from the title, the section says to move the playhead in.
    runtime.seek_time(
        &ui,
        title
            .start
            .checked_add(title.duration)?
            .checked_add(RationalTime::from_integer(1))?,
    );
    window.draw("TITLE_KEYFRAMES")?;
    assert!(window.probe().title_scale_key.is_none());
    let _ = std::fs::remove_file(&path);
    Ok(())
}
