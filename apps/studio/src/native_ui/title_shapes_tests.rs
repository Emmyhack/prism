//! Shapes in a title from the Properties panel: Add Ellipse puts one in the
//! draft, Apply Title saves it with the title as one undoable step, choosing
//! the title again shows it, and the Program monitor's renderer draws it.

use crate::native_ui::active_sequence::ActiveSequence as _;
use crate::native_ui::egui_ui::test_window::TestWindow;
use crate::native_ui::{
    NativeExportRuntime, PrismStudio, apply_project_summary, bind_editor_callbacks,
    insert_video_into_project,
};
use prism_project::{Project, TitleShape, TitleShapeKind, TitleStyle};
use prism_timeline::RationalTime;
use std::rc::Rc;

type TestResult<T = ()> = Result<T, Box<dyn std::error::Error>>;

fn first_style(runtime: &NativeExportRuntime) -> TestResult<TitleStyle> {
    let project = runtime.project.borrow();
    let project = project.as_ref().ok_or("no project")?;
    let title = project
        .active_sequence()
        .and_then(|sequence| sequence.titles.first())
        .ok_or("no title")?;
    Ok(project.title_style(title.id))
}

#[test]
fn shapes_are_added_applied_shown_again_and_drawn() -> TestResult {
    let ui = PrismStudio::new()?;
    let fixture = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures/media/av-ntsc-48k.mp4");
    let mut project = Project::new("Title shapes");
    insert_video_into_project(&mut project, &fixture, RationalTime::new(2, 1)?)?;
    let path = std::env::temp_dir().join(format!(
        "prism-title-shapes-{}-{}.prism",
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
    window.set_size(1440, 1800);
    ui.set_monitor_height(1550.0);
    ui.set_active_workspace("EDIT".into());
    runtime.seek_time(&ui, RationalTime::ZERO);
    runtime.add_title(&ui)?;

    // Add Ellipse in the Shapes section puts one in the draft.
    window.draw("TITLE_SHAPES")?;
    let add = window
        .probe()
        .add_ellipse
        .ok_or("the Shapes section is not drawn")?;
    window.click(add.center())?;
    let draft = ui.title_style_draft();
    assert_eq!(draft.shapes.len(), 1);
    assert_eq!(draft.shapes[0].kind, TitleShapeKind::Ellipse);
    window.draw("TITLE_SHAPES")?;

    // Apply Title saves it with the title, as one step.
    let depth = runtime.undo.borrow().len();
    let mut style = ui.title_style_draft();
    style.shapes.push(TitleShape {
        center: [0.5, 0.25],
        size: [0.2, 0.2],
        ..TitleShape::BAR
    });
    ui.set_title_style_draft(style.clone());
    ui.invoke_command_invoked("timeline.apply_title".into());
    assert_eq!(
        runtime.undo.borrow().len(),
        depth + 1,
        "{}",
        ui.get_feedback()
    );
    assert_eq!(first_style(&runtime)?, style);

    // Choosing the title again shows its shapes; a shape out of range is
    // refused.
    ui.set_title_style_draft(TitleStyle::DEFAULT);
    ui.invoke_command_invoked("timeline.select_title".into());
    assert_eq!(ui.title_style_draft(), style);
    let mut broken = style.clone();
    broken.shapes[1].size = [0.0, 0.2];
    ui.set_title_style_draft(broken);
    ui.invoke_command_invoked("timeline.apply_title".into());
    assert_eq!(runtime.undo.borrow().len(), depth + 1);
    window.draw("TITLE_SHAPES")?;

    // The renderer the Program monitor uses draws the white square at the
    // top middle of a black frame.
    let (width, height) = (160_u32, 90_u32);
    let mut rgba = vec![0_u8; 160 * 90 * 4];
    for pixel in rgba.chunks_exact_mut(4) {
        pixel[3] = 255;
    }
    let title = {
        let project = runtime.project.borrow();
        project
            .as_ref()
            .and_then(|project| project.active_sequence())
            .and_then(|sequence| sequence.titles.first().cloned())
            .ok_or("no title")?
    };
    prism_render::render_styled_titles_rgba8(
        &mut rgba,
        width,
        height,
        &[(&title, style)],
        RationalTime::ZERO,
    )?;
    let at = |x: usize, y: usize| rgba[(y * 160 + x) * 4];
    assert!(at(80, 22) > 250, "the square is white");
    assert!(at(10, 10) < 5, "the corner is untouched");

    // Undo takes the shapes away with the rest of the title's changes.
    runtime.apply_history(&ui, false)?;
    assert!(first_style(&runtime)?.shapes.is_empty());
    std::fs::remove_file(&path).ok();
    Ok(())
}
