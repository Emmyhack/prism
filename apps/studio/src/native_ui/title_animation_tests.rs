//! Title animation from the Properties panel (`docs/QUESTIONS.md`,
//! "Animated titles and credit rolls"): Roll in the Animation section puts
//! a roll in the draft, Apply Title saves it with a move in as one undoable
//! step that is written to the project file, choosing the title again shows
//! it, and the Program monitor's renderer draws the title moving.

use crate::native_ui::active_sequence::ActiveSequence as _;
use crate::native_ui::egui_ui::test_window::TestWindow;
use crate::native_ui::{
    NativeExportRuntime, PrismStudio, apply_project_summary, bind_editor_callbacks,
    insert_video_into_project,
};
use prism_project::{Project, TitleEase, TitleMotion, TitleMove, TitleMoveKind, TitleStyle};
use prism_timeline::RationalTime;
use std::rc::Rc;

type TestResult<T = ()> = Result<T, Box<dyn std::error::Error>>;

/// The project's first title and its style.
fn first_title(runtime: &NativeExportRuntime) -> TestResult<(prism_project::Title, TitleStyle)> {
    let project = runtime.project.borrow();
    let project = project.as_ref().ok_or("no project")?;
    let title = project
        .active_sequence()
        .and_then(|sequence| sequence.titles.first())
        .ok_or("no title")?;
    Ok((title.clone(), project.title_style(title.id)))
}

/// The rows of a 160 × 90 black frame the title covers at `time`.
fn drawn_rows(
    title: &prism_project::Title,
    style: &TitleStyle,
    time: RationalTime,
) -> TestResult<Option<(usize, usize)>> {
    let mut rgba = vec![0_u8; 160 * 90 * 4];
    for pixel in rgba.chunks_exact_mut(4) {
        pixel[3] = 255;
    }
    prism_render::render_styled_titles_rgba8(&mut rgba, 160, 90, &[(title, style.clone())], time)?;
    let rows = rgba
        .chunks_exact(4)
        .enumerate()
        .filter(|(_, pixel)| pixel[0] > 128)
        .map(|(index, _)| index / 160)
        .collect::<Vec<_>>();
    Ok(rows.iter().min().copied().zip(rows.iter().max().copied()))
}

#[test]
fn a_roll_is_chosen_applied_saved_shown_again_and_drawn_moving() -> TestResult {
    let ui = PrismStudio::new()?;
    let fixture = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures/media/av-ntsc-48k.mp4");
    let mut project = Project::new("Title animation");
    insert_video_into_project(&mut project, &fixture, RationalTime::new(2, 1)?)?;
    let path = std::env::temp_dir().join(format!(
        "prism-title-animation-{}-{}.prism",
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
    window.set_size(1440, 2200);
    ui.set_monitor_height(1950.0);
    ui.set_active_workspace("EDIT".into());
    runtime.seek_time(&ui, RationalTime::ZERO);
    runtime.add_title(&ui)?;

    // Roll in the Animation section puts a roll in the draft.
    window.draw("TITLE_ANIMATION")?;
    let roll = window
        .probe()
        .title_roll
        .ok_or("the Animation section is not drawn")?;
    window.click(roll.center())?;
    assert_eq!(ui.title_style_draft().animation.motion, TitleMotion::Roll);
    window.draw("TITLE_ANIMATION")?;

    // Apply Title saves it, with a fade in, as one step written to the file.
    let depth = runtime.undo.borrow().len();
    let mut style = ui.title_style_draft();
    style.animation.entrance = Some(TitleMove {
        kind: TitleMoveKind::Fade,
        duration: RationalTime::new(1, 4)?,
        ease: TitleEase::EaseOut,
    });
    ui.set_title_style_draft(style.clone());
    ui.invoke_command_invoked("timeline.apply_title".into());
    assert_eq!(
        runtime.undo.borrow().len(),
        depth + 1,
        "{}",
        ui.get_feedback()
    );
    let (title, saved) = first_title(&runtime)?;
    assert_eq!(saved, style);
    assert_eq!(
        prism_persistence::load(&path)?
            .title_style(title.id)
            .animation,
        style.animation
    );

    // Choosing the title again shows its animation.
    ui.set_title_style_draft(TitleStyle::DEFAULT);
    ui.invoke_command_invoked("timeline.select_title".into());
    assert_eq!(ui.title_style_draft().animation, style.animation);
    window.draw("TITLE_ANIMATION")?;

    // The Program monitor's renderer rolls the title up: below the frame at
    // its start, then higher and higher.
    // `quarters` quarters of the way through the title, exactly.
    let at = |quarters: i64| -> TestResult<RationalTime> {
        let part = RationalTime::new(
            title.duration.value() * quarters,
            title.duration.timescale() * 4,
        )?;
        Ok(title.start.checked_add(part)?)
    };
    assert_eq!(drawn_rows(&title, &style, title.start)?, None);
    let middle = drawn_rows(&title, &style, at(2)?)?.ok_or("drawn halfway")?;
    let later = drawn_rows(&title, &style, at(3)?)?.ok_or("drawn later")?;
    assert!(later.1 < middle.1, "rolling up: {middle:?} then {later:?}");

    // Undo takes the animation away with the rest of the title's changes.
    runtime.apply_history(&ui, false)?;
    assert_eq!(
        first_title(&runtime)?.1.animation,
        prism_project::TitleAnimation::NONE
    );
    std::fs::remove_file(&path).ok();
    Ok(())
}
